//! Line icons on a 24 by 24 grid, drawn as strokes so they stay sharp.

use std::f32::consts::{PI, TAU};

use eframe::egui::{epaint::Mesh, pos2, Color32, Painter, Pos2, Rect, Shape, Stroke};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Grid,
    Star,
    StarFilled,
    Alert,
    Wand,
    Sliders,
    Lock,
    Copy,
    Eye,
    EyeOff,
    Close,
    Plus,
    Rows,
    Trash,
}

enum Part {
    Line(&'static [(f32, f32)]),
    /// Centre, radius, start and end angle.
    Arc(f32, f32, f32, f32, f32),
}
use Part::{Arc, Line};

fn parts(icon: Icon) -> &'static [Part] {
    match icon {
        Icon::Grid => &[
            Line(&[(4.0, 4.0), (10.0, 4.0), (10.0, 10.0), (4.0, 10.0), (4.0, 4.0)]),
            Line(&[(14.0, 4.0), (20.0, 4.0), (20.0, 10.0), (14.0, 10.0), (14.0, 4.0)]),
            Line(&[(4.0, 14.0), (10.0, 14.0), (10.0, 20.0), (4.0, 20.0), (4.0, 14.0)]),
            Line(&[(14.0, 14.0), (20.0, 14.0), (20.0, 20.0), (14.0, 20.0), (14.0, 14.0)]),
        ],
        Icon::Rows => &[
            Line(&[(4.0, 6.0), (20.0, 6.0)]),
            Line(&[(4.0, 12.0), (20.0, 12.0)]),
            Line(&[(4.0, 18.0), (20.0, 18.0)]),
        ],
        Icon::Trash => &[
            Line(&[(4.0, 7.0), (20.0, 7.0)]),
            Line(&[(9.0, 7.0), (9.0, 4.0), (15.0, 4.0), (15.0, 7.0)]),
            Line(&[(6.0, 7.0), (7.0, 20.0), (17.0, 20.0), (18.0, 7.0)]),
            Line(&[(10.0, 11.0), (10.0, 16.0)]),
            Line(&[(14.0, 11.0), (14.0, 16.0)]),
        ],
        Icon::Star | Icon::StarFilled => &[],
        Icon::Alert => &[
            Line(&[
                (12.0, 3.0),
                (20.0, 6.0),
                (20.0, 12.0),
                (18.6, 16.4),
                (15.8, 19.4),
                (12.0, 21.0),
                (8.2, 19.4),
                (5.4, 16.4),
                (4.0, 12.0),
                (4.0, 6.0),
                (12.0, 3.0),
            ]),
            Line(&[(12.0, 8.0), (12.0, 13.0)]),
            Line(&[(12.0, 16.0), (12.0, 16.4)]),
        ],
        Icon::Wand => &[
            Line(&[(4.5, 19.5), (14.5, 9.5)]),
            Line(&[(17.0, 3.5), (17.0, 8.5)]),
            Line(&[(14.5, 6.0), (19.5, 6.0)]),
            Line(&[(19.5, 12.0), (19.5, 15.0)]),
            Line(&[(18.0, 13.5), (21.0, 13.5)]),
            Line(&[(8.5, 4.5), (8.5, 7.5)]),
            Line(&[(7.0, 6.0), (10.0, 6.0)]),
        ],
        Icon::Sliders => &[
            Line(&[(4.0, 8.0), (12.5, 8.0)]),
            Arc(15.0, 8.0, 2.5, 0.0, TAU),
            Line(&[(17.5, 8.0), (20.0, 8.0)]),
            Line(&[(4.0, 16.0), (6.5, 16.0)]),
            Arc(9.0, 16.0, 2.5, 0.0, TAU),
            Line(&[(11.5, 16.0), (20.0, 16.0)]),
        ],
        Icon::Lock => &[
            Line(&[(6.0, 11.0), (18.0, 11.0), (18.0, 20.0), (6.0, 20.0), (6.0, 11.0)]),
            Line(&[(8.5, 11.0), (8.5, 7.5)]),
            Arc(12.0, 7.5, 3.5, PI, TAU),
            Line(&[(15.5, 7.5), (15.5, 11.0)]),
        ],
        Icon::Copy => &[
            Line(&[(9.0, 9.0), (20.0, 9.0), (20.0, 20.0), (9.0, 20.0), (9.0, 9.0)]),
            Line(&[(15.0, 6.5), (15.0, 4.0), (4.0, 4.0), (4.0, 15.0), (6.5, 15.0)]),
        ],
        Icon::Eye | Icon::EyeOff => &[
            Line(&[
                (2.5, 12.0),
                (5.2, 8.4),
                (8.4, 6.2),
                (12.0, 5.5),
                (15.6, 6.2),
                (18.8, 8.4),
                (21.5, 12.0),
                (18.8, 15.6),
                (15.6, 17.8),
                (12.0, 18.5),
                (8.4, 17.8),
                (5.2, 15.6),
                (2.5, 12.0),
            ]),
            Arc(12.0, 12.0, 3.0, 0.0, TAU),
        ],
        Icon::Close => &[Line(&[(6.0, 6.0), (18.0, 18.0)]), Line(&[(18.0, 6.0), (6.0, 18.0)])],
        Icon::Plus => &[Line(&[(12.0, 5.0), (12.0, 19.0)]), Line(&[(5.0, 12.0), (19.0, 12.0)])],
    }
}

/// Paints `icon` centred in `rect`, `size` points across.
pub fn paint(p: &Painter, icon: Icon, rect: Rect, size: f32, color: Color32) {
    let k = size / 24.0;
    let origin = rect.center() - eframe::egui::Vec2::splat(size / 2.0);
    let at = |(x, y): (f32, f32)| -> Pos2 { origin + eframe::egui::vec2(x * k, y * k) };
    let stroke = Stroke::new((1.7 * k).max(1.2), color);
    for part in parts(icon) {
        let points: Vec<Pos2> = match part {
            Line(points) => points.iter().copied().map(at).collect(),
            Arc(cx, cy, r, from, to) => (0..=24)
                .map(|i| {
                    let a = from + (to - from) * i as f32 / 24.0;
                    at((cx + r * a.cos(), cy + r * a.sin()))
                })
                .collect(),
        };
        p.add(Shape::line(points, stroke));
    }
    match icon {
        Icon::EyeOff => {
            p.line_segment([at((4.5, 19.5)), at((19.5, 4.5))], stroke);
        }
        Icon::Star | Icon::StarFilled => {
            let mut points: Vec<Pos2> = (0..10)
                .map(|i| {
                    let a = PI * i as f32 / 5.0 - PI / 2.0;
                    let r = if i % 2 == 0 { 9.0 } else { 4.1 };
                    at((12.0 + r * a.cos(), 12.6 + r * a.sin()))
                })
                .collect();
            if icon == Icon::StarFilled {
                let mut mesh = Mesh::default();
                mesh.colored_vertex(at((12.0, 12.6)), color);
                points.iter().for_each(|q| mesh.colored_vertex(pos2(q.x, q.y), color));
                (0..10).for_each(|i| mesh.add_triangle(0, 1 + i, 1 + (i + 1) % 10));
                p.add(mesh);
            }
            points.push(points[0]);
            p.add(Shape::line(points, stroke));
        }
        _ => {}
    }
}
