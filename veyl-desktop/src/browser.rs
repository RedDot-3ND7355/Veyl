//! Answers the browser extension. Requests arrive on background threads and
//! are handled here on the app's own thread, where the open vault is.

use std::{
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, SyncSender},
    time::{Duration, SystemTime},
};

use eframe::egui::{Context, UserAttentionType, ViewportCommand};
use veyl_core::{site_matches, site_of, totp::Totp, Color, Entry, Id, ProfileInfo, Secret, Vault};
use veyl_host::{
    link::{self, Server},
    protocol::{Field, Item, Profile, Reply, Request, Status},
    register,
};
use zeroize::Zeroizing;

use crate::{
    app::{Screen, Veyl},
    lock::Lock,
    modals::Modal,
    settings::Settings,
    vault_view::Open,
};

/// How long a login waits for its profile to be unlocked.
const HELD: Duration = Duration::from_secs(5 * 60);

/// Longer than any real username or password.
const LONGEST: usize = 1024;

/// A login from the browser, on its way into a vault.
pub struct NewLogin {
    pub profile: Id,
    /// The website as an entry would have it.
    pub site: String,
    name: String,
    url: String,
    username: String,
    password: Secret,
    until: SystemTime,
}

impl NewLogin {
    fn new(profile: Id, url: String, username: &str, password: Secret) -> Result<Self, Reply> {
        let (site, name) = site_of(&url).ok_or_else(|| Reply::error("That is not a website"))?;
        if password.is_empty() {
            return Err(Reply::error("There is no password to save"));
        }
        if username.len() > LONGEST || password.expose().len() > LONGEST {
            return Err(Reply::error("That login is too long to save"));
        }
        let username = username.trim().to_owned();
        let until = SystemTime::now() + HELD;
        Ok(Self { profile, site, name, url, username, password, until })
    }

    pub fn expired(&self) -> bool {
        SystemTime::now() >= self.until
    }

    /// The entry for this site and username, if there is one.
    fn find<'a>(&self, vault: &'a Vault) -> Option<&'a Entry> {
        let mut here = vault.entries().iter().filter(|e| site_matches(&e.url, &self.url));
        if self.username.is_empty() {
            // Change-password pages often show no username. With one login
            // for the site it is clear which is meant.
            let only = here.next()?;
            return here.next().is_none().then_some(only);
        }
        let all: Vec<&Entry> = here.collect();
        let named = all.iter().find(|e| e.username.trim().eq_ignore_ascii_case(&self.username));
        // Saved from a suggested password before the username was typed.
        let unnamed = || all.iter().find(|e| e.username.is_empty() && e.password == self.password);
        named.or_else(unnamed).copied()
    }

    fn status(&self, vault: &Vault) -> (Status, Option<String>) {
        match self.find(vault) {
            Some(e) if e.username.is_empty() && !self.username.is_empty() => {
                (Status::Changed, Some(e.title.clone()))
            }
            Some(e) if e.password == self.password => (Status::Known, None),
            Some(e) => (Status::Changed, Some(e.title.clone())),
            None => (Status::New, None),
        }
    }
}

/// Most entries sent to the extension at once.
const LISTED: usize = 30;

pub struct Bridge {
    /// Requests, with the program that each came from.
    inbox: Receiver<(Request, String, SyncSender<Reply>)>,
    _server: Server,
}

impl Bridge {
    fn start(ctx: &Context) -> std::io::Result<Self> {
        register::add()?;
        let (tx, inbox) = mpsc::channel();
        let ctx = ctx.clone();
        let server = Server::start(link::dir()?, move |request, pid| {
            let Some(browser) = pid.and_then(who) else {
                return Reply::error("Only Veyl's own helper can ask");
            };
            let (reply, answer) = mpsc::sync_channel(1);
            if tx.send((request, browser, reply)).is_err() {
                return Reply::NotRunning;
            }
            ctx.request_repaint();
            answer
                .recv_timeout(Duration::from_secs(5))
                .unwrap_or_else(|_| Reply::error("Veyl is busy. Try again in a moment."))
        })?;
        Ok(Self { inbox, _server: server })
    }
}

impl Veyl {
    /// The person's own settings, even while the demo has its own.
    fn own_settings(&mut self) -> &mut Settings {
        match &mut self.home {
            Some((_, settings)) => settings,
            None => &mut self.settings,
        }
    }

    pub fn start_bridge_if_wanted(&mut self) {
        if self.own_settings().browser {
            match Bridge::start(&self.ctx) {
                Ok(bridge) => self.bridge = Some(bridge),
                Err(e) => self.say(format!("The browser extension cannot connect: {e}")),
            }
        }
    }

    pub fn set_browser(&mut self, on: bool) {
        self.bridge = None;
        if on {
            match Bridge::start(&self.ctx) {
                Ok(bridge) => {
                    self.bridge = Some(bridge);
                    self.say("Ready for the browser extension");
                }
                Err(e) => return self.say(e.to_string()),
            }
        } else if let Err(e) = register::remove() {
            self.say(e.to_string());
        }
        self.own_settings().browser = on;
        let root = self.home.as_ref().map_or(&self.place.root, |(place, _)| &place.root).clone();
        self.own_settings().save(&root);
    }

    pub fn answer_browser(&mut self) {
        while let Some((request, browser, reply)) =
            self.bridge.as_ref().and_then(|b| b.inbox.try_recv().ok())
        {
            let _ = reply.send(self.answer(request, browser));
        }
    }

    pub(crate) fn answer(&mut self, request: Request, browser: String) -> Reply {
        if matches!(request, Request::Open) {
            self.come_forward();
            return Reply::Done;
        }
        if let Screen::Open(open) = &self.screen {
            if !open.vault.browsers().contains(&browser) {
                if self.refused.contains(&browser) {
                    return Reply::error("You did not allow this browser. Settings can undo that.");
                }
                let (name, _) = browser_name(&browser);
                // Not again if that question is on screen now.
                if !matches!(&open.modal, Some(Modal::Browser(shown)) if *shown == browser) {
                    self.asking = Some(browser);
                }
                self.ctx.request_repaint();
                return Reply::Approve { browser: name };
            }
        }
        let request = match request {
            Request::Check { url, username, password } => {
                return self.check_login(url, &username, password);
            }
            Request::Save { url, username, password, profile } => {
                return NewLogin::new(profile, url, &username, password)
                    .map_or_else(|refused| refused, |login| self.take_login(login));
            }
            other => other,
        };
        // Taken out, so that the rest of the app can be used alongside it.
        let mut open = match std::mem::replace(&mut self.screen, Screen::Blank) {
            Screen::Open(open) => open,
            other => {
                self.screen = other;
                return Reply::Locked;
            }
        };
        let reply = match request {
            Request::List { url, query } => {
                let info = open.vault.info();
                let mut here: Vec<&Entry> =
                    open.vault.entries().iter().filter(|e| site_matches(&e.url, &url)).collect();
                here.sort_by_key(|e| std::cmp::Reverse(e.last_used_at()));
                let mut others: Vec<&Entry> = if query.trim().is_empty() {
                    Vec::new()
                } else {
                    open.vault.search(&query).filter(|e| !here.contains(e)).collect()
                };
                others.sort_by_cached_key(|e| e.title.to_lowercase());
                let items = |list: Vec<&Entry>| list.into_iter().take(LISTED).map(item).collect();
                Reply::List {
                    profile: info.name,
                    color: hex(info.color),
                    matches: items(here),
                    others: items(others),
                }
            }
            Request::Login { id, url } => match open.vault.get(id) {
                // Checked here and not only in the browser, so that nothing a
                // page or extension says can get a password for another site.
                Some(e) if site_matches(&e.url, &url) => {
                    let (username, password) =
                        (Secret::new(e.username.as_str()), e.password.clone());
                    self.say(format!("Filled {} in your browser", e.title));
                    if open.vault.mark_used(id).is_ok() {
                        self.save(&mut open);
                    }
                    self.last_active = SystemTime::now();
                    Reply::Login { username, password }
                }
                Some(_) => Reply::error("That login is for a different site"),
                None => Reply::error("That entry is no longer there"),
            },
            Request::Code { id, url } => match open.vault.get(id) {
                Some(e) if site_matches(&e.url, &url) => {
                    match veyl_core::totp::Totp::parse(e.totp.expose()) {
                        Ok(totp) => {
                            let code = totp.now();
                            self.say(format!("Filled the 2FA code for {}", e.title));
                            self.last_active = SystemTime::now();
                            Reply::Code { code: code.digits, seconds_left: code.seconds_left }
                        }
                        Err(_) => Reply::error("That entry has no 2FA key"),
                    }
                }
                Some(_) => Reply::error("That login is for a different site"),
                None => Reply::error("That entry is no longer there"),
            },
            Request::Generate => match open.generator.fresh() {
                Ok(password) => {
                    let info = open.vault.info();
                    Reply::Generated { password, profile: info.id, name: info.name }
                }
                Err(e) => Reply::error(e.to_string()),
            },
            Request::Copy { id, what } => {
                self.last_active = SystemTime::now();
                let copied = match (what, open.vault.get(id)) {
                    (_, None) => false,
                    (Field::Username, Some(e)) => {
                        let name = Secret::new(e.username.as_str());
                        self.copy("Username", &name)
                    }
                    (Field::Password, Some(e)) => {
                        let password = e.password.clone();
                        self.copy("Password", &password)
                    }
                };
                if copied {
                    if what == Field::Password && open.vault.mark_used(id).is_ok() {
                        self.save(&mut open);
                    }
                    Reply::Done
                } else {
                    Reply::error("There was nothing to copy")
                }
            }
            Request::AddKey { id, url, picture, keys, replace } => {
                self.add_key(&mut open, id, &url, picture.as_ref(), &keys, replace)
            }
            // Handled above.
            Request::Open | Request::Check { .. } | Request::Save { .. } => Reply::Done,
        };
        self.screen = Screen::Open(open);
        reply
    }
}

impl Veyl {
    fn add_key(
        &mut self,
        open: &mut Open,
        id: Id,
        url: &str,
        picture: Option<&Secret>,
        keys: &[Secret],
        replace: bool,
    ) -> Reply {
        let entry = match open.vault.get(id) {
            Some(e) if site_matches(&e.url, url) => e,
            Some(_) => return Reply::error("That login is for a different site"),
            None => return Reply::error("That entry is no longer there"),
        };
        if !entry.totp.is_empty() && !replace {
            return Reply::HasKey;
        }
        let title = entry.title.clone();
        let Some((key, totp)) = setup_key(picture, keys) else {
            return Reply::error("No QR code or setup key that Veyl can read is on this page");
        };
        if let Err(e) = open.vault.update(id, |e| e.totp = key) {
            return Reply::error(e.to_string());
        }
        open.health.update(open.vault.entries(), id);
        self.save(open);
        self.say(format!("Added a 2FA key to {title}"));
        self.last_active = SystemTime::now();
        let code = totp.now();
        Reply::Code { code: code.digits, seconds_left: code.seconds_left }
    }

    pub fn come_forward(&self) {
        come_forward(&self.ctx);
    }

    fn check_login(&self, url: String, username: &str, password: Secret) -> Reply {
        let open = match &self.screen {
            Screen::Open(open) => Some(open.vault.info().id),
            _ => None,
        };
        let profiles: Vec<Profile> =
            self.profiles.iter().map(|p| profile(p, open == Some(p.id))).collect();
        let Some(first) = self.profiles.first() else {
            return Reply::error("Create a vault in Veyl first");
        };
        // The profile does not matter yet.
        let login = match NewLogin::new(first.id, url, username, password) {
            Ok(login) => login,
            Err(refused) => return refused,
        };
        let (status, title) = match &self.screen {
            Screen::Open(open) => login.status(&open.vault),
            _ => (Status::Unsure, None),
        };
        Reply::Check { status, title, profiles }
    }

    /// Saves a login now, or holds it until its profile is unlocked.
    fn take_login(&mut self, login: NewLogin) -> Reply {
        if !self.profiles.iter().any(|p| p.id == login.profile) {
            return Reply::error("That profile is no longer there");
        }
        if self.busy() {
            return Reply::error("Veyl is busy. Try again in a moment.");
        }
        match std::mem::replace(&mut self.screen, Screen::Blank) {
            Screen::Open(mut open) if open.vault.info().id == login.profile => {
                self.last_active = SystemTime::now();
                let saved = self.save_login(&mut open, login);
                self.screen = Screen::Open(open);
                return if saved { Reply::Done } else { Reply::error("Veyl could not save it") };
            }
            Screen::Open(open) if open.panel.has_unsaved() || open.modal.is_some() => {
                self.screen = Screen::Open(open);
                self.come_forward();
                return Reply::error("Finish what you are editing in Veyl first");
            }
            // Dropping an open vault here is what locks it.
            _ => self.lock(None),
        }
        self.screen = Screen::Lock(Lock::new(&self.place, login.profile));
        self.new_login = Some(login);
        self.come_forward();
        Reply::Unlock
    }

    /// Saves the login that was waiting for this vault, if there is one.
    pub fn save_waiting_login(&mut self, open: &mut Open) {
        if self.new_login.as_ref().is_some_and(NewLogin::expired) {
            self.new_login = None;
        }
        let id = open.vault.info().id;
        if let Some(login) = self.new_login.take_if(|l| l.profile == id) {
            self.save_login(open, login);
        }
    }

    fn save_login(&mut self, open: &mut Open, login: NewLogin) -> bool {
        let existing = login.find(&open.vault).map(|e| (e.id(), e.title.clone()));
        let (done, name, verb) = match existing {
            Some((id, title)) => {
                let (password, username) = (login.password, login.username);
                let done = open.vault.update(id, |e| {
                    e.password = password;
                    if e.username.is_empty() {
                        e.username = username;
                    }
                });
                (done.map(|()| id), title, "Updated")
            }
            None => {
                let made = Entry::try_new(login.name.as_str()).and_then(|mut e| {
                    e.username = login.username;
                    e.password = login.password;
                    e.url = login.site;
                    open.vault.add(e)
                });
                (made, login.name, "Saved")
            }
        };
        match done {
            Ok(id) => {
                open.health.update(open.vault.entries(), id);
                let saved = self.save(open);
                if saved {
                    self.say(format!("{verb} {name} in {}", open.vault.info().name));
                }
                saved
            }
            Err(e) => {
                self.say(e.to_string());
                false
            }
        }
    }
}

pub fn come_forward(ctx: &Context) {
    for command in [
        ViewportCommand::Visible(true),
        ViewportCommand::Minimized(false),
        ViewportCommand::Focus,
        // Windows may refuse to change focus; then the taskbar flashes.
        ViewportCommand::RequestUserAttention(UserAttentionType::Informational),
    ] {
        ctx.send_viewport_cmd(command);
    }
}

/// The program that a helper works for, if the caller is our own helper.
fn who(helper: u32) -> Option<String> {
    let real = |p: PathBuf| p.canonicalize().ok();
    let expected = register::helper().ok().and_then(real)?;
    if veyl_guard::program_of(helper).and_then(real)? != expected {
        return None;
    }
    Some(veyl_guard::browser_of(helper)?.display().to_string())
}

/// What people call the browser with this program, and whether it is one that
/// Veyl knows.
pub fn browser_name(program: &str) -> (String, bool) {
    let file = Path::new(program).file_stem().unwrap_or_default().to_string_lossy();
    let known = match file.to_lowercase().as_str() {
        "chrome" | "google-chrome" => "Google Chrome",
        "msedge" | "microsoft-edge" => "Microsoft Edge",
        "chromium" => "Chromium",
        "brave" => "Brave",
        "vivaldi" => "Vivaldi",
        "opera" => "Opera",
        _ => return (file.into_owned(), false),
    };
    (known.into(), true)
}

/// The extension's files, kept beside the program.
pub fn extension_folder() -> Option<PathBuf> {
    let folder = std::env::current_exe().ok()?.with_file_name("extension");
    folder.join("manifest.json").is_file().then_some(folder)
}

/// Opens the folder that holds `folder`, so that it can be picked or dragged.
pub fn show_folder(folder: &Path) -> std::io::Result<()> {
    let opener = if cfg!(windows) {
        "explorer.exe"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    std::process::Command::new(opener).arg(folder.parent().unwrap_or(folder)).spawn().map(drop)
}

fn hex(color: Color) -> String {
    let [r, g, b] = color.rgb();
    format!("#{r:02x}{g:02x}{b:02x}")
}

fn profile(p: &ProfileInfo, open: bool) -> Profile {
    Profile { id: p.id, name: p.name.clone(), color: hex(p.color), open }
}

fn item(e: &Entry) -> Item {
    Item {
        id: e.id(),
        title: e.title.clone(),
        username: e.username.clone(),
        site: e.url.clone(),
        used_at: e.last_used_at(),
        totp: !e.totp.is_empty(),
    }
}

/// The first setup key that works: from the QR code if it can be read, else
/// from the page's text.
fn setup_key(picture: Option<&Secret>, keys: &[Secret]) -> Option<(Secret, Totp)> {
    use base64::Engine;
    let from_picture = picture.and_then(|p| {
        let png = base64::engine::general_purpose::STANDARD.decode(p.expose()).ok()?;
        let png = Zeroizing::new(png);
        crate::qr::key_in_png(&png).ok()
    });
    from_picture.into_iter().chain(keys.iter().cloned()).find_map(|key| {
        let totp = Totp::parse(key.expose()).ok()?;
        Some((key, totp))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use veyl_core::{KdfParams, VaultDir};

    /// A suggested password is saved before the username is typed. Sending the
    /// form then fills the username in, instead of adding the login twice.
    #[test]
    fn a_suggested_password_gets_its_username_later() {
        let files = tempfile::tempdir().unwrap();
        let dir = VaultDir::open_with_kdf(files.path(), KdfParams::MINIMUM).unwrap();
        let mut vault =
            dir.create("Sample", Color::new(1, 2, 3), &Secret::new("sample password")).unwrap();
        let pw = || Secret::new("suggested-SAMPLE-pw");
        let profile = vault.info().id;
        let url = "https://shop.example/signup".to_owned();
        let early = NewLogin::new(profile, url.clone(), "", pw()).unwrap();
        assert_eq!(early.status(&vault).0, Status::New);
        let mut e = Entry::try_new(early.name.as_str()).unwrap();
        e.password = early.password.clone();
        e.url = early.site.clone();
        let id = vault.add(e).unwrap();

        let sent = NewLogin::new(profile, url.clone(), "sam@example.test", pw()).unwrap();
        assert_eq!(sent.find(&vault).map(Entry::id), Some(id));
        assert_eq!(sent.status(&vault).0, Status::Changed);
        let other = NewLogin::new(profile, url, "sam@example.test", Secret::new("other")).unwrap();
        assert_eq!(other.status(&vault).0, Status::New, "only with the same password");
    }
}
