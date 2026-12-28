//! Controls in Veyl's style. Each reports a role and a label, so screen
//! readers and keyboard users get the same app.

use eframe::egui::{
    self, pos2, vec2, Align2, Color32, CornerRadius, FontId, Id, Rect, Response, Role, Sense,
    Shadow, Stroke, StrokeKind, TextEdit, Ui, UiBuilder, Vec2, WidgetInfo,
};
use veyl_core::Strength;

use crate::{
    icons::{self, Icon},
    theme::{self, *},
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Primary,
    Plain,
    Danger,
}

fn hover(ui: &Ui, r: &Response) -> f32 {
    crate::theme::glide(ui.ctx(), r.id.with("hover"), r.hovered() || r.has_focus(), 0.14)
}

fn focus_ring(ui: &Ui, r: &Response, rect: Rect, radius: u8) {
    if r.has_focus() {
        let ring = Stroke::new(2.0, accent(ui.ctx()));
        ui.painter().rect_stroke(rect.expand(2.0), radius + 2, ring, StrokeKind::Outside);
    }
}

/// One line of text, cut with an ellipsis at `width`. Returns where it went.
pub fn line(
    ui: &Ui,
    pos: egui::Pos2,
    align: Align2,
    width: f32,
    text: &str,
    font: FontId,
    color: Color32,
) -> Rect {
    let mut job = egui::text::LayoutJob::simple_singleline(text.into(), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(width);
    let galley = ui.painter().layout_job(job);
    let rect = align.anchor_size(pos, galley.size());
    ui.painter().galley(rect.min, galley, color);
    rect
}

pub fn text(ui: &mut Ui, text: impl Into<String>, font: FontId, color: Color32) -> Response {
    ui.label(egui::RichText::new(text).font(font).color(color))
}

pub fn button(ui: &mut Ui, label: &str, kind: Kind, width: Option<f32>) -> Response {
    let font = bold(15.0);
    let natural = ui.painter().layout_no_wrap(label.into(), font.clone(), TEXT).size().x + 36.0;
    let size = vec2(width.unwrap_or(natural), 44.0);
    let (rect, r) = ui.allocate_exact_size(size, Sense::click());
    r.widget_info(|| WidgetInfo::labeled(Role::Button, ui.is_enabled(), label));
    let (h, accent) = (hover(ui, &r), accent(ui.ctx()));
    let p = ui.painter();
    let ink = match kind {
        Kind::Primary => {
            let glow = Shadow {
                offset: [0, 0],
                blur: 22,
                spread: 0,
                color: fade(accent, 0.28 + 0.22 * h),
            };
            p.add(glow.as_shape(rect, 13));
            p.rect_filled(rect, 13.0, mix(accent, Color32::WHITE, 0.22 * h));
            Color32::from_rgb(6, 16, 28)
        }
        _ => {
            let (edge, ink) = if kind == Kind::Danger { (DANGER, DANGER) } else { (accent, TEXT) };
            p.rect_filled(rect, 13.0, mix(Color32::from_rgb(24, 36, 60), edge, 0.05 + 0.12 * h));
            let line = Stroke::new(1.0, mix(Color32::from_rgb(66, 84, 118), edge, h));
            p.rect_stroke(rect, 13.0, line, StrokeKind::Inside);
            ink
        }
    };
    let at = rect.center() + vec2(0.0, if r.is_pointer_button_down_on() { 1.0 } else { 0.0 });
    line(ui, at, Align2::CENTER_CENTER, rect.width() - 12.0, label, font, ink);
    focus_ring(ui, &r, rect, 13);
    r.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Two buttons sharing a row. Returns which was clicked.
pub fn button_pair(ui: &mut Ui, a: (&str, Kind), b: (&str, Kind)) -> (bool, bool) {
    let w = (ui.available_width() - 10.0) / 2.0;
    ui.horizontal(|ui| {
        (button(ui, a.0, a.1, Some(w)).clicked(), button(ui, b.0, b.1, Some(w)).clicked())
    })
    .inner
}

pub fn icon_button(ui: &mut Ui, icon: Icon, label: &str) -> Response {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(40.0), Sense::hover());
    let id = ui.scope_id().with((label, rect.min.x as i32, rect.min.y as i32));
    icon_button_at(ui, rect, id, icon, label, SOFT)
}

pub fn icon_button_at(
    ui: &Ui,
    rect: Rect,
    id: Id,
    icon: Icon,
    label: &str,
    color: Color32,
) -> Response {
    let r = ui.interact(rect, id, Sense::click());
    r.widget_info(|| WidgetInfo::labeled(Role::Button, ui.is_enabled(), label));
    let h = hover(ui, &r);
    ui.painter().rect_filled(rect, 11.0, fade(Color32::from_rgb(160, 195, 240), 0.14 * h));
    icons::paint(ui.painter(), icon, rect, 20.0, mix(color, Color32::WHITE, 0.4 * h));
    focus_ring(ui, &r, rect, 11);
    r.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(label)
}

pub struct Field<'a> {
    pub label: &'a str,
    pub hint: &'a str,
    pub secret: bool,
    pub mono: bool,
    pub rows: usize,
    pub show_label: bool,
}

impl Default for Field<'_> {
    fn default() -> Self {
        Self { label: "", hint: "", secret: false, mono: false, rows: 1, show_label: true }
    }
}

impl Field<'_> {
    pub fn show(self, ui: &mut Ui, id: Id, value: &mut String) -> Response {
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = 5.0;
            if self.show_label {
                text(ui, self.label, body(14.0), SOFT);
            }
            let width = ui.available_width();
            let height = if self.rows > 1 { 22.0 * self.rows as f32 + 20.0 } else { 44.0 };
            let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
            let focused = ui.memory(|m| m.has_focus(id));
            let t = crate::theme::glide(ui.ctx(), id.with("focus"), focused, 0.14);
            let edge = mix(Color32::from_rgb(58, 76, 108), accent(ui.ctx()), t);
            ui.painter().rect_filled(rect, 12.0, WELL);
            ui.painter().rect_stroke(
                rect,
                12.0,
                Stroke::new(1.0 + 0.5 * t, edge),
                StrokeKind::Inside,
            );
            let font = if self.mono { mono(15.0) } else { body(15.5) };
            let hint = egui::RichText::new(self.hint).color(Color32::from_rgb(141, 157, 184));
            let edit = if self.rows > 1 {
                TextEdit::multiline(value).desired_rows(self.rows)
            } else {
                TextEdit::singleline(value).align(Align2::LEFT_CENTER)
            };
            let inner = rect.shrink2(vec2(14.0, if self.rows > 1 { 10.0 } else { 4.0 }));
            ui.scope_builder(UiBuilder::new().max_rect(inner), |ui| {
                let edit = edit
                    .id(id)
                    .font(font)
                    .password(self.secret)
                    .hint_text(hint)
                    .frame(egui::Frame::NONE)
                    .margin(0)
                    .desired_width(inner.width())
                    .min_size(vec2(inner.width(), inner.height()));
                if self.rows > 1 {
                    egui::ScrollArea::vertical()
                        .id_salt(id)
                        .max_height(inner.height())
                        .show(ui, |ui| ui.add(edit))
                        .inner
                } else {
                    ui.add(edit)
                }
            })
            .inner
            .accessible_name(self.label)
        })
        .inner
    }
}

/// Puts the cursor in a form's first field when nothing has focus yet.
pub fn start_here(ui: &Ui, r: &Response) {
    if ui.memory(|m| m.focused().is_none()) {
        r.request_focus();
    }
}

/// Enter was pressed in this field.
pub fn entered(ui: &Ui, r: &Response) -> bool {
    r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))
}

/// A row of mutually exclusive choices. True when the choice changed.
pub fn segments<T: PartialEq + Copy>(ui: &mut Ui, value: &mut T, options: &[(T, &str)]) -> bool {
    let font = body(14.5);
    let widths: Vec<f32> = options
        .iter()
        .map(|(_, l)| ui.painter().layout_no_wrap((*l).into(), font.clone(), TEXT).size().x + 28.0)
        .collect();
    let (rect, _) =
        ui.allocate_exact_size(vec2(widths.iter().sum::<f32>() + 8.0, 44.0), Sense::hover());
    ui.painter().rect_filled(rect, 14.0, fade(WELL, 0.8));
    ui.painter().rect_stroke(
        rect,
        14.0,
        Stroke::new(1.0, Color32::from_rgb(48, 64, 94)),
        StrokeKind::Inside,
    );
    let mut x = rect.left() + 4.0;
    let mut changed = false;
    for ((option, label), w) in options.iter().zip(widths) {
        let cell = Rect::from_min_size(pos2(x, rect.top() + 4.0), vec2(w, 36.0));
        x += w;
        let on = *value == *option;
        let id = ui.scope_id().with((*label, rect.min.x as i32, rect.min.y as i32));
        let r = ui.interact(cell, id, Sense::click());
        r.widget_info(|| WidgetInfo::selected(Role::RadioButton, ui.is_enabled(), on, *label));
        let t = crate::theme::glide(ui.ctx(), r.id.with("on"), on, 0.16);
        let a = accent(ui.ctx());
        ui.painter().rect_filled(cell, 10.0, fade(a, 0.28 * t + 0.07 * hover(ui, &r)));
        let ink = mix(SOFT, Color32::WHITE, t);
        ui.painter().text(cell.center(), Align2::CENTER_CENTER, label, font.clone(), ink);
        focus_ring(ui, &r, cell, 10);
        if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() && !on {
            *value = *option;
            changed = true;
        }
    }
    changed
}

pub fn checkbox(ui: &mut Ui, on: &mut bool, label: &str) -> Response {
    let (rect, mut r) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::click());
    if r.clicked() {
        *on = !*on;
        r.mark_changed();
    }
    r.widget_info(|| WidgetInfo::selected(Role::CheckBox, ui.is_enabled(), *on, label));
    let t = crate::theme::glide(ui.ctx(), r.id, *on, 0.12);
    let a = accent(ui.ctx());
    let tick = Rect::from_center_size(rect.left_center() + vec2(10.0, 0.0), Vec2::splat(20.0));
    let p = ui.painter();
    p.rect_filled(tick, 6.0, mix(WELL, a, t));
    let edge = mix(Color32::from_rgb(98, 116, 150), a, t.max(hover(ui, &r)));
    p.rect_stroke(tick, 6.0, Stroke::new(1.3, edge), StrokeKind::Inside);
    if t > 0.0 {
        let c = tick.center();
        let points = vec![c + vec2(-4.5, 0.2), c + vec2(-1.3, 3.6), c + vec2(4.8, -3.6)];
        p.line(points, Stroke::new(2.0, fade(Color32::from_rgb(6, 16, 28), t)));
    }
    let at = rect.left_center() + vec2(30.0, 0.0);
    line(ui, at, Align2::LEFT_CENTER, rect.width() - 30.0, label, body(15.0), TEXT);
    focus_ring(ui, &r, rect, 8);
    r.on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub fn swatches(ui: &mut Ui, value: &mut [u8; 3]) {
    ui.horizontal(|ui| {
        for (name, rgb) in ACCENTS {
            let (rect, r) = ui.allocate_exact_size(Vec2::splat(36.0), Sense::click());
            let (on, c) = (*value == rgb, Color32::from_rgb(rgb[0], rgb[1], rgb[2]));
            r.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, on, name));
            let t = crate::theme::glide(ui.ctx(), r.id, on, 0.14);
            ui.painter().circle_filled(rect.center(), 11.0 + 2.0 * hover(ui, &r), c);
            ui.painter().circle_stroke(rect.center(), 16.5, Stroke::new(2.0, fade(c, t)));
            focus_ring(ui, &r, rect, 18);
            if r.on_hover_text(name).clicked() {
                *value = rgb;
            }
        }
    });
}

pub fn strength_color(s: Strength) -> Color32 {
    match s {
        Strength::Weak => WARN,
        Strength::Fair => GOLD,
        Strength::Strong => GOOD,
    }
}

pub fn meter(ui: &mut Ui, (level, value): (Strength, f32)) {
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 6.0), Sense::hover());
    let value = crate::theme::glide_to(ui.ctx(), r.id, value, 0.2);
    ui.painter().rect_filled(rect, 3.0, Color32::from_rgb(38, 52, 80));
    let mut bar = rect;
    bar.set_width(rect.width() * value);
    ui.painter().rect_filled(bar, 3.0, strength_color(level));
}

/// Lays out `add` inside a frosted panel that grows to fit.
pub fn panel<R>(
    ui: &mut Ui,
    width: f32,
    margin: f32,
    radius: u8,
    glow: f32,
    add: impl FnOnce(&mut Ui) -> R,
) -> egui::InnerResponse<R> {
    let behind = ui.painter().add(egui::Shape::Noop);
    let min = pos2(ui.cursor().center().x - width / 2.0, ui.cursor().top());
    let max = pos2(min.x + width, f32::INFINITY);
    let inner = Rect::from_min_max(min, max).shrink(margin);
    let out = ui.scope_builder(
        UiBuilder::new().max_rect(inner).layout(egui::Layout::top_down(egui::Align::Min)),
        |ui| {
            ui.set_width(width - 2.0 * margin);
            add(ui)
        },
    );
    let rect = Rect::from_min_size(min, vec2(width, out.response.rect.height() + 2.0 * margin));
    ui.painter().set(behind, theme::Backdrop::get(ui.ctx()).glass(ui.ctx(), rect, radius, glow));
    ui.advance_cursor_after_rect(rect);
    egui::InnerResponse::new(out.inner, out.response.with_new_rect(rect))
}

/// Shows `add` centred in the window, scrolling if the window is too short.
/// Content slides up as it first appears.
pub fn centered(ui: &mut Ui, key: &str, add: impl FnOnce(&mut Ui)) {
    let id = Id::unique(("centered", key));
    let height: f32 = ui.ctx().data(|d| d.get_temp(id)).unwrap_or(620.0);
    let t = ease(crate::theme::glide(ui.ctx(), id.with("in"), true, 0.3));
    let room = ui.available_height();
    egui::ScrollArea::vertical().id_salt(id).auto_shrink(false).show(ui, |ui| {
        ui.vertical_centered(|ui| {
            ui.add_space(((room - height) / 2.0).max(16.0) + 14.0 * (1.0 - t));
            let top = ui.cursor().top();
            add(ui);
            let now = ui.cursor().top() - top;
            if (now - height).abs() > 0.5 {
                ui.ctx().data_mut(|d| d.insert_temp(id, now));
                ui.ctx().request_repaint();
            }
            ui.add_space(16.0);
        });
    });
}

/// A pop-up over a dimmed window. False when the person dismissed it.
pub fn modal(ui: &Ui, key: &str, width: f32, add: impl FnOnce(&mut Ui)) -> bool {
    let width = width.min(ui.ctx().content_rect().width() - 32.0);
    let shown = egui::Modal::new(Id::unique(key))
        .frame(egui::Frame::NONE)
        .backdrop_color(Color32::from_rgba_unmultiplied(3, 6, 14, 200))
        .show(ui.ctx(), |ui| {
            ui.set_width(width);
            panel(ui, width, 26.0, 26, 0.7, add);
        });
    !shown.should_close()
}

pub fn logo(ui: &mut Ui, size: f32) {
    let logo = theme::Backdrop::get(ui.ctx()).logo;
    let (rect, _) = ui.allocate_exact_size(vec2(size * 2.7, size), Sense::hover());
    let mark = Rect::from_min_size(rect.min, Vec2::splat(size));
    let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    ui.painter().image(logo.id(), mark, uv, Color32::WHITE);
    let at = mark.right_center() + vec2(size * 0.3, 0.0);
    ui.painter().text(at, Align2::LEFT_CENTER, "Veyl", brand(size * 0.74), TEXT);
}

/// A round letter badge.
pub fn initial(ui: &Ui, center: egui::Pos2, radius: f32, name: &str, color: Color32) {
    let p = ui.painter();
    p.circle(
        center,
        radius,
        mix(Color32::from_rgb(10, 20, 40), color, 0.2),
        Stroke::new(1.5, color),
    );
    let letter = name.chars().next().unwrap_or('?').to_uppercase().to_string();
    p.text(center, Align2::CENTER_CENTER, letter, brand(radius * 0.85), Color32::WHITE);
}

pub const ROUND: CornerRadius = CornerRadius::same(24);
