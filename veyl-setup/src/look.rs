//! How setup looks: a dark card with a glowing teal-to-violet rim, as in the
//! approved mockup. The card, its glow and the logo tile are drawn once into
//! a picture, at the screen's own pixel size; egui draws the rest on top.

use eframe::egui::{
    self, epaint, pos2, vec2, Align2, Color32, ColorImage, CornerRadius, FontFamily, FontId, Mesh,
    Painter, Pos2, Rect, Response, Role, Sense, Shape, Stroke, StrokeKind, TextureHandle, Ui, Vec2,
    WidgetInfo,
};

pub const WINDOW: Vec2 = vec2(880.0, 720.0);
pub const CARD: Rect = Rect { min: pos2(60.0, 60.0), max: pos2(820.0, 660.0) };
const RIM: f32 = 1.5;
pub const BAR: f32 = 48.0;

pub const TEXT: Color32 = Color32::from_rgb(241, 246, 255);
pub const SOFT: Color32 = Color32::from_rgb(185, 199, 221);
pub const MUTED: Color32 = Color32::from_rgb(159, 176, 202);
pub const AMBER: Color32 = Color32::from_rgb(255, 199, 158);
pub const PINK: Color32 = Color32::from_rgb(255, 154, 168);
pub const GREEN: Color32 = Color32::from_rgb(124, 229, 181);
pub const CYAN: Color32 = Color32::from_rgb(79, 216, 255);
pub const LINK: Color32 = Color32::from_rgb(143, 230, 255);
pub const LINE: Color32 = Color32::from_rgba_premultiplied(31, 42, 62, 178);
const EDGE: Color32 = Color32::from_rgb(58, 76, 108);
const PANEL: Color32 = Color32::from_rgba_premultiplied(9, 16, 29, 168);
const PANEL_EDGE: Color32 = Color32::from_rgb(45, 60, 88);
const WELL: Color32 = Color32::from_rgba_premultiplied(7, 12, 24, 217);
const RAISED: Color32 = Color32::from_rgba_premultiplied(16, 26, 45, 204);

pub fn fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let fallback = fonts.families[&FontFamily::Proportional].clone();
    for (name, family, bytes) in [
        (
            "figtree",
            FontFamily::Proportional,
            &include_bytes!("../../veyl-desktop/assets/fonts/Figtree-Regular.ttf")[..],
        ),
        (
            "figtree-bold",
            FontFamily::Name("bold".into()),
            &include_bytes!("../../veyl-desktop/assets/fonts/Figtree-SemiBold.ttf")[..],
        ),
        (
            "sora-bold",
            FontFamily::Name("title".into()),
            &include_bytes!("../../veyl-desktop/assets/fonts/Sora-SemiBold.ttf")[..],
        ),
        (
            "jetbrains",
            FontFamily::Monospace,
            &include_bytes!("../../veyl-desktop/assets/fonts/JetBrainsMono-Medium.ttf")[..],
        ),
    ] {
        fonts.font_data.insert(name.into(), egui::FontData::from_static(bytes).into());
        fonts.families.entry(family).or_insert_with(|| fallback.clone()).insert(0, name.into());
    }
    ctx.set_fonts(fonts);
    ctx.set_theme(egui::Theme::Dark);
    ctx.all_styles_mut(|s| {
        s.visuals.panel_fill = Color32::TRANSPARENT;
        s.visuals.override_text_color = Some(TEXT);
        s.visuals.selection.bg_fill = Color32::from_rgba_unmultiplied(79, 216, 255, 90);
        s.interaction.selectable_labels = false;
    });
}

pub fn body(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}
pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}
pub fn title(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("title".into()))
}
pub fn mono(size: f32) -> FontId {
    FontId::new(size, FontFamily::Monospace)
}

// ---- The picture behind everything -------------------------------------------------

/// Colours without their alpha multiplied in, 0 to 1.
#[derive(Clone, Copy)]
struct Rgba([f32; 4]);

fn hex(rgb: u32, a: f32) -> Rgba {
    let c = |s: u32| ((rgb >> s) & 0xFF) as f32 / 255.0;
    Rgba([c(16), c(8), c(0), a])
}

fn mix(a: Rgba, b: Rgba, t: f32) -> Rgba {
    let mut out = [0.0; 4];
    for (i, o) in out.iter_mut().enumerate() {
        *o = a.0[i] + (b.0[i] - a.0[i]) * t;
    }
    Rgba(out)
}

fn stops(list: &[(f32, Rgba)], t: f32) -> Rgba {
    let t = t.clamp(0.0, 1.0);
    for pair in list.windows(2) {
        let ((t0, a), (t1, b)) = (pair[0], pair[1]);
        if t <= t1 {
            return mix(a, b, (t - t0) / (t1 - t0));
        }
    }
    list[list.len() - 1].1
}

/// Distance from a rounded rectangle's edge: below zero inside.
fn rounded(p: Pos2, rect: Rect, r: f32) -> f32 {
    let q = (p - rect.center()).abs() - (rect.size() / 2.0 - Vec2::splat(r));
    q.max(Vec2::ZERO).length() + q.x.max(q.y).min(0.0) - r
}

/// How much of a blurred shape covers a point, like CSS's box-shadow.
fn blurred(d: f32, blur: f32) -> f32 {
    let sigma = (blur / 2.0).max(0.5);
    // Half of erfc, close enough to see no difference.
    let x = d / (sigma * std::f32::consts::SQRT_2);
    let t = 1.0 / (1.0 + 0.5 * x.abs());
    let erfc = t
        * (-x * x - 1.265_512_2
            + t * (1.000_023_7
                + t * (0.374_091_96
                    + t * (0.096_784_18
                        + t * (-0.186_288_06
                            + t * (0.278_868_07
                                + t * (-1.135_204
                                    + t * (1.488_516
                                        + t * (-0.822_152_23 + t * 0.170_872_77)))))))))
            .exp();
    0.5 * if x >= 0.0 { erfc } else { 2.0 - erfc }
}

/// Premultiplied, 0 to 1.
struct Canvas {
    size: [usize; 2],
    scale: f32,
    px: Vec<[f32; 4]>,
}

impl Canvas {
    fn new(points: Vec2, scale: f32) -> Self {
        let size = [(points.x * scale).ceil() as usize, (points.y * scale).ceil() as usize];
        Self { size, scale, px: vec![[0.0; 4]; size[0] * size[1]] }
    }

    /// Paints `colour(point)` over what is there, where `cover(point)` says.
    fn paint(&mut self, area: Rect, cover: impl Fn(Pos2) -> f32, colour: impl Fn(Pos2) -> Rgba) {
        let s = self.scale;
        let x0 = ((area.min.x * s).floor().max(0.0)) as usize;
        let y0 = ((area.min.y * s).floor().max(0.0)) as usize;
        let x1 = ((area.max.x * s).ceil() as usize).min(self.size[0]);
        let y1 = ((area.max.y * s).ceil() as usize).min(self.size[1]);
        for y in y0..y1 {
            for x in x0..x1 {
                let p = pos2((x as f32 + 0.5) / s, (y as f32 + 0.5) / s);
                let k = cover(p);
                if k <= 0.0 {
                    continue;
                }
                let c = colour(p).0;
                let a = c[3] * k.min(1.0);
                let dst = &mut self.px[y * self.size[0] + x];
                for i in 0..3 {
                    dst[i] = c[i] * a + dst[i] * (1.0 - a);
                }
                dst[3] = a + dst[3] * (1.0 - a);
            }
        }
    }

    fn shadow(&mut self, rect: Rect, r: f32, offset: Vec2, blur: f32, colour: Rgba) {
        let rect = rect.translate(offset);
        self.paint(rect.expand(blur * 1.6), |p| blurred(rounded(p, rect, r), blur), |_| colour);
    }

    /// A filled rounded rectangle, smooth at the edge.
    fn fill(&mut self, rect: Rect, r: f32, colour: impl Fn(Pos2) -> Rgba) {
        let px = 1.0 / self.scale;
        self.paint(rect, |p| 0.5 - rounded(p, rect, r) / px, colour);
    }

    fn image(self) -> ColorImage {
        let bytes: Vec<u8> = self
            .px
            .iter()
            .flat_map(|p| p.map(|c| (c.clamp(0.0, 1.0) * 255.0 + 0.5) as u8))
            .collect();
        ColorImage::from_rgba_premultiplied(self.size, &bytes)
    }
}

fn glow_gradient(rect: Rect, list: &'static [(f32, Rgba)]) -> impl Fn(Pos2) -> Rgba {
    // CSS's 135 degrees: from the top left corner to the bottom right.
    move |p| {
        let d = (p - rect.min).dot(vec2(1.0, 1.0)) / rect.size().dot(vec2(1.0, 1.0));
        stops(list, d)
    }
}

static RIM_STOPS: [(f32, Rgba); 4] = [
    (0.0, Rgba([0.310, 0.847, 1.0, 1.0])),
    (0.30, Rgba([0.184, 0.718, 0.788, 1.0])),
    (0.65, Rgba([0.490, 0.420, 1.0, 1.0])),
    (1.0, Rgba([0.753, 0.545, 1.0, 1.0])),
];
static TILE_STOPS: [(f32, Rgba); 2] =
    [(0.0, Rgba([0.310, 0.847, 1.0, 1.0])), (1.0, Rgba([0.604, 0.502, 1.0, 1.0]))];

/// Where the logo tile sits.
pub fn tile_rect(content: Rect) -> Rect {
    Rect::from_min_size(content.min, vec2(76.0, 76.0))
}

/// The card, its glow, and the tile behind the logo.
pub fn backdrop(scale: f32, tile: Rect) -> ColorImage {
    let mut c = Canvas::new(WINDOW, scale);
    c.shadow(CARD, 24.0, vec2(-18.0, -10.0), 46.0, hex(0x4fd8ff, 0.38));
    c.shadow(CARD, 24.0, vec2(18.0, 14.0), 50.0, hex(0x8c6eff, 0.42));
    c.fill(CARD, 24.0, glow_gradient(CARD, &RIM_STOPS));
    let inner = CARD.shrink(RIM);
    c.fill(inner, 24.0 - RIM, |p| {
        let base = hex(0x070c18, 1.0);
        let corner = |at: Pos2, radii: Vec2, colour: Rgba| {
            let d = ((p - at) / radii).length() / 0.7;
            (colour, (1.0 - d).clamp(0.0, 1.0))
        };
        let (teal, k1) = corner(inner.min, vec2(360.0, 300.0), hex(0x1d5a6e, 0.55));
        let (violet, k2) = corner(inner.max, vec2(380.0, 360.0), hex(0x3b2f7a, 0.6));
        let c1 = mix(base, Rgba([teal.0[0], teal.0[1], teal.0[2], 1.0]), teal.0[3] * k1);
        mix(c1, Rgba([violet.0[0], violet.0[1], violet.0[2], 1.0]), violet.0[3] * k2)
    });
    c.shadow(tile, 20.0, vec2(-6.0, 8.0), 22.0, hex(0x4fd8ff, 0.35));
    c.shadow(tile, 20.0, vec2(6.0, 10.0), 24.0, hex(0x9a80ff, 0.35));
    c.fill(tile, 20.0, glow_gradient(tile, &TILE_STOPS));
    c.fill(tile.shrink(1.5), 18.5, |_| hex(0x0b1222, 1.0));
    c.image()
}

pub fn logo(ctx: &egui::Context) -> TextureHandle {
    let image = ColorImage::from_rgba_unmultiplied(
        [128, 128],
        include_bytes!("../../veyl-desktop/assets/logo-128.rgba"),
    );
    ctx.load_texture("logo", image, egui::TextureOptions::LINEAR)
}

// ---- Shapes -------------------------------------------------------------------------

/// A rounded rectangle filled left to right from `left` to `right`, with a
/// soft edge one pixel wide.
pub fn gradient(painter: &Painter, rect: Rect, r: f32, left: Color32, right: Color32) {
    let px = 1.0 / painter.ctx().pixels_per_point();
    let r = r.min(rect.height() / 2.0).min(rect.width() / 2.0);
    let outline = |grow: f32| -> Vec<Pos2> {
        let rr = (r + grow).max(0.0);
        let inner = rect.shrink(r);
        let corners = [
            (pos2(inner.max.x, inner.max.y), 0.0),
            (pos2(inner.min.x, inner.max.y), 90.0),
            (pos2(inner.min.x, inner.min.y), 180.0),
            (pos2(inner.max.x, inner.min.y), 270.0),
        ];
        let mut pts = Vec::new();
        for (c, start) in corners {
            for i in 0..=8 {
                let a = (start + 90.0 * i as f32 / 8.0f32).to_radians();
                pts.push(c + vec2(a.cos(), a.sin()) * rr);
            }
        }
        pts
    };
    let colour = |p: Pos2, fade: f32| {
        let t = ((p.x - rect.min.x) / rect.width()).clamp(0.0, 1.0);
        let c = egui::lerp(egui::Rgba::from(left)..=egui::Rgba::from(right), t);
        Color32::from(c * fade)
    };
    let (inside, outside) = (outline(-px / 2.0), outline(px / 2.0));
    let mut mesh = Mesh::default();
    let centre = rect.center();
    mesh.colored_vertex(centre, colour(centre, 1.0));
    for p in &inside {
        mesh.colored_vertex(*p, colour(*p, 1.0));
    }
    for p in &outside {
        mesh.colored_vertex(*p, colour(*p, 0.0));
    }
    let n = inside.len() as u32;
    for i in 0..n {
        let j = (i + 1) % n;
        mesh.add_triangle(0, 1 + i, 1 + j);
        mesh.add_triangle(1 + i, 1 + n + i, 1 + n + j);
        mesh.add_triangle(1 + i, 1 + n + j, 1 + j);
    }
    painter.add(Shape::mesh(mesh));
}

/// A soft glow around a rectangle, as CSS's box-shadow with no offset.
pub fn glow(painter: &Painter, rect: Rect, r: f32, blur: f32, colour: Color32) {
    let shadow = epaint::Shadow { offset: [0, 0], blur: blur as u8, spread: 0, color: colour };
    painter.add(shadow.as_shape(rect, CornerRadius::same(r as u8)));
}

/// The rounded box that rows of a card sit in.
pub fn panel(painter: &Painter, rect: Rect, edge: Option<Color32>) {
    painter.add(panel_shape(rect, edge));
}

pub fn panel_shape(rect: Rect, edge: Option<Color32>) -> Shape {
    let stroke = Stroke::new(1.0, edge.unwrap_or(PANEL_EDGE));
    Shape::Rect(epaint::RectShape::new(rect, 16.0, PANEL, stroke, StrokeKind::Inside))
}

pub fn divider(painter: &Painter, x: std::ops::RangeInclusive<f32>, y: f32) {
    painter.hline(x, y, Stroke::new(1.0, LINE));
}

/// `m5 12 5 5 9-10`, in a 24 unit box.
pub fn check(painter: &Painter, centre: Pos2, size: f32, colour: Color32) {
    let k = size / 24.0;
    let at = |x: f32, y: f32| centre + vec2(x - 12.0, y - 12.0) * k;
    painter.add(Shape::line(
        vec![at(5.0, 12.0), at(10.0, 17.0), at(19.0, 7.0)],
        Stroke::new(2.6 * k, colour),
    ));
}

/// A ring with a bright quarter that turns.
pub fn spinner(painter: &Painter, centre: Pos2, time: f64) {
    let r = 6.75;
    painter.circle_stroke(
        centre,
        r,
        Stroke::new(2.5, Color32::from_rgba_unmultiplied(79, 216, 255, 64)),
    );
    let start = (time * 5.0) as f32;
    let pts: Vec<Pos2> = (0..=12)
        .map(|i| {
            let a = start + std::f32::consts::FRAC_PI_2 * i as f32 / 12.0;
            centre + vec2(a.cos(), a.sin()) * r
        })
        .collect();
    painter.add(Shape::line(pts, Stroke::new(2.5, CYAN)));
}

/// The shield with a tick, from the uninstall screen.
pub fn shield(painter: &Painter, at: Pos2, colour: Color32) {
    let k = 22.0 / 24.0;
    let p = |x: f32, y: f32| at + vec2(x, y) * k;
    // M12 3 4 6v6c0 4.5 3.4 8.3 8 9 4.6-.7 8-4.5 8-9V6z
    let curve = |a: Vec2, b: Vec2, c: Vec2, d: Vec2, t: f32| {
        let u = 1.0 - t;
        a * u * u * u + b * 3.0 * u * u * t + c * 3.0 * u * t * t + d * t * t * t
    };
    let mut outline = vec![p(12.0, 3.0), p(4.0, 6.0), p(4.0, 12.0)];
    for (a, b, c, d) in [
        (vec2(4.0, 12.0), vec2(4.0, 16.5), vec2(7.4, 20.3), vec2(12.0, 21.0)),
        (vec2(12.0, 21.0), vec2(16.6, 20.3), vec2(20.0, 16.5), vec2(20.0, 12.0)),
    ] {
        for i in 1..=8 {
            let v = curve(a, b, c, d, i as f32 / 8.0);
            outline.push(p(v.x, v.y));
        }
    }
    outline.extend([p(20.0, 6.0), p(12.0, 3.0)]);
    let stroke = Stroke::new(2.0 * k, colour);
    painter.add(Shape::line(outline, stroke));
    painter.add(Shape::line(vec![p(9.0, 12.0), p(11.0, 14.0), p(15.0, 10.0)], stroke));
}

/// Text cut to one line, with … where it had to be cut.
pub fn one_line(
    painter: &Painter,
    text: &str,
    font: FontId,
    colour: Color32,
    width: f32,
) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_string(), font, colour);
    job.wrap = egui::text::TextWrapping {
        max_width: width,
        max_rows: 1,
        break_anywhere: true,
        overflow_character: Some('…'),
    };
    painter.layout_job(job)
}

// ---- Controls -----------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Plain,
    /// The white one, for what most people want next.
    Main,
    Danger,
    /// Small, inside a card.
    Small,
}

fn focus_ring(ui: &Ui, response: &Response, rect: Rect, r: f32) {
    if response.has_focus() {
        ui.painter().rect_stroke(
            rect.expand(3.0),
            r + 3.0,
            Stroke::new(2.0, LINK),
            StrokeKind::Outside,
        );
    }
}

/// How wide a button with this text is.
pub fn button_width(ui: &Ui, text: &str, kind: Kind) -> f32 {
    let (font, pad) = match kind {
        Kind::Plain => (body(15.0), 24.0),
        Kind::Main => (bold(15.0), 30.0),
        Kind::Danger => (bold(15.0), 26.0),
        Kind::Small => (body(14.0), 16.0),
    };
    let galley = ui.painter().layout_no_wrap(text.into(), font, TEXT);
    galley.size().x + 2.0 * pad
}

pub fn button(ui: &mut Ui, rect: Rect, text: &str, kind: Kind, enabled: bool) -> Response {
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let id = ui.scope_id().with(("button", text));
    let response = ui.interact(rect, id, sense);
    response.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, text));
    let hot = enabled && (response.hovered() || response.has_focus());
    let painter = ui.painter();
    let r = rect.height() / 2.0;
    let (fill, edge, ink, font, halo) = match kind {
        Kind::Plain | Kind::Small => (
            if hot { Color32::from_rgba_premultiplied(27, 42, 70, 230) } else { RAISED },
            Some(EDGE),
            Color32::from_rgb(230, 238, 252),
            if kind == Kind::Small { body(14.0) } else { body(15.0) },
            None,
        ),
        Kind::Main => (
            Color32::WHITE,
            None,
            Color32::from_rgb(7, 16, 31),
            bold(15.0),
            Some(Color32::from_rgba_unmultiplied(160, 220, 255, if hot { 150 } else { 115 })),
        ),
        Kind::Danger => (
            PINK,
            None,
            Color32::from_rgb(42, 7, 16),
            bold(15.0),
            Some(Color32::from_rgba_unmultiplied(255, 154, 168, if hot { 120 } else { 90 })),
        ),
    };
    let r = if kind == Kind::Small { 10.0 } else { r };
    if let Some(halo) = halo.filter(|_| enabled) {
        glow(painter, rect, r, 22.0, halo);
    }
    let fill = if enabled { fill } else { fill.gamma_multiply(0.45) };
    painter.rect(
        rect,
        r,
        fill,
        edge.map_or(Stroke::NONE, |e| Stroke::new(1.0, e)),
        StrokeKind::Inside,
    );
    let ink = if enabled { ink } else { ink.gamma_multiply(0.6) };
    painter.text(rect.center(), Align2::CENTER_CENTER, text, font, ink);
    focus_ring(ui, &response, rect, r);
    if enabled && response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    response
}

/// One row with a name, a line about it, and a switch on the right. The
/// whole row can be clicked.
pub fn switch_row(ui: &mut Ui, rect: Rect, name: &str, about: &str, on: &mut bool) -> Response {
    let id = ui.scope_id().with(("switch", name));
    let mut response = ui.interact(rect, id, Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    let value = *on;
    response.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, value, name));
    let painter = ui.painter();
    let inner = rect.shrink2(vec2(18.0, 14.0));
    painter.text(inner.left_top(), Align2::LEFT_TOP, name, title(15.0), TEXT);
    painter.text(inner.left_top() + vec2(0.0, 22.0), Align2::LEFT_TOP, about, body(13.5), MUTED);

    let track =
        Rect::from_center_size(pos2(inner.right() - 23.0, rect.center().y), vec2(46.0, 26.0));
    let t = ui.ctx().animate_bool_with_time(id, value, 0.12);
    if t > 0.0 {
        let a = |c: Color32| c.gamma_multiply(t);
        gradient(
            painter,
            track,
            13.0,
            a(Color32::from_rgb(47, 183, 201)),
            a(Color32::from_rgb(125, 107, 255)),
        );
    }
    if t < 1.0 {
        painter.rect(
            track,
            13.0,
            WELL.gamma_multiply(1.0 - t),
            Stroke::new(1.0, EDGE.gamma_multiply(1.0 - t)),
            StrokeKind::Inside,
        );
    }
    let x = egui::lerp(track.left() + 13.0..=track.right() - 13.0, t);
    let knob =
        egui::lerp(egui::Rgba::from(Color32::from_rgb(201, 212, 230))..=egui::Rgba::WHITE, t);
    painter.circle_filled(pos2(x, track.center().y), 9.0, Color32::from(knob));
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    focus_ring(ui, &response, track, 13.0);
    response
}

/// The bar that fills while setup works.
pub fn progress(painter: &Painter, rect: Rect, fraction: f32) {
    painter.rect(rect, 4.0, WELL, Stroke::new(1.0, PANEL_EDGE), StrokeKind::Inside);
    if fraction > 0.0 {
        let mut fill = rect;
        fill.set_width((rect.width() * fraction.clamp(0.0, 1.0)).max(8.0));
        glow(painter, fill, 4.0, 14.0, Color32::from_rgba_unmultiplied(79, 216, 255, 150));
        gradient(painter, fill, 4.0, CYAN, Color32::from_rgb(154, 128, 255));
    }
}

/// The well that the install folder is shown in.
pub fn well(painter: &Painter, rect: Rect) {
    painter.rect(
        rect,
        12.0,
        WELL,
        Stroke::new(1.0, Color32::from_rgb(48, 64, 94)),
        StrokeKind::Inside,
    );
}

/// The minimise and close buttons at the top right.
pub fn bar_button(ui: &mut Ui, rect: Rect, label: &str, close: bool, enabled: bool) -> Response {
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let response = ui.interact(rect, ui.scope_id().with(("bar", label)), sense);
    response.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, label));
    let painter = ui.painter();
    if enabled && response.hovered() {
        let fill = if close {
            Color32::from_rgba_unmultiplied(255, 154, 168, 46)
        } else {
            Color32::from_rgba_unmultiplied(185, 199, 221, 30)
        };
        painter.rect_filled(rect, 8.0, fill);
    }
    let ink = if enabled { SOFT } else { SOFT.gamma_multiply(0.35) };
    let c = rect.center();
    let stroke = Stroke::new(1.4, ink);
    if close {
        let d = 5.0;
        painter.line_segment([c - vec2(d, d), c + vec2(d, d)], stroke);
        painter.line_segment([c + vec2(-d, d), c + vec2(d, -d)], stroke);
    } else {
        painter.line_segment([c - vec2(5.5, 0.0), c + vec2(5.5, 0.0)], stroke);
    }
    focus_ring(ui, &response, rect, 8.0);
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rim_runs_from_teal_to_violet() {
        let f = glow_gradient(CARD, &RIM_STOPS);
        let start = f(CARD.min).0;
        let end = f(CARD.max).0;
        assert!(start[1] > start[0], "teal at the top left");
        assert!(end[0] > end[1], "violet at the bottom right");
    }

    #[test]
    fn shadows_fade_out() {
        assert!(blurred(-40.0, 20.0) > 0.99);
        assert!((blurred(0.0, 20.0) - 0.5).abs() < 0.01);
        assert!(blurred(40.0, 20.0) < 0.01);
    }

    #[test]
    fn the_backdrop_is_clear_outside_the_glow() {
        let image = backdrop(1.0, tile_rect(CARD.shrink(40.0)));
        assert_eq!(image.resolution(), [880, 720]);
        assert_eq!(image.pixels()[0].a(), 0, "a corner of the window");
        let middle = image.pixels()[360 * 880 + 440];
        assert_eq!(middle.a(), 255, "the card");
    }
}
