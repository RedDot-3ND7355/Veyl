//! Bringing a vault back from a backup.

use std::path::PathBuf;

use eframe::egui::{vec2, Align2, CursorIcon};
use eframe::egui::{Id, Role, ScrollArea, Sense, Stroke, StrokeKind, Ui, WidgetInfo};
use veyl_core::{Backup, ProfileInfo, Secret};
use zeroize::Zeroizing;

use crate::{
    app::{Screen, Then, Veyl},
    theme::*,
    vault_view::{ago, Open},
    widgets::{self, button_pair, Field, Kind},
};

pub struct Restore {
    found: Vec<(ProfileInfo, Backup)>,
    picked: Option<usize>,
    /// For a backup kept somewhere else.
    path: String,
    password: Zeroizing<String>,
    error: String,
}

impl Veyl {
    /// `about` is the profile to list first.
    pub fn restore_screen(&self, about: Option<veyl_core::Id>) -> Restore {
        let mut found: Vec<_> =
            self.backup_folders().iter().flat_map(|f| self.place.dir.all_backups(f)).collect();
        found.sort_by_key(|(p, b)| (Some(p.id) != about, std::cmp::Reverse(b.made_at)));
        // The same backup in both folders is one choice.
        let mut seen = std::collections::HashSet::new();
        found.retain(|(p, b)| seen.insert((p.id, b.made_at)));
        Restore {
            picked: (!found.is_empty()).then_some(0),
            found,
            path: String::new(),
            password: Zeroizing::default(),
            error: String::new(),
        }
    }

    pub fn show_restore(&mut self, ui: &mut Ui, mut r: Restore) -> Screen {
        let (mut back, mut go) = (false, false);
        widgets::centered(ui, "restore", |ui| {
            widgets::logo(ui, 38.0);
            ui.add_space(8.0);
            widgets::panel(ui, 500.0, 26.0, 28, 0.8, |ui| {
                widgets::text(ui, "Restore a backup", title(24.0), TEXT);
                let about = "The vault goes back to how it was then. If that profile is still \
                             here, what it holds now is backed up first.";
                widgets::text(ui, about, body(15.0), SOFT);
                if r.found.is_empty() {
                    let none = "No backups here yet. If you have one elsewhere, give its place.";
                    widgets::text(ui, none, body(15.0), GOLD);
                } else {
                    ScrollArea::vertical().max_height(214.0).show(ui, |ui| {
                        for (i, (profile, backup)) in r.found.iter().enumerate() {
                            let on = r.path.is_empty() && r.picked == Some(i);
                            let when = format!("Backed up {}", ago(backup.made_at));
                            if choice(ui, i, &profile.name, &when, on) {
                                r.picked = Some(i);
                                r.path.clear();
                            }
                        }
                    });
                }
                Field {
                    label: "Or a backup file somewhere else",
                    hint: if cfg!(windows) {
                        "E:\\Backups\\....veyl"
                    } else {
                        "/media/usb/....veyl"
                    },
                    ..Default::default()
                }
                .show(ui, Id::unique("restore-path"), &mut r.path);
                #[cfg(windows)]
                if widgets::button(ui, "Browse", Kind::Plain, None).clicked() {
                    let ask = rfd::FileDialog::new().add_filter("Veyl vault", &["veyl"]);
                    if let Some(file) = ask.pick_file() {
                        r.path = file.display().to_string();
                    }
                }
                let field = Field {
                    label: "Master password it had then",
                    secret: true,
                    ..Default::default()
                }
                .show(ui, Id::unique("restore-password"), &mut r.password);
                let enter = widgets::entered(ui, &field);
                if !enter {
                    widgets::start_here(ui, &field);
                }
                if !r.error.is_empty() {
                    widgets::text(ui, r.error.as_str(), body(15.0), WARN);
                }
                (back, go) = button_pair(ui, ("Cancel", Kind::Plain), ("Restore", Kind::Primary));
                go |= enter;
            });
        });
        if back {
            self.lock(None);
            return Screen::Blank;
        }
        if !go {
            return Screen::Restore(r);
        }
        let typed = r.path.trim().trim_matches('"');
        let file: Option<PathBuf> = if typed.is_empty() {
            r.picked.and_then(|i| r.found.get(i)).map(|(_, b)| b.path.clone())
        } else {
            Some(typed.into())
        };
        let Some(file) = file else {
            r.error = "Choose a backup first.".into();
            return Screen::Restore(r);
        };
        let dir = self.place.dir.clone();
        self.run(move || -> Then {
            let password = Secret::new(r.password.as_str());
            match dir.restore(&file, &password).map(Open::new) {
                Ok(open) => Box::new(move |app| {
                    app.opened(open);
                    app.say("Your backup is back in place");
                }),
                Err(e) => {
                    r.error = format!("Not restored: {e}");
                    r.password = Zeroizing::default();
                    Box::new(move |app| app.screen = Screen::Restore(r))
                }
            }
        });
        Screen::Working("Restoring your vault")
    }
}

/// One backup in the list.
fn choice(ui: &mut Ui, n: usize, name: &str, when: &str, on: bool) -> bool {
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 46.0), Sense::click());
    let label = format!("{name}, {when}");
    r.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, on, &label));
    let c = accent(ui.ctx());
    let t = glide(ui.ctx(), r.id.with(("backup", n)), on, 0.14);
    let hot = if r.hovered() || r.has_focus() { 1.0 } else { 0.0 };
    let p = ui.painter();
    p.rect_filled(rect, 12.0, mix(fade(WELL, 0.6), fade(c, 0.22), t));
    let edge = Stroke::new(1.0, mix(LINE, c, t.max(0.6 * hot)));
    p.rect_stroke(rect, 12.0, edge, StrokeKind::Inside);
    let half = rect.width() / 2.0 - 20.0;
    let left = rect.left_center() + vec2(14.0, 0.0);
    widgets::line(ui, left, Align2::LEFT_CENTER, half, name, bold(15.0), TEXT);
    let right = rect.right_center() - vec2(14.0, 0.0);
    widgets::line(ui, right, Align2::RIGHT_CENTER, half, when, body(14.0), SOFT);
    r.on_hover_cursor(CursorIcon::PointingHand).clicked()
}
