//! Pop-ups over the open vault.

use eframe::egui::{
    vec2, Align2, Color32, CursorIcon, Id, Rect, Role, Sense, Stroke, StrokeKind, Ui, WidgetInfo,
};
use veyl_core::{hello, pin, Color, Secret};
use zeroize::Zeroizing;

use crate::{
    app::Veyl,
    setup::{is_pin, new_password_fields, password_problem, show_code},
    theme::*,
    vault_view::{Leave, Open},
    widgets::{self, button, button_pair, Field, Kind},
};

type Text = Zeroizing<String>;

pub enum Modal {
    Switcher,
    Password {
        /// After a recovery code: no old password to ask for, and no way out.
        recovering: bool,
        current: Text,
        new: Text,
        confirm: Text,
        error: String,
    },
    Pin {
        pin: Text,
        confirm: Text,
        error: String,
    },
    Code {
        code: Secret,
        saved: bool,
    },
    Profile {
        name: String,
        color: [u8; 3],
    },
    Delete {
        typed: String,
    },
    /// A browser, by its program, that wants to be let in.
    Browser(String),
    /// The second place for backups.
    Folder {
        path: String,
        error: String,
    },
    /// A file to import, typed in where there is no file dialog.
    #[cfg_attr(windows, allow(dead_code))]
    ImportFile {
        path: String,
        error: String,
    },
    /// After an import: offers to delete the file.
    Imported {
        file: std::path::PathBuf,
        done: veyl_core::transfer::Applied,
    },
    /// Explains the breach check before it is turned on.
    Breach,
    /// The master password, asked again before exporting.
    Export {
        password: Text,
        /// Typed in where there is no file dialog.
        path: String,
        error: String,
    },
}

impl Modal {
    pub fn password(recovering: bool) -> Self {
        Self::Password {
            recovering,
            current: Text::default(),
            new: Text::default(),
            confirm: Text::default(),
            error: String::new(),
        }
    }

    pub fn export(error: String) -> Self {
        Self::Export { password: Text::default(), path: String::new(), error }
    }

    pub fn pin() -> Self {
        Self::Pin { pin: Text::default(), confirm: Text::default(), error: String::new() }
    }

    /// Whether clicking outside or pressing Esc may close it.
    fn dismissable(&self) -> bool {
        !matches!(self, Self::Code { .. } | Self::Password { recovering: true, .. })
    }
}

impl Veyl {
    pub fn show_modal(&mut self, ui: &Ui, open: &mut Open) {
        let Some(mut modal) = open.modal.take() else { return };
        let mut close = false;
        let width = if matches!(modal, Modal::Switcher) { 800.0 } else { 470.0 };
        let kept = widgets::modal(ui, "modal", width, |ui| match &mut modal {
            Modal::Switcher => close = self.switcher(ui, open),
            Modal::Code { code, saved } => {
                widgets::text(ui, "Your recovery code", title(22.0), TEXT);
                let about =
                    "It opens this vault if you forget your master password. Veyl shows it \
                             only once, so print it or write it down, and keep it somewhere safe.";
                widgets::text(ui, about, body(15.0), SOFT);
                let (rect, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 86.0), Sense::hover());
                let edge = Stroke::new(1.0, accent(ui.ctx()));
                ui.painter().rect(rect, 14.0, WELL, edge, StrokeKind::Inside);
                let half = code.expose().len() / 2;
                let (a, b) = code.expose().split_at(half);
                for (part, y) in [(a, -14.0), (b.trim_start_matches('-'), 14.0)] {
                    let at = rect.center() + vec2(0.0, y);
                    ui.painter().text(
                        at,
                        Align2::CENTER_CENTER,
                        part.trim_end_matches('-'),
                        mono(18.0),
                        TEXT,
                    );
                }
                let w = ui.available_width();
                if button(ui, "Copy", Kind::Plain, Some(w)).clicked() {
                    self.copy("Recovery code", code);
                }
                widgets::checkbox(ui, saved, "I have saved it somewhere safe");
                ui.add_enabled_ui(*saved, |ui| {
                    close = button(ui, "Continue", Kind::Primary, Some(w)).clicked();
                });
            }
            Modal::Password { recovering, current, new, confirm, error } => {
                let heading = if *recovering {
                    "Choose a new master password"
                } else {
                    "Change master password"
                };
                widgets::text(ui, heading, title(22.0), TEXT);
                if *recovering {
                    let about =
                        "You are in. Your old password and recovery code stop working once \
                                 you save a new one.";
                    widgets::text(ui, about, body(15.0), SOFT);
                } else {
                    let current =
                        Field { label: "Current password", secret: true, ..Default::default() }
                            .show(ui, Id::unique("pw-current"), current);
                    widgets::start_here(ui, &current);
                }
                let (first, enter) = new_password_fields(ui, "change", new, confirm);
                widgets::start_here(ui, &first);
                if !error.is_empty() {
                    widgets::text(ui, error.as_str(), body(15.0), WARN);
                }
                let out = if *recovering { "Lock" } else { "Cancel" };
                let (cancel, save) =
                    button_pair(ui, (out, Kind::Plain), ("Save password", Kind::Primary));
                if cancel && *recovering {
                    open.leave = Some(Leave::Lock(None));
                }
                close = cancel;
                if save || enter {
                    match password_problem(new, confirm) {
                        Some(problem) => *error = problem,
                        None => {
                            let old = (!*recovering).then(|| Secret::new(current.as_str()));
                            open.leave = Some(self.change_password(old, Secret::new(new.as_str())));
                            close = true;
                        }
                    }
                }
            }
            Modal::Pin { pin, confirm, error } => {
                widgets::text(ui, "Set a PIN", title(22.0), TEXT);
                let about = "6 digits, for this device only. Ten wrong tries in a row turn it off \
                             until you use your master password.";
                widgets::text(ui, about, body(15.0), SOFT);
                let mut enter = false;
                for (label, id, value) in
                    [("New PIN", "pin-new", &mut *pin), ("Repeat it", "pin-again", &mut *confirm)]
                {
                    let r = Field { label, hint: "6 digits", secret: true, ..Default::default() }
                        .show(ui, Id::unique(id), value);
                    enter = widgets::entered(ui, &r);
                    if !enter {
                        widgets::start_here(ui, &r);
                    }
                    value.retain(|c| c.is_ascii_digit());
                    value.truncate(6);
                }
                if !error.is_empty() {
                    widgets::text(ui, error.as_str(), body(15.0), WARN);
                }
                let (cancel, save) =
                    button_pair(ui, ("Cancel", Kind::Plain), ("Save PIN", Kind::Primary));
                close = cancel;
                if save || enter {
                    if !is_pin(pin) {
                        *error = "Type 6 digits.".into();
                    } else if pin != confirm {
                        *error = "The two PINs do not match.".into();
                    } else {
                        let (place, pin) = (self.place.clone(), Secret::new(pin.as_str()));
                        open.leave = Some(Leave::Work(
                            "Setting your PIN",
                            Box::new(move |open| {
                                open.pin_on = None;
                                let done =
                                    pin::enable(&place.dir, &open.vault, &pin, &*place.store);
                                Some(done.map_or_else(|e| e.to_string(), |()| "PIN saved".into()))
                            }),
                        ));
                        close = true;
                    }
                }
            }
            Modal::Profile { name, color } => {
                widgets::text(ui, "Edit profile", title(22.0), TEXT);
                let r = Field { label: "Name", ..Default::default() }.show(
                    ui,
                    Id::unique("profile-name"),
                    name,
                );
                let enter = widgets::entered(ui, &r);
                if !enter {
                    widgets::start_here(ui, &r);
                }
                widgets::swatches(ui, color);
                let (cancel, save) =
                    button_pair(ui, ("Cancel", Kind::Plain), ("Save", Kind::Primary));
                close = cancel;
                if save || enter {
                    match open.vault.rename(name) {
                        Ok(()) => {
                            open.vault.set_color(Color::new(color[0], color[1], color[2]));
                            self.save(open);
                            self.refresh_profiles();
                            close = true;
                        }
                        Err(e) => self.say(e.to_string()),
                    }
                }
            }
            Modal::Browser(program) => {
                let (name, known) = crate::browser::browser_name(program);
                widgets::text(ui, format!("Let {name} use this vault?"), title(22.0), TEXT);
                let about = if known {
                    "The Veyl extension in it can then ask for the logins of the site you are \
                     on, while this vault is open. Make sure that it is your own browser:"
                } else {
                    "Veyl does not know this as a browser. Unless you are sure that it is one, \
                     and yours, something may be trying to get at your logins:"
                };
                let ink = if known { SOFT } else { WARN };
                widgets::text(ui, about, body(15.0), ink);
                widgets::text(ui, program.as_str(), mono(13.5), TEXT);
                let (first, second) =
                    if known { (Kind::Plain, Kind::Primary) } else { (Kind::Primary, Kind::Plain) };
                let (no, yes) = button_pair(ui, ("Don't allow", first), ("Allow", second));
                if yes {
                    open.vault.allow_browser(program);
                    self.refused.retain(|r| r != program);
                    if self.save(open) {
                        self.say(format!("{name} is connected"));
                    }
                } else if no {
                    self.refused.push(std::mem::take(program));
                }
                close = yes || no;
            }
            Modal::Breach => {
                widgets::text(ui, "Turn on the breach check?", title(22.0), TEXT);
                let about = "Veyl asks Have I Been Pwned's free Pwned Passwords service. Your \
                             passwords never leave this computer:";
                widgets::text(ui, about, body(15.0), SOFT);
                eframe::egui::Frame::NONE
                    .fill(WELL)
                    .stroke(Stroke::new(1.0, LINE))
                    .corner_radius(14)
                    .inner_margin(14)
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        let line = "Each password becomes a fingerprint (SHA-1):";
                        widgets::text(ui, line, body(14.0), DIM);
                        let mut job = eframe::egui::text::LayoutJob::default();
                        let sent = eframe::egui::TextFormat::simple(mono(15.0), accent(ui.ctx()));
                        let kept = eframe::egui::TextFormat::simple(mono(15.0), DIM);
                        job.append("5BAA6", 0.0, sent);
                        job.append("1E4C9B93F3F0682250B6CF83…", 0.0, kept);
                        ui.label(job);
                        let line = "Only the first 5 characters are sent, shared by about a \
                                    million other passwords. The match is found here.";
                        widgets::text(ui, line, body(14.0), SOFT);
                    });
                let about = "The service sees your IP address and when you check, like any \
                             website. Passwords are checked each time the vault opens and when \
                             one changes. Turn it off any time.";
                widgets::text(ui, about, body(13.5), DIM);
                let (no, yes) =
                    button_pair(ui, ("Keep it off", Kind::Plain), ("Turn on", Kind::Primary));
                if yes {
                    self.settings.breach_check = true;
                    self.save_settings();
                    self.say("Checking your passwords");
                }
                close = yes || no;
            }
            Modal::Folder { path, error } => {
                widgets::text(ui, "A second place for backups", title(22.0), TEXT);
                let about = "A USB drive, or a folder that syncs such as OneDrive. Then a broken \
                             computer does not take your vault with it. The copies are encrypted, \
                             and need your master password.";
                widgets::text(ui, about, body(15.0), SOFT);
                let hint = if cfg!(windows) { "E:\\Veyl backups" } else { "/media/usb/veyl" };
                let field = Field { label: "Folder", hint, ..Default::default() }.show(
                    ui,
                    Id::unique("backup-folder"),
                    path,
                );
                let enter = widgets::entered(ui, &field);
                if !enter {
                    widgets::start_here(ui, &field);
                }
                #[cfg(windows)]
                if button(ui, "Browse", Kind::Plain, None).clicked() {
                    if let Some(folder) = rfd::FileDialog::new().pick_folder() {
                        *path = folder.display().to_string();
                    }
                }
                if !error.is_empty() {
                    widgets::text(ui, error.as_str(), body(15.0), WARN);
                }
                let (cancel, save) =
                    button_pair(ui, ("Cancel", Kind::Plain), ("Save", Kind::Primary));
                close = cancel;
                if save || enter {
                    let typed = path.trim().trim_matches('"');
                    let folder = std::path::PathBuf::from(typed);
                    if typed.is_empty() {
                        self.settings.backup_folder = None;
                        self.say("Backups stay on this computer only");
                        close = true;
                    } else if folder.is_relative() {
                        *error = "Give the full path, starting with the drive.".into();
                    } else {
                        // The first copy proves that the folder works.
                        match self.place.dir.back_up(open.vault.info().id, &folder) {
                            Ok(()) => {
                                self.settings.backup_folder = Some(folder);
                                self.say("The first backup is there");
                                close = true;
                            }
                            Err(e) => *error = format!("That folder does not work: {e}"),
                        }
                    }
                    if close {
                        open.backups = None;
                        self.save_settings();
                    }
                }
            }
            Modal::ImportFile { path, error } => {
                widgets::text(ui, "Import logins", title(22.0), TEXT);
                let about = "The CSV file exported by your browser or password manager.";
                widgets::text(ui, about, body(15.0), SOFT);
                let field =
                    Field { label: "File", hint: "/home/you/passwords.csv", ..Default::default() }
                        .show(ui, Id::unique("import-path"), path);
                let enter = widgets::entered(ui, &field);
                if !enter {
                    widgets::start_here(ui, &field);
                }
                if !error.is_empty() {
                    widgets::text(ui, error.as_str(), body(15.0), WARN);
                }
                let (cancel, go) =
                    button_pair(ui, ("Cancel", Kind::Plain), ("Look inside", Kind::Primary));
                close = cancel;
                if go || enter {
                    let file = std::path::PathBuf::from(path.trim().trim_matches('"'));
                    match self.read_import(open, file) {
                        Ok(()) => close = true,
                        Err(e) => *error = e,
                    }
                }
            }
            Modal::Imported { file, done } => {
                let heading = match (done.added, done.updated) {
                    (a, 0) => format!("Added {a} {}", if a == 1 { "login" } else { "logins" }),
                    (0, u) => {
                        format!("Updated {u} {}", if u == 1 { "password" } else { "passwords" })
                    }
                    (a, u) => format!(
                        "Added {a} {} and updated {u} {}",
                        if a == 1 { "login" } else { "logins" },
                        if u == 1 { "password" } else { "passwords" }
                    ),
                };
                widgets::text(ui, heading, title(22.0), TEXT);
                let name = file.file_name().unwrap_or_default().to_string_lossy();
                let about = format!(
                    "Now delete {name}. It isn't encrypted, so anyone who finds it can read every \
                     password in it."
                );
                widgets::text(ui, about, body(15.0), SOFT);
                widgets::text(ui, file.display().to_string(), body(13.5), DIM);
                let (later, delete) = button_pair(
                    ui,
                    ("I'll do it myself", Kind::Plain),
                    ("Delete the file", Kind::Primary),
                );
                if delete {
                    match std::fs::remove_file(&*file) {
                        Ok(()) => self.say(format!("{name} is deleted")),
                        Err(e) => self.say(format!("{name} was not deleted: {e}")),
                    }
                }
                let about = "Delete the file removes it for good, without the Recycle Bin. \
                             Delete any copy you made too, and turn off saving passwords in the \
                             browser, so it stops keeping its own list.";
                widgets::text(ui, about, body(13.5), DIM);
                close = later || delete;
            }
            Modal::Export { password, path, error } => {
                let name = open.vault.info().name;
                widgets::text(ui, format!("Export {name}"), title(22.0), TEXT);
                crate::import::warning(
                    ui,
                    "The file is not encrypted. Every password in it can be read by anyone or \
                     anything that opens it: other people on this PC, cloud sync, malware. Keep \
                     it only as long as you need it.",
                );
                let n = open.vault.entries().len();
                let what = format!(
                    "{n} {}: names, sites, usernames, passwords, notes, tags and custom fields. \
                     Not included: old passwords and the trash.",
                    if n == 1 { "entry" } else { "entries" }
                );
                widgets::text(ui, what, body(14.5), SOFT);
                let field = Field { label: "Master password", secret: true, ..Default::default() }
                    .show(ui, Id::unique("export-password"), password);
                let mut enter = widgets::entered(ui, &field);
                if !enter {
                    widgets::start_here(ui, &field);
                }
                let note = "Asked again even while the vault is open. A PIN or Windows Hello is \
                            not enough for this.";
                widgets::text(ui, note, body(13.5), DIM);
                if !cfg!(windows) {
                    let r = Field {
                        label: "Save as",
                        hint: "/home/you/veyl-export.csv",
                        ..Default::default()
                    }
                    .show(ui, Id::unique("export-path"), path);
                    enter |= widgets::entered(ui, &r);
                }
                if !error.is_empty() {
                    widgets::text(ui, error.as_str(), body(15.0), WARN);
                }
                let label = if cfg!(windows) { "Choose where to save…" } else { "Export" };
                let (cancel, go) = button_pair(ui, ("Cancel", Kind::Plain), (label, Kind::Danger));
                close = cancel;
                if go || enter {
                    let typed = path.trim().trim_matches('"');
                    let file = if cfg!(windows) {
                        crate::import::ask_export_file(&name)
                    } else {
                        (!typed.is_empty()).then(|| std::path::PathBuf::from(typed))
                    };
                    if password.is_empty() {
                        *error = "Type your master password.".into();
                    } else if let Some(file) = file {
                        self.export(open, Secret::new(password.as_str()), file);
                        close = true;
                    } else if !cfg!(windows) {
                        *error = "Type where to save the file.".into();
                    }
                }
            }
            Modal::Delete { typed } => {
                let name = open.vault.info().name;
                widgets::text(ui, "Delete this profile?", title(22.0), TEXT);
                let n = open.vault.entries().len();
                let about = format!(
                    "This erases {name}, its {n} {} and its backups. It cannot be undone. \
                     Type the profile's name to confirm.",
                    if n == 1 { "entry" } else { "entries" }
                );
                widgets::text(ui, about, body(15.0), SOFT);
                Field {
                    label: "Profile name",
                    hint: &name,
                    show_label: false,
                    ..Default::default()
                }
                .show(ui, Id::unique("delete-name"), typed);
                let sure = typed.trim() == name;
                ui.horizontal(|ui| {
                    let w = (ui.available_width() - 10.0) / 2.0;
                    close = button(ui, "Keep it", Kind::Plain, Some(w)).clicked();
                    ui.add_enabled_ui(sure, |ui| {
                        if button(ui, "Delete for good", Kind::Danger, Some(w)).clicked() {
                            let id = open.vault.info().id;
                            let _ = hello::disable(&self.place.dir, id, &crate::hello::Hello);
                            for folder in self.backup_folders() {
                                let _ = self.place.dir.remove_backups(id, &folder);
                            }
                            match self.place.dir.delete(id, &*self.place.store) {
                                Ok(()) => self.say(format!("{name} was deleted")),
                                Err(e) => self.say(e.to_string()),
                            }
                            open.leave = Some(Leave::Lock(None));
                            close = true;
                        }
                    });
                });
            }
        });
        if !close && (kept || !modal.dismissable()) {
            open.modal = Some(modal);
        }
    }

    fn change_password(&self, old: Option<Secret>, new: Secret) -> Leave {
        let place = self.place.clone();
        let folders = if self.home.is_none() { self.backup_folders() } else { Vec::new() };
        Leave::Work(
            "Changing your master password",
            Box::new(move |open| {
                let id = open.vault.info().id;
                if let Some(old) = old {
                    if let Err(e) = place.dir.unlock(id, &old) {
                        open.modal = Some(Modal::password(false));
                        if let Some(Modal::Password { error, .. }) = &mut open.modal {
                            *error = format!("Current password: {e}");
                        }
                        return None;
                    }
                }
                match open.vault.change_password(&new) {
                    Ok(code) => {
                        open.pin_on = None;
                        // The old PIN cannot open the new key: clear its leftovers.
                        let _ = pin::disable(&place.dir, id, &*place.store);
                        let _ = hello::disable(&place.dir, id, &crate::hello::Hello);
                        // Backups made until now open with the old password.
                        for folder in folders {
                            if place.dir.remove_backups(id, &folder).is_ok() {
                                let _ = place.dir.back_up(id, &folder);
                            }
                        }
                        open.modal = code.as_ref().map(show_code);
                        Some("Master password changed. Set your PIN or Windows Hello again.".into())
                    }
                    Err(e) => Some(format!("Your password was not changed: {e}")),
                }
            }),
        )
    }

    /// True when it should close.
    fn switcher(&mut self, ui: &mut Ui, open: &mut Open) -> bool {
        widgets::text(ui, "Switch profile", title(24.0), TEXT);
        let about = "Switching locks this vault. The next one asks for its own PIN or password.";
        widgets::text(ui, about, body(15.0), SOFT);
        ui.add_space(4.0);
        let current = open.vault.info().id;
        let gap = 14.0;
        let columns = 4;
        let w = (ui.available_width() - gap * (columns - 1) as f32) / columns as f32;
        let count = self.profiles.len() + 1;
        let rows = count.div_ceil(columns);
        let size = vec2(ui.available_width(), rows as f32 * (146.0 + gap) - gap);
        let height = size.y.min(ui.ctx().content_rect().height() - 260.0);
        let mut close = false;
        eframe::egui::ScrollArea::vertical().max_height(height).show(ui, |ui| {
            let (area, _) = ui.allocate_exact_size(size, Sense::hover());
            for i in 0..count {
                let at =
                    vec2((i % columns) as f32 * (w + gap), (i / columns) as f32 * (146.0 + gap));
                let rect = Rect::from_min_size(area.min + at, vec2(w, 146.0));
                let profile = self.profiles.get(i);
                let (name, sub, c) = match profile {
                    Some(p) => {
                        let [r, g, b] = p.color.rgb();
                        let sub = if p.id == current { "Open now" } else { "Locked" };
                        (p.name.as_str(), sub, Color32::from_rgb(r, g, b))
                    }
                    None => ("New profile", "Its own vault", SOFT),
                };
                if profile_card(ui, rect, i, name, sub, c, profile.is_none()) {
                    match profile {
                        Some(p) if p.id != current => open.leave = Some(Leave::Lock(Some(p.id))),
                        Some(_) => {}
                        None => open.leave = Some(Leave::NewProfile),
                    }
                    close = true;
                }
            }
        });
        close
    }
}

fn profile_card(
    ui: &mut Ui,
    rect: Rect,
    n: usize,
    name: &str,
    sub: &str,
    c: Color32,
    new: bool,
) -> bool {
    let r = ui.interact(rect, Id::unique(("profile-card", n)), Sense::click());
    r.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("{name}, {sub}")));
    let h = crate::theme::glide(ui.ctx(), r.id, r.hovered() || r.has_focus(), 0.14);
    let p = ui.painter();
    if !new {
        let glow = eframe::egui::Shadow {
            offset: [0, 0],
            blur: 20,
            spread: 0,
            color: fade(c, 0.12 + 0.2 * h),
        };
        p.add(glow.as_shape(rect, 20));
    }
    p.rect_filled(rect, 20.0, mix(Color32::from_rgb(12, 22, 42), c, 0.12 + 0.1 * h));
    p.rect_stroke(rect, 20.0, Stroke::new(1.0 + h, fade(c, 0.75)), StrokeKind::Inside);
    let badge = rect.min + vec2(38.0, 38.0);
    if new {
        let spot = Rect::from_center_size(badge, vec2(44.0, 44.0));
        crate::icons::paint(p, crate::icons::Icon::Plus, spot, 26.0, c);
    } else {
        widgets::initial(ui, badge, 22.0, name, c);
    }
    let at = rect.left_bottom() + vec2(16.0, -34.0);
    let w = rect.width() - 28.0;
    widgets::line(ui, at, Align2::LEFT_BOTTOM, w, name, title(17.0), TEXT);
    widgets::line(ui, at + vec2(0.0, 2.0), Align2::LEFT_TOP, w, sub, body(14.0), SOFT);
    r.on_hover_cursor(CursorIcon::PointingHand).clicked()
}
