//! The lock screen: pick a profile, then PIN, master password or recovery code.

use std::time::{Duration, Instant};

use eframe::egui::{self, vec2, Align2, Color32, Id, Role, Sense, Stroke, Ui, Vec2, WidgetInfo};
use veyl_core::{
    hello,
    pin::{self, Status},
    Error, RecoveryCode, Secret,
};
use zeroize::Zeroizing;

use crate::{
    app::{Place, Screen, Then, Veyl},
    icons::{self, Icon},
    modals::Modal,
    theme::*,
    vault_view::Open,
    widgets::{self, button, Field, Kind},
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum With {
    Hello,
    Pin,
    Password,
    Recovery,
}

pub struct Lock {
    pub id: veyl_core::Id,
    with: With,
    has_pin: bool,
    has_hello: bool,
    text: Zeroizing<String>,
    message: Option<String>,
    wait_until: Option<Instant>,
    shake: Option<Instant>,
    focus: bool,
}

impl Lock {
    pub fn new(place: &Place, id: veyl_core::Id) -> Self {
        let status = pin::status(&place.dir, id, &*place.store).unwrap_or(Status::Off);
        let has_pin = status != Status::Off;
        let wait_until = match status {
            Status::Wait(d) => Some(Instant::now() + d),
            _ => None,
        };
        let has_hello = hello::is_on(&place.dir, id) && crate::hello::available();
        let with = match (has_hello, has_pin) {
            (true, _) => With::Hello,
            (_, true) => With::Pin,
            _ => With::Password,
        };
        Self {
            id,
            with,
            has_pin,
            has_hello,
            text: Zeroizing::default(),
            message: None,
            wait_until,
            shake: None,
            focus: true,
        }
    }

    fn switch(&mut self, with: With) {
        self.with = with;
        self.text = Zeroizing::default();
        self.message = None;
        self.focus = true;
    }

    fn waiting(&self) -> Option<Duration> {
        self.wait_until?.checked_duration_since(Instant::now()).filter(|d| !d.is_zero())
    }

    fn failed(&mut self, place: &Place, error: Error) {
        self.text = Zeroizing::default();
        self.shake = Some(Instant::now());
        self.focus = true;
        let mut text = error.to_string();
        if let Some(first) = text.get_mut(..1) {
            first.make_ascii_uppercase();
        }
        if self.with == With::Pin {
            let fresh = Self::new(place, self.id);
            self.wait_until = fresh.wait_until;
            if !fresh.has_pin {
                self.has_pin = false;
                self.with = With::Password;
                text = "PIN unlock is now off. Use your master password.".into();
            }
        }
        self.message = Some(text);
    }
}

impl Veyl {
    pub fn show_lock(&mut self, ui: &mut Ui, mut l: Lock) -> Screen {
        let Some(info) = self.profiles.iter().find(|p| p.id == l.id).cloned() else {
            self.go_to_start(None);
            return Screen::Blank;
        };
        let busy = self.busy();
        let wait = l.waiting();
        if self.new_login.as_ref().is_some_and(|n| n.expired()) {
            self.new_login = None;
        }
        let saving = self.new_login.as_ref().filter(|n| n.profile == l.id).map(|n| n.site.clone());
        let (mut pick, mut submit, mut leave) = (None, false, false);
        let (mut create, mut restore) = (false, false);

        widgets::centered(ui, "lock", |ui| {
            widgets::logo(ui, 38.0);
            ui.add_space(8.0);
            widgets::panel(ui, 440.0, 26.0, 30, 1.0, |ui| {
                ui.add_enabled_ui(!busy, |ui| {
                    pick = profile_pills(ui, &self.profiles, l.id);
                    ui.add_space(4.0);
                    let accent = accent(ui.ctx());
                    let (spot, _) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 46.0), Sense::hover());
                    if busy {
                        let at = egui::Rect::from_center_size(spot.center(), Vec2::splat(34.0));
                        egui::Spinner::new().color(accent).paint_at(ui, at);
                    } else {
                        let halo = egui::Shadow {
                            offset: [0, 0],
                            blur: 40,
                            spread: 0,
                            color: fade(accent, 0.35),
                        };
                        let at = egui::Rect::from_center_size(spot.center(), Vec2::splat(20.0));
                        ui.painter().add(halo.as_shape(at, 10));
                        icons::paint(ui.painter(), Icon::Lock, spot, 42.0, accent);
                    }
                    ui.vertical_centered(|ui| {
                        ui.spacing_mut().item_spacing.y = 4.0;
                        let name = format!("Unlock {}", info.name);
                        ui.add(
                            egui::Label::new(egui::RichText::new(name).font(title(23.0)))
                                .truncate(),
                        );
                        let (words, color) = match (wait, &l.message) {
                            (Some(d), _) => {
                                (format!("Too many tries. Wait {}s.", d.as_secs() + 1), WARN)
                            }
                            (None, Some(m)) => (m.clone(), WARN),
                            _ if busy => ("Unlocking".into(), SOFT),
                            _ => (
                                match l.with {
                                    With::Hello => "Use your face, fingerprint or Windows PIN",
                                    With::Pin => "Enter your 6-digit PIN",
                                    With::Password => "Enter your master password",
                                    With::Recovery => "Enter your recovery code",
                                }
                                .into(),
                                SOFT,
                            ),
                        };
                        widgets::text(ui, words, body(15.0), color);
                        if let Some(site) = &saving {
                            let words = format!("Then Veyl saves your login for {site}");
                            widgets::text(ui, words, bold(15.0), accent);
                        }
                    });
                    match l.with {
                        With::Hello => {
                            let w = ui.available_width();
                            let go =
                                button(ui, "Unlock with Windows Hello", Kind::Primary, Some(w));
                            if std::mem::take(&mut l.focus) {
                                go.request_focus();
                            }
                            submit = go.clicked();
                        }
                        With::Pin => submit = pin_pad(ui, &mut l, busy || wait.is_some()),
                        With::Password | With::Recovery => {
                            let recovery = l.with == With::Recovery;
                            let id = Id::unique(("lock", l.id, recovery));
                            let r = Field {
                                label: if recovery { "Recovery code" } else { "Master password" },
                                hint: if recovery { "XXXX-XXXX-XXXX-..." } else { "" },
                                secret: !recovery,
                                mono: recovery,
                                show_label: false,
                                ..Default::default()
                            }
                            .show(ui, id, &mut l.text);
                            if std::mem::take(&mut l.focus) {
                                r.request_focus();
                            }
                            let enter =
                                r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                            let w = ui.available_width();
                            let go = button(ui, "Unlock vault", Kind::Primary, Some(w)).clicked();
                            submit = (enter || go) && !l.text.is_empty();
                        }
                    }
                    let w = ui.available_width();
                    let (now, has_pin, has_hello) = (l.with, l.has_pin, l.has_hello);
                    let mut offer = |ui: &mut Ui, on: bool, label: &str, with: With| {
                        if on && button(ui, label, Kind::Plain, Some(w)).clicked() {
                            l.switch(with);
                        }
                    };
                    let other = now != With::Hello && now != With::Recovery;
                    offer(ui, has_hello && other, "Use Windows Hello", With::Hello);
                    offer(ui, now == With::Hello && has_pin, "Use PIN instead", With::Pin);
                    offer(ui, now == With::Hello, "Use master password", With::Password);
                    offer(ui, now == With::Pin, "Use master password", With::Password);
                    offer(ui, now == With::Password && has_pin, "Use PIN instead", With::Pin);
                    let forgot = now == With::Password && info.has_recovery_code;
                    offer(ui, forgot, "I forgot my master password", With::Recovery);
                    offer(ui, now == With::Recovery, "Back to master password", With::Password);
                });
            });
            ui.add_space(4.0);
            if self.home.is_some() {
                widgets::text(ui, "Sample vaults. The PIN is 123456.", body(15.0), SOFT);
                leave = button(ui, "Leave the demo", Kind::Plain, None).clicked();
            } else if !busy {
                ui.horizontal(|ui| {
                    // Two buttons, centred by hand.
                    ui.add_space((ui.available_width() - 276.0).max(0.0) / 2.0);
                    create = button(ui, "New profile", Kind::Plain, Some(128.0)).clicked();
                    restore = button(ui, "Restore a backup", Kind::Plain, Some(140.0)).clicked();
                });
            }
            for note in &self.damaged {
                widgets::text(ui, format!("Could not read {note}"), body(14.0), WARN);
            }
        });

        if wait.is_some() {
            ui.ctx().request_repaint_after(Duration::from_millis(250));
        }
        if leave {
            self.leave_demo();
            return Screen::Blank;
        }
        if create {
            return Screen::Setup(crate::setup::Setup::new(false));
        }
        if restore {
            return Screen::Restore(self.restore_screen(Some(l.id)));
        }
        if let Some(id) = pick {
            return Screen::Lock(Lock::new(&self.place, id));
        }
        if submit && !busy {
            self.try_unlock(&mut l);
        }
        Screen::Lock(l)
    }

    fn try_unlock(&mut self, l: &mut Lock) {
        l.message = None;
        let (place, id, with) = (self.place.clone(), l.id, l.with);
        let text = Secret::new(l.text.as_str());
        self.run(move || -> Then {
            let result = match with {
                With::Hello => hello::unlock(&place.dir, id, &crate::hello::Hello),
                With::Pin => pin::unlock(&place.dir, id, &text, &*place.store),
                With::Password => place.dir.unlock(id, &text),
                With::Recovery => RecoveryCode::parse(text.expose())
                    .and_then(|code| place.dir.unlock_with_recovery(id, &code)),
            };
            // Judging every password takes a moment, so do it here too.
            let result = result.map(Open::new);
            Box::new(move |app| match result {
                Ok(mut open) => {
                    if with == With::Recovery {
                        open.modal = Some(Modal::password(true));
                    }
                    app.opened(open);
                }
                Err(e) => {
                    let place = app.place.clone();
                    if let Screen::Lock(l) = &mut app.screen {
                        l.failed(&place, e);
                    }
                }
            })
        });
    }
}

fn profile_pills(
    ui: &mut Ui,
    profiles: &[veyl_core::ProfileInfo],
    current: veyl_core::Id,
) -> Option<veyl_core::Id> {
    let mut picked = None;
    // Measure first, to centre each row.
    let widths: Vec<f32> = profiles
        .iter()
        .map(|p| {
            let g = ui.painter().layout_no_wrap(p.name.clone(), body(15.0), TEXT);
            (g.size().x + 42.0).min(170.0)
        })
        .collect();
    let room = ui.available_width();
    let mut rows: Vec<(f32, Vec<usize>)> = vec![(0.0, vec![])];
    for (i, w) in widths.iter().enumerate() {
        let (used, items) = rows.last_mut().expect("never empty");
        if !items.is_empty() && *used + 6.0 + w > room {
            rows.push((*w, vec![i]));
        } else {
            *used += w + if items.is_empty() { 0.0 } else { 6.0 };
            items.push(i);
        }
    }
    ui.spacing_mut().item_spacing.y = 8.0;
    for (used, items) in rows {
        let (row, _) = ui.allocate_exact_size(vec2(room, 40.0), Sense::hover());
        let mut x = row.center().x - used / 2.0;
        for i in items {
            let p = &profiles[i];
            let rect = egui::Rect::from_min_size(egui::pos2(x, row.top()), vec2(widths[i], 40.0));
            x += widths[i] + 6.0;
            let r = ui.interact(rect, ui.scope_id().with(p.id), Sense::click());
            let on = p.id == current;
            r.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, on, &p.name));
            let t = crate::theme::glide(ui.ctx(), r.id.with("on"), on, 0.2);
            let h = if r.hovered() || r.has_focus() { 1.0 } else { 0.0 };
            let [cr, cg, cb] = p.color.rgb();
            let c = Color32::from_rgb(cr, cg, cb);
            ui.painter().rect_filled(rect, 20.0, fade(c, 0.2 * t + 0.08 * h));
            let edge = Stroke::new(1.0, mix(LINE, c, (0.7 * t).max(0.5 * h)));
            ui.painter().rect_stroke(rect, 20.0, edge, egui::StrokeKind::Inside);
            ui.painter().circle_filled(rect.left_center() + vec2(17.0, 0.0), 5.0, c);
            let ink = mix(SOFT, Color32::WHITE, t);
            let at = rect.left_center() + vec2(29.0, 0.0);
            widgets::line(ui, at, Align2::LEFT_CENTER, widths[i] - 40.0, &p.name, body(15.0), ink);
            if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() && !on {
                picked = Some(p.id);
            }
        }
    }
    picked
}

/// Dots and digits. True once six digits are in.
fn pin_pad(ui: &mut Ui, l: &mut Lock, blocked: bool) -> bool {
    let accent = accent(ui.ctx());
    let mut offset = 0.0;
    if let Some(at) = l.shake {
        let t = at.elapsed().as_secs_f32() / 0.4;
        if t < 1.0 && !is_still(ui.ctx()) {
            offset = (t * 28.0).sin() * 9.0 * (1.0 - t);
            ui.ctx().request_repaint();
        } else {
            l.shake = None;
        }
    }
    let (row, r) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::hover());
    let count = l.text.len();
    r.widget_info(|| {
        WidgetInfo::labeled(Role::Label, true, format!("{count} of 6 digits entered"))
    });
    for i in 0..6 {
        let c = row.center() + vec2((i as f32 - 2.5) * 30.0 + offset, 0.0);
        let on = i < count;
        let t = crate::theme::glide(ui.ctx(), r.id.with(i), on, 0.12);
        ui.painter().circle_filled(c, 7.0 + 5.0 * t, fade(accent, 0.18 * t));
        ui.painter().circle(c, 7.0, fade(accent, t), Stroke::new(1.5, mix(DIM, accent, t)));
    }

    let mut digits = String::new();
    let mut back = false;
    let mut clear = false;
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing = vec2(10.0, 9.0);
        let w = (ui.available_width() - 20.0) / 3.0;
        ui.add_enabled_ui(!blocked, |ui| {
            for keys in
                [["1", "2", "3"], ["4", "5", "6"], ["7", "8", "9"], ["Clear", "0", "Delete"]]
            {
                ui.horizontal(|ui| {
                    for key in keys {
                        if pad_key(ui, key, w).clicked() {
                            match key {
                                "Clear" => clear = true,
                                "Delete" => back = true,
                                d => digits.push_str(d),
                            }
                        }
                    }
                });
            }
        });
    });
    if !blocked {
        ui.input(|i| {
            for event in &i.events {
                match event {
                    egui::Event::Text(t) => digits.extend(t.chars().filter(char::is_ascii_digit)),
                    egui::Event::Key { key: egui::Key::Backspace, pressed: true, .. } => {
                        back = true
                    }
                    _ => {}
                }
            }
        });
    }
    if clear {
        l.text.clear();
    }
    if back {
        l.text.pop();
    }
    if digits.is_empty() || l.text.len() >= 6 {
        return false;
    }
    l.message = None;
    let room = 6 - l.text.len();
    l.text.extend(digits.chars().take(room));
    zeroize::Zeroize::zeroize(&mut digits);
    l.text.len() == 6
}

fn pad_key(ui: &mut Ui, label: &str, width: f32) -> egui::Response {
    let (rect, r) = ui.allocate_exact_size(vec2(width, 52.0), Sense::click());
    r.widget_info(|| WidgetInfo::labeled(Role::Button, ui.is_enabled(), label));
    let accent = accent(ui.ctx());
    let hot = r.hovered() || r.has_focus();
    let h = crate::theme::glide(ui.ctx(), r.id, hot, 0.12);
    let down = crate::theme::glide(ui.ctx(), r.id.with("d"), r.is_pointer_button_down_on(), 0.08);
    let p = ui.painter();
    if h > 0.0 {
        let glow =
            egui::Shadow { offset: [0, 0], blur: 18, spread: 0, color: fade(accent, 0.25 * h) };
        p.add(glow.as_shape(rect, 16));
    }
    p.rect_filled(rect, 16.0, mix(Color32::from_rgb(25, 38, 64), accent, 0.06 * h + 0.24 * down));
    let edge = Stroke::new(1.0, mix(Color32::from_rgb(62, 80, 114), accent, h));
    p.rect_stroke(rect, 16.0, edge, egui::StrokeKind::Inside);
    let font = if label.len() > 1 { bold(14.0) } else { title(21.0) };
    p.text(rect.center(), Align2::CENTER_CENTER, label, font, TEXT);
    r.on_hover_cursor(egui::CursorIcon::PointingHand)
}
