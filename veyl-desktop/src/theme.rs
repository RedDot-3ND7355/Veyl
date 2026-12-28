//! Colours, fonts and the frosted glass look.

use eframe::egui::{
    self, epaint::RectShape, Color32, ColorImage, Context, CornerRadius, FontData, FontDefinitions,
    FontFamily, FontId, Id, Pos2, Rect, Shadow, Shape, Stroke, StrokeKind, TextureHandle,
    TextureOptions,
};

pub const INK: Color32 = Color32::from_rgb(5, 9, 18);
pub const WELL: Color32 = Color32::from_rgb(8, 14, 28);
pub const TEXT: Color32 = Color32::from_rgb(241, 246, 255);
pub const SOFT: Color32 = Color32::from_rgb(185, 199, 221);
pub const DIM: Color32 = Color32::from_rgb(159, 176, 202);
pub const LINE: Color32 = Color32::from_rgb(45, 60, 88);
pub const GOOD: Color32 = Color32::from_rgb(124, 229, 181);
pub const WARN: Color32 = Color32::from_rgb(255, 176, 122);
pub const DANGER: Color32 = Color32::from_rgb(255, 154, 168);
pub const GOLD: Color32 = Color32::from_rgb(255, 201, 122);
pub const VIOLET: Color32 = Color32::from_rgb(154, 128, 255);

/// Accent colours offered for profiles.
pub const ACCENTS: [(&str, [u8; 3]); 6] = [
    ("Cyan", [0x4f, 0xd8, 0xff]),
    ("Violet", [0x9d, 0x8c, 0xff]),
    ("Green", [0x5f, 0xe0, 0xa0]),
    ("Amber", [0xff, 0xc1, 0x5e]),
    ("Pink", [0xff, 0x8f, 0xc7]),
    ("Coral", [0xff, 0x8d, 0x7a]),
];

pub fn body(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}
pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}
pub fn title(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("title".into()))
}
pub fn brand(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("brand".into()))
}
pub fn mono(size: f32) -> FontId {
    FontId::new(size, FontFamily::Monospace)
}

pub fn fade(color: Color32, by: f32) -> Color32 {
    color.gamma_multiply(by)
}

pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    a.lerp_to_gamma(b, t.clamp(0.0, 1.0))
}

/// Whether motion is switched off, by the person or by the system.
pub fn set_still(ctx: &Context, still: bool) {
    ctx.data_mut(|d| d.insert_temp(Id::unique("still"), still));
}

pub fn is_still(ctx: &Context) -> bool {
    ctx.data(|d| d.get_temp(Id::unique("still"))).unwrap_or(false)
}

/// Moves from 0 to 1 and back as `on` changes. At once when motion is off.
pub fn glide(ctx: &Context, id: Id, on: bool, seconds: f32) -> f32 {
    if is_still(ctx) {
        return if on { 1.0 } else { 0.0 };
    }
    ctx.animate_bool_with_time(id, on, seconds)
}

pub fn glide_to(ctx: &Context, id: Id, target: f32, seconds: f32) -> f32 {
    if is_still(ctx) {
        return target;
    }
    ctx.animate_value_with_time(id, target, seconds)
}

/// Whether the system asks programs to go easy on animation.
#[cfg(windows)]
pub fn system_wants_still() -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SystemParametersInfoW, SPI_GETCLIENTAREAANIMATION,
    };
    let mut on: i32 = 1;
    // SAFETY: this query writes one BOOL to the pointer, which is an i32 that
    // outlives the call.
    let ok =
        unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut on).cast(), 0) };
    ok != 0 && on == 0
}

#[cfg(not(windows))]
pub fn system_wants_still() -> bool {
    false
}

/// Ease-out, for panels and pop-ups.
pub fn ease(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

pub fn install(ctx: &Context) {
    let mut fonts = FontDefinitions::default();
    let fallback = fonts.families[&FontFamily::Proportional].clone();
    for (name, family, bytes) in [
        (
            "figtree",
            FontFamily::Proportional,
            &include_bytes!("../assets/fonts/Figtree-Regular.ttf")[..],
        ),
        (
            "figtree-bold",
            FontFamily::Name("bold".into()),
            &include_bytes!("../assets/fonts/Figtree-SemiBold.ttf")[..],
        ),
        (
            "sora",
            FontFamily::Name("title".into()),
            &include_bytes!("../assets/fonts/Sora-Medium.ttf")[..],
        ),
        (
            "sora-bold",
            FontFamily::Name("brand".into()),
            &include_bytes!("../assets/fonts/Sora-SemiBold.ttf")[..],
        ),
        (
            "jetbrains",
            FontFamily::Monospace,
            &include_bytes!("../assets/fonts/JetBrainsMono-Medium.ttf")[..],
        ),
    ] {
        fonts.font_data.insert(name.into(), FontData::from_static(bytes).into());
        let list = fonts.families.entry(family).or_insert_with(|| fallback.clone());
        list.insert(0, name.into());
    }
    ctx.set_fonts(fonts);
    ctx.set_theme(egui::Theme::Dark);
    ctx.all_styles_mut(|style| {
        style.spacing.item_spacing = egui::vec2(10.0, 10.0);
        style.spacing.scroll = egui::style::ScrollStyle::thin();
        style.interaction.selectable_labels = false;
        for (text, font) in [
            (egui::TextStyle::Body, body(15.0)),
            (egui::TextStyle::Button, bold(15.0)),
            (egui::TextStyle::Small, body(13.5)),
            (egui::TextStyle::Heading, title(24.0)),
            (egui::TextStyle::Monospace, mono(15.0)),
        ] {
            style.text_styles.insert(text, font);
        }
        let v = &mut style.visuals;
        v.override_text_color = Some(TEXT);
        v.panel_fill = INK;
        v.extreme_bg_color = WELL;
        v.window_fill = Color32::from_rgb(13, 23, 43);
        v.window_stroke = Stroke::new(1.0, LINE);
        for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active] {
            w.bg_fill = Color32::from_rgb(52, 70, 104);
            w.fg_stroke = Stroke::new(1.5, TEXT);
        }
        v.selection.bg_fill = Color32::from_rgb(38, 82, 120);
    });
    set_accent(ctx, Color32::from_rgb(0x4f, 0xd8, 0xff));
}

/// The open profile's colour. It glides to a new value when that changes.
pub fn accent(ctx: &Context) -> Color32 {
    ctx.data(|d| d.get_temp(Id::unique("accent"))).unwrap_or(VIOLET)
}

pub fn set_accent(ctx: &Context, target: Color32) {
    let part = |n: &str, v: u8| glide_to(ctx, Id::unique(("accent", n)), v.into(), 0.35) as u8;
    let now =
        Color32::from_rgb(part("r", target.r()), part("g", target.g()), part("b", target.b()));
    ctx.data_mut(|d| d.insert_temp(Id::unique("accent"), now));
}

/// Folds of cloth behind everything. Glass panels show a softer version of
/// the same picture, which reads as frosted glass without a blur shader.
#[derive(Clone)]
pub struct Backdrop {
    sharp: [TextureHandle; 2],
    soft: [TextureHandle; 2],
    sheen: TextureHandle,
    pub logo: TextureHandle,
}

impl Backdrop {
    pub fn new(ctx: &Context) -> Self {
        let tex = |name: &str, image| ctx.load_texture(name, image, TextureOptions::LINEAR);
        Self {
            sharp: [
                tex("veil-l", veil(720, 450, 0.004, false)),
                tex("veil-r", veil(720, 450, 0.004, true)),
            ],
            soft: [
                tex("veil-ls", veil(180, 112, 0.05, false)),
                tex("veil-rs", veil(180, 112, 0.05, true)),
            ],
            sheen: tex("sheen", sheen()),
            logo: tex(
                "logo",
                ColorImage::from_rgba_unmultiplied(
                    [128, 128],
                    include_bytes!("../assets/logo-128.rgba"),
                ),
            ),
        }
    }

    pub fn store(self, ctx: &Context) {
        ctx.data_mut(|d| d.insert_temp(Id::unique("backdrop"), self));
    }

    pub fn get(ctx: &Context) -> Self {
        ctx.data(|d| d.get_temp(Id::unique("backdrop"))).expect("stored at startup")
    }

    pub fn paint(&self, ui: &egui::Ui, rect: Rect) {
        let p = ui.painter();
        p.rect_filled(rect, 0.0, INK);
        let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
        p.image(self.sharp[0].id(), rect, uv, accent(ui.ctx()));
        p.image(self.sharp[1].id(), rect, uv, VIOLET);
    }

    /// A frosted panel. `glow` from 0 to 1 lights the edge in the accent.
    pub fn glass(&self, ctx: &Context, rect: Rect, radius: u8, glow: f32) -> Shape {
        let screen = ctx.content_rect();
        let accent = accent(ctx);
        let at = |p: Pos2| {
            Pos2::new(
                (p.x - screen.left()) / screen.width().max(1.0),
                (p.y - screen.top()) / screen.height().max(1.0),
            )
        };
        let uv = Rect::from_min_max(at(rect.min), at(rect.max));
        let full = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
        let corner = CornerRadius::same(radius);
        let layer = |tex: &TextureHandle, tint, uv| {
            Shape::from(RectShape::filled(rect, corner, tint).with_texture(tex.id(), uv))
        };
        let mut shapes = vec![Shadow {
            offset: [0, 10],
            blur: 36,
            spread: 0,
            color: Color32::from_black_alpha(90),
        }
        .as_shape(rect, corner)
        .into()];
        if glow > 0.0 {
            let glow_shadow =
                Shadow { offset: [0, 0], blur: 38, spread: 2, color: fade(accent, 0.2 * glow) };
            shapes.push(glow_shadow.as_shape(rect, corner).into());
        }
        shapes.extend([
            RectShape::filled(rect, corner, Color32::from_rgb(12, 21, 40)).into(),
            layer(&self.soft[0], fade(accent, 0.6), uv),
            layer(&self.soft[1], fade(VIOLET, 0.6), uv),
            layer(&self.sheen, Color32::WHITE, full),
            RectShape::stroke(
                rect,
                corner,
                Stroke::new(1.0, mix(Color32::from_rgb(52, 68, 98), accent, 0.62 * glow)),
                StrokeKind::Inside,
            )
            .into(),
        ]);
        Shape::Vec(shapes)
    }
}

/// White cloth on transparent, tinted when painted. `edge` is how soft the
/// fold lines are, as a share of the width.
fn veil(w: usize, h: usize, edge: f32, right: bool) -> ColorImage {
    use std::f32::consts::TAU;
    let mut px = Vec::with_capacity(w * h);
    for y in 0..h {
        let t = y as f32 / h as f32;
        // Where each fold ends, measured from its side of the window.
        let folds = [
            (0.27 - 0.17 * t + 0.045 * (TAU * (t * 0.9 + 0.08)).sin(), 0.34),
            (0.17 - 0.11 * t + 0.035 * (TAU * (t * 1.05 + 0.3)).sin(), 0.30),
            (0.07 - 0.03 * t + 0.03 * (TAU * (t * 0.8 + 0.6)).sin(), 0.24),
        ];
        for x in 0..w {
            let mut s = (x as f32 + 0.5) / w as f32;
            if right {
                s = 1.0 - s;
            }
            let mut a = 0.0f32;
            for (end, strength) in folds {
                let inside = ((end - s) / edge.max(1.0 / w as f32) + 0.5).clamp(0.0, 1.0);
                let inside = inside * inside * (3.0 - 2.0 * inside);
                // Brightest along the hem, falling into shadow behind it.
                let depth = (end - s).max(0.0);
                a += inside * strength * (0.22 + 0.78 * (-depth / 0.055).exp());
            }
            let level = (a.min(0.85) * (1.0 - 0.35 * t) * 255.0) as u8;
            px.push(Color32::from_rgba_premultiplied(level, level, level, level));
        }
    }
    ColorImage::new([w, h], px)
}

/// Light catching the top left of a pane.
fn sheen() -> ColorImage {
    let n = 64;
    let px = (0..n * n)
        .map(|i| {
            let (x, y) = ((i % n) as f32 / n as f32, (i / n) as f32 / n as f32);
            let a = (0.13 * (1.0 - (x * 0.7 + y) / 0.95)).max(0.012);
            let v = |c: f32| (a * c * 255.0) as u8;
            Color32::from_rgba_premultiplied(v(0.62), v(0.76), v(1.0), v(1.0))
        })
        .collect();
    ColorImage::new([n, n], px)
}
