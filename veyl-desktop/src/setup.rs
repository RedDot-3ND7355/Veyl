//! Creating a profile, for the first run and later ones.

use eframe::egui::{Id, Response, Ui};
use veyl_core::{pin, strength, Color, Error, RecoveryCode, Secret, MIN_PASSWORD_CHARS};
use zeroize::Zeroizing;

use crate::{
    app::{Screen, Then, Veyl},
    modals::Modal,
    theme::*,
    vault_view::Open,
    widgets::{self, button, button_pair, Field, Kind},
};

type Text = Zeroizing<String>;

pub struct Setup {
    first: bool,
    name: String,
    pub color: [u8; 3],
    password: Text,
    confirm: Text,
    pin: Text,
    recovery: bool,
    error: String,
}

impl Setup {
    pub fn new(first: bool) -> Self {
        Self {
            first,
            name: if first { "Personal".into() } else { String::new() },
            color: ACCENTS[usize::from(!first)].1,
            password: Text::default(),
            confirm: Text::default(),
            pin: Text::default(),
            recovery: true,
            error: String::new(),
        }
    }

    fn problem(&self) -> Option<String> {
        if self.name.trim().is_empty() {
            return Some("Give the profile a name.".into());
        }
        if let Some(p) = password_problem(&self.password, &self.confirm) {
            return Some(p);
        }
        (!self.pin.is_empty() && !is_pin(&self.pin))
            .then(|| "A PIN is 6 digits. Leave it empty to skip it.".into())
    }
}

pub fn password_problem(password: &str, confirm: &str) -> Option<String> {
    if password.chars().count() < MIN_PASSWORD_CHARS {
        return Some(Error::PasswordTooShort(MIN_PASSWORD_CHARS).to_string());
    }
    (password != confirm).then(|| "The two passwords do not match.".into())
}

pub fn is_pin(text: &str) -> bool {
    text.len() == 6 && text.bytes().all(|b| b.is_ascii_digit())
}

/// Password, repeat, and a strength bar. Returns the first field, and whether
/// Enter was pressed in the last.
pub fn new_password_fields(
    ui: &mut Ui,
    salt: &str,
    password: &mut Text,
    confirm: &mut Text,
) -> (Response, bool) {
    let field = |label, hint| Field { label, hint, secret: true, ..Default::default() };
    let first = field(
        "New master password",
        "At least 10 characters. A few random words work well.",
    )
    .show(ui, Id::unique((salt, "password")), password);
    if !password.is_empty() {
        widgets::meter(ui, strength(&Secret::new(password.as_str())));
    }
    let last = field("Repeat it", "").show(ui, Id::unique((salt, "confirm")), confirm);
    let enter = widgets::entered(ui, &last);
    (first, enter)
}

impl Veyl {
    pub fn show_setup(&mut self, ui: &mut Ui, mut s: Setup) -> Screen {
        let (mut create, mut back, mut demo) = (false, false, false);
        let mut restore = false;
        widgets::centered(ui, "setup", |ui| {
            widgets::logo(ui, 38.0);
            ui.add_space(8.0);
            widgets::panel(ui, 480.0, 26.0, 28, 0.8, |ui| {
                let heading = if s.first { "Create your vault" } else { "New profile" };
                widgets::text(ui, heading, title(24.0), TEXT);
                let about = "Everything stays on this computer, encrypted with your master \
                             password. Nobody can reset it for you.";
                widgets::text(ui, about, body(15.0), SOFT);
                Field {
                    label: "Profile name",
                    hint: "Personal, Work, Family",
                    ..Default::default()
                }
                .show(ui, Id::unique("setup-name"), &mut s.name);
                widgets::swatches(ui, &mut s.color);
                let (first, mut enter) =
                    new_password_fields(ui, "setup", &mut s.password, &mut s.confirm);
                widgets::start_here(ui, &first);
                let r = Field {
                    label: "PIN for this device (optional)",
                    hint: "6 digits",
                    secret: true,
                    ..Default::default()
                }
                .show(ui, Id::unique("setup-pin"), &mut s.pin);
                enter |= widgets::entered(ui, &r);
                s.pin.retain(|c| c.is_ascii_digit());
                s.pin.truncate(6);
                widgets::checkbox(
                    ui,
                    &mut s.recovery,
                    "Make a recovery code I can print or write down",
                );
                if !s.error.is_empty() {
                    widgets::text(ui, &s.error, body(15.0), WARN);
                }
                if s.first {
                    let w = ui.available_width();
                    create = button(ui, "Create vault", Kind::Primary, Some(w)).clicked();
                } else {
                    (back, create) =
                        button_pair(ui, ("Cancel", Kind::Plain), ("Create profile", Kind::Primary));
                }
                create |= enter;
            });
            if s.first {
                ui.add_space(6.0);
                demo = button(ui, "Explore with sample data first", Kind::Plain, None).clicked();
                restore = button(ui, "Restore a backup", Kind::Plain, None).clicked();
            }
        });
        if back {
            self.lock(None);
            return Screen::Blank;
        }
        if restore {
            return Screen::Restore(self.restore_screen(None));
        }
        if demo {
            self.start_demo();
            return Screen::Blank;
        }
        if create {
            if let Some(problem) = s.problem() {
                s.error = problem;
                return Screen::Setup(s);
            }
            self.create_profile(s);
            return Screen::Working("Creating your vault");
        }
        Screen::Setup(s)
    }

    fn create_profile(&mut self, mut s: Setup) {
        let place = self.place.clone();
        self.run(move || -> Then {
            let [r, g, b] = s.color;
            let password = Secret::new(s.password.as_str());
            let made = place.dir.create(&s.name, Color::new(r, g, b), &password);
            let mut vault = match made {
                Ok(vault) => vault,
                Err(e) => {
                    s.error = e.to_string();
                    return Box::new(move |app| app.screen = Screen::Setup(s));
                }
            };
            let code = if s.recovery { Some(vault.create_recovery_code()) } else { None };
            let pin = (!s.pin.is_empty()).then(|| {
                pin::enable(&place.dir, &vault, &Secret::new(s.pin.as_str()), &*place.store)
            });
            Box::new(move |app| {
                let mut open = Open::new(vault);
                match code.transpose() {
                    Ok(code) => open.modal = code.as_ref().map(show_code),
                    Err(e) => app.say(format!("No recovery code was made: {e}")),
                }
                if let Some(Err(e)) = pin {
                    app.say(format!("The PIN was not set up: {e}"));
                }
                app.opened(open);
            })
        });
    }
}

pub fn show_code(code: &RecoveryCode) -> Modal {
    Modal::Code { code: code.display(), saved: false }
}
