//! App state, background work, auto-lock and the frame around each screen.

use std::{
    fs::{File, TryLockError},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::{self, Receiver, TryRecvError},
        Arc,
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use eframe::egui::{self, Align2, Color32, Context, Id, Order, Ui, ViewportCommand};
use veyl_core::{
    pin::{DeviceStore, KeychainStore},
    ProfileInfo, Secret, VaultDir,
};

use crate::{
    browser::{Bridge, NewLogin},
    clipboard::Clipboard,
    lock::Lock,
    restore::Restore,
    settings::{Motion, Settings},
    setup::Setup,
    theme::{self, *},
    vault_view::{Open, View},
    widgets,
};

/// What a background job hands back, to run on the UI thread.
pub type Then = Box<dyn FnOnce(&mut Veyl) + Send>;

pub enum Screen {
    /// Only while a screen is being drawn.
    Blank,
    Setup(Setup),
    Lock(Lock),
    Restore(Restore),
    /// Deriving a key, with nothing useful to show meanwhile.
    Working(&'static str),
    Open(Box<Open>),
}

/// Where profiles live. The demo swaps in a throwaway one.
#[derive(Clone)]
pub struct Place {
    pub dir: VaultDir,
    pub root: PathBuf,
    pub store: Arc<dyn DeviceStore>,
}

pub struct Veyl {
    pub ctx: Context,
    pub place: Place,
    pub settings: Settings,
    pub profiles: Vec<ProfileInfo>,
    pub damaged: Vec<String>,
    pub screen: Screen,
    /// The real place and settings, while the demo runs.
    pub home: Option<(Place, Settings)>,
    pub bridge: Option<Bridge>,
    /// Waiting for its profile to be unlocked.
    pub new_login: Option<NewLogin>,
    pub demo_files: Option<tempfile::TempDir>,
    job: Option<Receiver<Then>>,
    clipboard: Clipboard,
    toast: Option<Toast>,
    pub last_active: SystemTime,
    /// When to lock, in Unix seconds; `u64::MAX` for never. Watched by a
    /// thread, because a hidden window gets no frames of its own.
    lock_at: Arc<AtomicU64>,
    /// Set when Windows locks or sleeps.
    lock_now: Arc<AtomicBool>,
    /// A browser that wants to be let in, by its program.
    pub asking: Option<String>,
    /// Browsers that were told no. Until Veyl closes.
    pub refused: Vec<String>,
    pub tray: Option<crate::tray::Link>,
    /// Quit was picked, so the window really closes.
    pub quitting: bool,
    /// Whether Windows starts Veyl, and when that was asked.
    pub starts_up: Option<(bool, Instant)>,
}

struct Toast {
    text: String,
    until: Instant,
    countdown: bool,
    /// A button in it, and where it leads.
    action: Option<(&'static str, View)>,
}

const SHOW: &str = "show";

/// Two windows on one folder would trip over each other's saves. Returns the
/// lock to hold while running, or `None` after asking the first to show itself,
/// unless this one was only meant to start `quietly`.
pub fn only_one(root: &Path, quietly: bool) -> Option<Option<File>> {
    // If locking does not work here at all, running is better than not.
    let file = std::fs::create_dir_all(root).and_then(|()| File::create(root.join("veyl.lock")));
    let Ok(file) = file else { return Some(None) };
    match file.try_lock() {
        Err(TryLockError::WouldBlock) => {
            if !quietly {
                let _ = std::fs::write(root.join(SHOW), "");
            }
            None
        }
        _ => {
            // Left over if the last Veyl closed just as it was asked.
            let _ = std::fs::remove_file(root.join(SHOW));
            Some(Some(file))
        }
    }
}

impl Veyl {
    pub fn new(ctx: &Context, root: PathBuf, demo: bool) -> veyl_core::Result<Self> {
        theme::install(ctx);
        Backdrop::new(ctx).store(ctx);

        let lock_at = Arc::new(AtomicU64::new(u64::MAX));
        let (watch, wake) = (Arc::downgrade(&lock_at), ctx.clone());
        let show = root.join(SHOW);
        std::thread::spawn(move || {
            while let Some(at) = watch.upgrade().map(|a| a.load(Ordering::Relaxed)) {
                if unix(SystemTime::now()) >= at {
                    wake.request_repaint();
                }
                // Left by a second Veyl, which then closed: see `already_open`.
                if std::fs::remove_file(&show).is_ok() {
                    crate::browser::come_forward(&wake);
                }
                std::thread::sleep(Duration::from_secs(1));
            }
        });

        let lock_now = Arc::new(AtomicBool::new(false));
        let (flag, wake) = (lock_now.clone(), ctx.clone());
        veyl_guard::watch(move || {
            flag.store(true, Ordering::Relaxed);
            wake.request_repaint();
            // Sleep waits for this, so stay until the vault is wiped.
            for _ in 0..30 {
                if !flag.load(Ordering::Relaxed) {
                    return;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        });

        let dir = VaultDir::open(&root)?;
        let settings = Settings::load(&root);
        let mut app = Self {
            ctx: ctx.clone(),
            place: Place { dir, root, store: Arc::new(KeychainStore) },
            settings,
            profiles: Vec::new(),
            damaged: Vec::new(),
            screen: Screen::Blank,
            home: None,
            bridge: None,
            new_login: None,
            demo_files: None,
            job: None,
            clipboard: Clipboard::new(),
            toast: None,
            last_active: SystemTime::now(),
            lock_at,
            lock_now,
            asking: None,
            refused: Vec::new(),
            tray: None,
            quitting: false,
            starts_up: None,
        };
        app.apply_settings();
        app.go_to_start(None);
        app.start_bridge_if_wanted();
        // Tests leave the real tray alone.
        if !cfg!(test) {
            let look = app.tray_look();
            app.tray = crate::tray::Link::new(ctx, look);
        }
        if demo {
            app.start_demo();
        }
        Ok(app)
    }

    /// The lock screen, or setup if there are no profiles yet.
    pub fn go_to_start(&mut self, pick: Option<veyl_core::Id>) {
        self.refresh_profiles();
        self.screen = match self.profiles.first() {
            Some(first) => {
                let known = |id: &veyl_core::Id| self.profiles.iter().any(|p| p.id == *id);
                let id = pick.or(self.settings.last_profile).filter(known).unwrap_or(first.id);
                Screen::Lock(Lock::new(&self.place, id))
            }
            None => Screen::Setup(Setup::new(true)),
        };
    }

    pub fn refresh_profiles(&mut self) {
        match self.place.dir.list() {
            Ok(list) => {
                self.profiles = list.profiles;
                let name = |p: &PathBuf| p.file_name().unwrap_or_default().display().to_string();
                self.damaged =
                    list.damaged.iter().map(|(p, e)| format!("{}: {e}", name(p))).collect();
            }
            Err(e) => self.damaged = vec![e.to_string()],
        }
    }

    /// Drops the open vault, which wipes it, and forgets typed text that the
    /// UI toolkit keeps for undo.
    pub fn lock(&mut self, pick: Option<veyl_core::Id>) {
        self.screen = Screen::Blank;
        self.forget_typing();
        self.go_to_start(pick);
    }

    /// Text boxes keep what was typed for undo, passwords included.
    fn forget_typing(&self) {
        self.ctx.data_mut(|d| d.remove_by_type::<egui::text_edit::TextEditState>());
    }

    pub fn run(&mut self, work: impl FnOnce() -> Then + Send + 'static) {
        let (tx, rx) = mpsc::channel();
        let ctx = self.ctx.clone();
        self.job = Some(rx);
        std::thread::spawn(move || {
            let _ = tx.send(work());
            ctx.request_repaint();
        });
    }

    pub fn busy(&self) -> bool {
        self.job.is_some()
    }

    pub fn opened(&mut self, mut open: Open) {
        self.settings.last_profile = Some(open.vault.info().id);
        self.save_settings();
        self.last_active = SystemTime::now();
        self.refresh_profiles();
        self.forget_typing();
        self.save_waiting_login(&mut open);
        self.asking = None;
        self.back_up(open.vault.info().id);
        self.screen = Screen::Open(Box::new(open));
    }

    /// What the watcher does when Windows locks.
    #[cfg(test)]
    pub fn system_locked(&self) {
        self.lock_now.store(true, Ordering::Relaxed);
    }

    /// Where backups go: always beside the vaults, and to the second folder.
    pub fn backup_folders(&self) -> Vec<PathBuf> {
        let second = self.settings.backup_folder.clone();
        [Some(self.place.dir.backup_folder()), second].into_iter().flatten().collect()
    }

    /// Makes today's backups, in the background: the second folder may be on a
    /// slow or missing drive. Settings shows how old the last ones are.
    fn back_up(&self, id: veyl_core::Id) {
        if self.home.is_some() {
            return;
        }
        let (dir, folders) = (self.place.dir.clone(), self.backup_folders());
        std::thread::spawn(move || {
            for folder in folders {
                let _ = dir.back_up_if_due(id, &folder);
            }
        });
    }

    /// Puts the settings that change the window itself into effect.
    pub fn apply_settings(&self) {
        let s = &self.settings;
        self.ctx.set_zoom_factor(s.zoom);
        let still = match s.motion {
            Motion::System => theme::system_wants_still(),
            Motion::Full => false,
            Motion::Reduced => true,
        };
        theme::set_still(&self.ctx, still);
        self.ctx.send_viewport_cmd(ViewportCommand::ContentProtected(s.private_window));
    }

    pub fn save_settings(&self) {
        self.settings.save(&self.place.root);
    }

    pub fn say(&mut self, text: impl Into<String>) {
        let until = Instant::now() + Duration::from_secs(4);
        self.toast = Some(Toast { text: text.into(), until, countdown: false, action: None });
    }

    /// Says something with a button that opens `view`. Stays a little longer,
    /// to give time to reach it.
    pub fn say_with(&mut self, text: impl Into<String>, button: &'static str, view: View) {
        let until = Instant::now() + Duration::from_secs(8);
        let action = Some((button, view));
        self.toast = Some(Toast { text: text.into(), until, countdown: false, action });
    }

    pub fn copy(&mut self, what: &str, text: &Secret) -> bool {
        if text.is_empty() {
            self.say(format!("{what} is empty"));
            return false;
        }
        let keep = Duration::from_secs(self.settings.clipboard_seconds.into());
        let ok = self.clipboard.copy(text.clone(), keep);
        if ok {
            let text = format!("{what} copied");
            let until = Instant::now() + keep;
            self.toast = Some(Toast { text, until, countdown: true, action: None });
        } else {
            self.say("The clipboard is not available right now");
        }
        ok
    }

    fn accent(&self) -> Color32 {
        let of = |id| self.profiles.iter().find(|p| p.id == id).map(|p| p.color.rgb());
        let rgb = match &self.screen {
            Screen::Setup(s) => Some(s.color),
            Screen::Lock(l) => of(l.id),
            Screen::Open(o) => Some(o.vault.info().color.rgb()),
            _ => None,
        };
        rgb.map_or_else(|| theme::accent(&self.ctx), |[r, g, b]| Color32::from_rgb(r, g, b))
    }

    fn show_toast(&mut self, ui: &Ui) {
        let Some(toast) = &self.toast else { return };
        let now = Instant::now();
        if now >= toast.until {
            self.toast = None;
            return;
        }
        let left = toast.until - now;
        let text = if toast.countdown {
            format!("{}. Clears in {}s", toast.text, left.as_secs() + 1)
        } else {
            toast.text.clone()
        };
        let action = toast.action.clone();
        let mut go = None;
        egui::Area::new(Id::unique("toast"))
            .order(Order::Tooltip)
            .interactable(action.is_some())
            .anchor(Align2::CENTER_BOTTOM, [0.0, -22.0])
            .show(ui.ctx(), |ui| {
                egui::Frame::NONE
                    .fill(Color32::from_rgb(18, 32, 58))
                    .stroke(egui::Stroke::new(1.0, theme::accent(ui.ctx())))
                    .corner_radius(16)
                    .inner_margin(egui::Margin::symmetric(20, 13))
                    .show(ui, |ui| {
                        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                        ui.horizontal(|ui| {
                            widgets::text(ui, text, bold(15.0), TEXT);
                            if let Some((label, view)) = action {
                                ui.add_space(8.0);
                                if widgets::button(ui, label, widgets::Kind::Plain, None).clicked()
                                {
                                    go = Some(view);
                                }
                            }
                        });
                    });
            });
        if let Some(view) = go {
            self.toast = None;
            if let Screen::Open(open) = &mut self.screen {
                open.go(view);
            }
            return;
        }
        ui.ctx().request_repaint_after(left.min(Duration::from_millis(250)));
    }
}

impl eframe::App for Veyl {
    /// Runs even while the window is hidden or minimised.
    fn logic(&mut self, _ctx: &Context, _frame: &mut eframe::Frame) {
        if let Some(rx) = &self.job {
            match rx.try_recv() {
                Ok(then) => {
                    self.job = None;
                    then(self);
                }
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => {
                    self.job = None;
                    self.lock(None);
                    self.say("Something went wrong, so Veyl locked itself");
                }
            }
        }
        // While a vault is still being opened, wait: it is locked right after.
        if !self.busy() && self.lock_now.swap(false, Ordering::Relaxed) {
            let open = matches!(self.screen, Screen::Open(_));
            if open && self.settings.lock_with_system {
                self.lock(None);
                self.say("Locked along with Windows");
            }
        }
        // Wall-clock time, so that hours asleep count as idle.
        let limit = Duration::from_secs(u64::from(self.settings.lock_minutes) * 60);
        let idle = self.last_active.elapsed().unwrap_or(limit);
        if matches!(self.screen, Screen::Open(_)) {
            if idle >= limit {
                self.lock_at.store(u64::MAX, Ordering::Relaxed);
                self.lock(None);
                self.say("Locked after a while without activity");
            } else {
                self.lock_at.store(unix(self.last_active + limit), Ordering::Relaxed);
            }
        } else {
            self.lock_at.store(u64::MAX, Ordering::Relaxed);
        }
        // After the lock check, so that a vault past its time is never read.
        self.answer_browser();
        self.tend_tray();
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        if ui.input(|i| i.viewport().close_requested()) {
            self.close_to_tray();
        }
        if ui.input(|i| !i.events.is_empty()) {
            self.last_active = SystemTime::now();
        }
        // Ctrl and plus or minus change it too.
        let zoom = ui.ctx().zoom_factor();
        if (zoom - self.settings.zoom).abs() > 0.001 {
            self.settings.zoom = zoom;
            self.save_settings();
        }
        theme::set_accent(ui.ctx(), self.accent());
        Backdrop::get(ui.ctx()).paint(ui, ui.ctx().content_rect());

        let next = match std::mem::replace(&mut self.screen, Screen::Blank) {
            Screen::Setup(s) => self.show_setup(ui, s),
            Screen::Lock(l) => self.show_lock(ui, l),
            Screen::Restore(r) => self.show_restore(ui, r),
            Screen::Open(o) => self.show_open(ui, o),
            Screen::Working(what) => {
                widgets::centered(ui, "working", |ui| {
                    widgets::panel(ui, 340.0, 30.0, 26, 0.8, |ui| {
                        ui.vertical_centered(|ui| {
                            ui.add(egui::Spinner::new().size(34.0).color(theme::accent(ui.ctx())));
                            widgets::text(ui, what, title(18.0), TEXT);
                        });
                    });
                });
                Screen::Working(what)
            }
            Screen::Blank => Screen::Blank,
        };
        // A screen may already have moved on by itself (locking, the demo).
        if matches!(self.screen, Screen::Blank) {
            self.screen = next;
        }
        self.show_toast(ui);
    }
}

fn unix(t: SystemTime) -> u64 {
    t.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}
