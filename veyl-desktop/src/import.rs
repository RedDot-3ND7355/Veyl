//! Importing logins from other apps, and exporting them, as CSV files.

use std::{collections::HashMap, path::PathBuf};

use eframe::egui::{self, pos2, vec2, Align2, Rect, ScrollArea, Sense, Ui, UiBuilder};
use veyl_core::{
    transfer::{Action, Import, Incoming, Status, MAX_IMPORT_BYTES},
    Health, Secret,
};
use zeroize::Zeroizing;

use crate::{
    app::Veyl,
    modals::Modal,
    theme::*,
    vault_view::{Leave, Open, View},
    widgets::{self, button, segments, Kind},
};

/// Which logins the review lists.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Show {
    All,
    New,
    NewPassword,
    AlreadySaved,
    Repeated,
}

impl Show {
    fn takes(self, status: Status) -> bool {
        matches!(
            (self, status),
            (Self::All, _)
                | (Self::New, Status::New)
                | (Self::NewPassword, Status::NewPassword(_))
                | (Self::AlreadySaved, Status::AlreadySaved(_))
                | (Self::Repeated, Status::Repeated(_))
        )
    }
}

/// A file being looked over before anything is saved.
pub struct Review {
    pub import: Import,
    pub file: PathBuf,
    /// What to do with each login, in the file's order.
    pub actions: Vec<Action>,
    pub show: Show,
}

/// Same as [`Action`], without the entry id, for the choice on each row.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Choice {
    Add,
    Update,
    Skip,
}

impl Veyl {
    /// Asks for a file, then shows what it holds. Elsewhere than Windows, the
    /// path is typed in.
    pub fn choose_import(&mut self, open: &mut Open) {
        #[cfg(windows)]
        {
            let ask = rfd::FileDialog::new()
                .set_title("Choose the exported passwords")
                .add_filter("CSV file", &["csv", "txt"]);
            if let Some(file) = ask.pick_file() {
                // Any problem is said in a toast.
                let _ = self.read_import(open, file);
            }
        }
        #[cfg(not(windows))]
        {
            open.modal = Some(Modal::ImportFile { path: String::new(), error: String::new() });
        }
    }

    /// Reads `file` into the review screen. Nothing is saved yet.
    pub fn read_import(&mut self, open: &mut Open, file: PathBuf) -> Result<(), String> {
        let result = (|| {
            let size = std::fs::metadata(&file).map_err(|e| e.to_string())?.len();
            if size > MAX_IMPORT_BYTES as u64 {
                return Err("That file is too large to be a password export.".to_owned());
            }
            let bytes = Zeroizing::new(std::fs::read(&file).map_err(|e| e.to_string())?);
            Import::read(&bytes, &open.vault).map_err(|e| e.to_string())
        })();
        match result {
            Ok(import) if import.logins.is_empty() => {
                let why = match import.skipped.first() {
                    Some(s) => format!("No logins found. Line {}: {}.", s.line, s.reason),
                    None => "No logins found in that file.".to_owned(),
                };
                self.say(why.clone());
                Err(why)
            }
            Ok(import) => {
                let actions = import.logins.iter().map(Incoming::suggested).collect();
                open.review = Some(Box::new(Review { import, file, actions, show: Show::All }));
                open.go(View::Import);
                Ok(())
            }
            Err(e) => {
                let e = format!("Veyl can't read that file: {e}");
                self.say(e.clone());
                Err(e)
            }
        }
    }

    pub fn import_view(&mut self, ui: &mut Ui, open: &mut Open) {
        let Some(review) = open.review.as_mut() else {
            open.go(View::Settings);
            return;
        };
        let profile = open.vault.info().name;
        let logins = &review.import.logins;

        let back = ui.add(
            egui::Button::new(egui::RichText::new("‹ Settings").font(body(14.5)).color(DIM))
                .frame(false),
        );
        let n = logins.len();
        let heading =
            format!("Import {n} {} into {profile}", if n == 1 { "login" } else { "logins" });
        widgets::text(ui, heading, title(23.0), TEXT);
        let file_name = review.file.file_name().unwrap_or_default().to_string_lossy();
        let about = format!(
            "From {} · {file_name} · nothing is saved until you choose Import",
            review.import.source.name()
        );
        widgets::text(ui, about, body(14.5), SOFT);
        ui.add_space(4.0);
        warning(
            ui,
            "This file holds your passwords in plain text, and anyone who opens it can read \
             them. Veyl offers to delete it once you're done.",
        );
        ui.add_space(4.0);

        let count = |show: Show| logins.iter().filter(|l| show.takes(l.status)).count();
        let labels: Vec<(Show, String)> = [
            (Show::All, "All"),
            (Show::New, "New"),
            (Show::NewPassword, "New password"),
            (Show::AlreadySaved, "Already saved"),
            (Show::Repeated, "Twice in the file"),
        ]
        .into_iter()
        .filter(|(s, _)| *s == Show::All || count(*s) > 0)
        .map(|(s, l)| (s, format!("{l} {}", count(s))))
        .collect();
        let options: Vec<(Show, &str)> = labels.iter().map(|(s, l)| (*s, l.as_str())).collect();
        segments(ui, &mut review.show, &options);
        ui.add_space(6.0);

        let footer = 64.0;
        let list_height = (ui.available_height() - footer).max(120.0);
        let width = (ui.available_width() - 14.0).min(980.0);
        let shown: Vec<usize> =
            (0..logins.len()).filter(|&i| review.show.takes(logins[i].status)).collect();
        ScrollArea::vertical().id_salt("import").max_height(list_height).auto_shrink(false).show(
            ui,
            |ui| {
                for i in shown {
                    row(
                        ui,
                        width,
                        &review.import.logins[i],
                        &mut review.actions[i],
                        open_names(&open.vault, &review.import.logins[i]),
                    );
                }
                for s in &review.import.skipped {
                    let text = format!("Line {} skipped: {}", s.line, s.reason);
                    widgets::text(ui, text, body(14.0), DIM);
                }
            },
        );

        let added = review.actions.iter().filter(|a| **a == Action::Add).count();
        let updated =
            review.actions.iter().filter(|a| matches!(a, Action::UpdatePassword(_))).count();
        let mut go = false;
        let mut cancel = back.clicked();
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            let summary = summary(added, updated);
            let w = ui.available_width() - 300.0;
            let (rect, _) = ui.allocate_exact_size(vec2(w.max(10.0), 44.0), Sense::hover());
            widgets::line(
                ui,
                rect.left_center(),
                Align2::LEFT_CENTER,
                w,
                &summary,
                body(14.5),
                SOFT,
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_enabled_ui(added + updated > 0, |ui| {
                    let label = format!("Import {}", added + updated);
                    go = button(ui, &label, Kind::Primary, None).clicked();
                });
                cancel |= button(ui, "Cancel", Kind::Plain, None).clicked();
            });
        });

        if cancel {
            open.review = None;
            open.go(View::Settings);
        } else if go {
            let review = open.review.take().expect("shown above");
            self.apply_import(open, *review);
        }
    }

    pub fn apply_import(&mut self, open: &mut Open, review: Review) {
        let Review { import, file, actions, .. } = review;
        let by_line: HashMap<usize, Action> =
            import.logins.iter().zip(&actions).map(|(l, a)| (l.line, *a)).collect();
        let result = import.apply(&mut open.vault, |l| by_line[&l.line]);
        open.health = Health::check(open.vault.entries());
        open.go(View::All);
        match result {
            Ok(done) => open.modal = Some(Modal::Imported { file, done }),
            Err(e) => self.say(format!("Not saved yet: {e}")),
        }
    }

    /// Checks the master password, then writes every entry to `file`.
    pub fn export(&mut self, open: &mut Open, password: Secret, file: PathBuf) {
        open.leave = Some(Leave::Work(
            "Checking your password",
            Box::new(move |open| {
                if let Err(e) = open.vault.confirm_password(&password) {
                    let error = match e {
                        veyl_core::Error::WrongPassword => {
                            "That is not the master password.".into()
                        }
                        e => e.to_string(),
                    };
                    open.modal = Some(Modal::export(error));
                    return None;
                }
                let n = open.vault.entries().len();
                Some(match write_private(&file, open.vault.export_csv().as_bytes()) {
                    Ok(()) => format!(
                        "Exported {n} {} to {}. Delete it when you're done",
                        if n == 1 { "entry" } else { "entries" },
                        file.display()
                    ),
                    Err(e) => format!("Not exported: {e}"),
                })
            }),
        ));
    }
}

/// Asks where to save the export. Elsewhere than Windows, the path is typed.
pub fn ask_export_file(profile: &str) -> Option<PathBuf> {
    #[cfg(windows)]
    {
        rfd::FileDialog::new()
            .set_title("Save the export")
            .set_file_name(format!("{profile} - Veyl export.csv"))
            .add_filter("CSV file", &["csv"])
            .save_file()
    }
    #[cfg(not(windows))]
    {
        let _ = profile;
        None
    }
}

/// Writes a file only its owner can read, where the system allows that.
fn write_private(file: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut out = options.open(file)?;
    out.write_all(bytes)?;
    out.sync_all()
}

fn summary(added: usize, updated: usize) -> String {
    let plural =
        |n: usize, one: &str, many: &str| format!("{n} {}", if n == 1 { one } else { many });
    match (added, updated) {
        (0, 0) => "Nothing chosen to import.".into(),
        (a, 0) => format!("Adds {}.", plural(a, "entry", "entries")),
        (0, u) => format!(
            "Updates {}. Old passwords stay in each entry's history.",
            plural(u, "password", "passwords")
        ),
        (a, u) => format!(
            "Adds {} and updates {}. Old passwords stay in each entry's history.",
            plural(a, "entry", "entries"),
            plural(u, "password", "passwords")
        ),
    }
}

/// The saved entry a login was matched with, by name, if its name differs.
fn open_names(vault: &veyl_core::Vault, login: &Incoming) -> Option<String> {
    let id = match login.status {
        Status::AlreadySaved(id) | Status::NewPassword(id) => id,
        _ => return None,
    };
    vault.get(id).map(|e| e.title.clone()).filter(|t| *t != login.entry.title)
}

fn status_text(ui: &Ui, status: Status, saved_as: Option<String>) -> (String, egui::Color32) {
    match status {
        Status::New => ("New".into(), GOOD),
        Status::NewPassword(_) => match saved_as {
            Some(name) => (format!("Older password, saved as {name}"), accent(ui.ctx())),
            None => ("Saved with an older password".into(), accent(ui.ctx())),
        },
        Status::AlreadySaved(_) => match saved_as {
            Some(name) => (format!("Already saved as {name}"), DIM),
            None => ("Already saved".into(), DIM),
        },
        Status::Repeated(line) => (format!("Twice in the file, see line {line}"), DIM),
    }
}

fn row(ui: &mut Ui, width: f32, login: &Incoming, action: &mut Action, saved_as: Option<String>) {
    let (rect, _) = ui.allocate_exact_size(vec2(width, 66.0), Sense::hover());
    ui.add_space(6.0);
    if !ui.is_rect_visible(rect) {
        return;
    }
    ui.painter().add(Backdrop::get(ui.ctx()).glass(ui.ctx(), rect, 16, 0.0));
    let e = &login.entry;
    // The same for every row, so that the columns line up.
    let choices_width = 300.0;
    let text_room = rect.width() - choices_width - 40.0;
    let name_w = text_room * 0.38;
    let site_w = text_room * 0.24;
    let status_w = text_room * 0.38 - 16.0;
    let at = rect.left_center() + vec2(18.0, 0.0);
    widgets::line(ui, at, Align2::LEFT_BOTTOM, name_w, &e.title, title(15.5), TEXT);
    widgets::line(ui, at + vec2(0.0, 2.0), Align2::LEFT_TOP, name_w, &e.username, body(14.0), SOFT);
    let at = at + vec2(name_w + 8.0, 0.0);
    widgets::line(ui, at, Align2::LEFT_CENTER, site_w, &e.url, body(14.0), SOFT);
    let (status, color) = status_text(ui, login.status, saved_as);
    let at = at + vec2(site_w + 8.0, 0.0);
    widgets::line(ui, at, Align2::LEFT_CENTER, status_w, &status, body(14.0), color);

    let mut choice = match action {
        Action::Add => Choice::Add,
        Action::UpdatePassword(_) => Choice::Update,
        Action::Skip => Choice::Skip,
    };
    let options: &[(Choice, &str)] = match login.status {
        Status::New => &[(Choice::Add, "Add"), (Choice::Skip, "Skip")],
        Status::NewPassword(_) => {
            &[(Choice::Update, "Update"), (Choice::Add, "Add as new"), (Choice::Skip, "Skip")]
        }
        _ => &[(Choice::Add, "Add anyway"), (Choice::Skip, "Skip")],
    };
    let spot = Rect::from_min_max(
        pos2(rect.right() - choices_width - 14.0, rect.center().y - 22.0),
        pos2(rect.right() - 14.0, rect.center().y + 22.0),
    );
    let layout = egui::Layout::right_to_left(egui::Align::Center);
    ui.scope_builder(UiBuilder::new().max_rect(spot).layout(layout).id_salt(login.line), |ui| {
        if segments(ui, &mut choice, options) {
            *action = match (choice, login.status) {
                (Choice::Update, Status::NewPassword(id)) => Action::UpdatePassword(id),
                (Choice::Add, _) => Action::Add,
                _ => Action::Skip,
            };
        }
    });
}

/// An orange note with a warning sign.
pub fn warning(ui: &mut Ui, text: &str) {
    let width = ui.available_width().min(980.0);
    let words = ui.painter().layout(text.into(), body(14.5), TEXT, width - 56.0);
    let (rect, _) = ui.allocate_exact_size(vec2(width, words.size().y + 24.0), Sense::hover());
    ui.painter().rect(
        rect,
        12.0,
        fade(WARN, 0.12),
        egui::Stroke::new(1.0, fade(WARN, 0.55)),
        egui::StrokeKind::Inside,
    );
    let sign = Rect::from_center_size(rect.left_center() + vec2(24.0, 0.0), vec2(20.0, 20.0));
    crate::icons::paint(ui.painter(), crate::icons::Icon::Alert, sign, 18.0, WARN);
    ui.painter().galley(pos2(rect.left() + 44.0, rect.top() + 12.0), words, TEXT);
}
