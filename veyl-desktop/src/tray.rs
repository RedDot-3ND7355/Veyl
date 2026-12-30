//! The icon by the clock: what it shows, and what its menu does.

use std::{
    sync::mpsc::{self, Receiver},
    time::{Duration, Instant},
};

use eframe::egui::{Context, ViewportCommand};
use veyl_guard::tray::{self, Look, Pick, Picture, Tray};

use crate::{
    app::{Screen, Veyl},
    settings::Group,
    startup,
    vault_view::View,
};

const ICON: &[u8] = include_bytes!("../assets/icon-128.rgba");

/// The menu's toggles, in order.
const BROWSER: usize = 0;
const BREACHES: usize = 1;
const PRIVATE: usize = 2;
const STARTUP: usize = 3;

pub struct Link {
    tray: Tray,
    picks: Receiver<Pick>,
}

impl Link {
    pub fn new(ctx: &Context, look: Look) -> Option<Self> {
        let size = tray::icon_size();
        let locked = shrink(ICON, 128, size);
        let open = with_dot(&locked, size);
        let (tx, picks) = mpsc::channel();
        let wake = ctx.clone();
        let tray = Tray::new(
            Picture { size, rgba: locked },
            Picture { size, rgba: open },
            look,
            move |pick| {
                let _ = tx.send(pick);
                wake.request_repaint();
            },
        )?;
        Some(Self { tray, picks })
    }

    pub fn tell(&self, title: &str, text: &str) {
        self.tray.tell(title, text);
    }
}

impl Veyl {
    /// Keeps the icon up to date and does what was picked from it. Runs
    /// while the window is hidden too.
    pub fn tend_tray(&mut self) {
        let Some(link) = &self.tray else { return };
        let picks: Vec<Pick> = link.picks.try_iter().collect();
        for pick in picks {
            self.picked(pick);
        }
        let look = self.tray_look();
        if let Some(link) = &self.tray {
            link.tray.show(&look);
        }
        if matches!(self.screen, Screen::Open(_)) {
            // So that "locks in 4 min" counts down while hidden.
            self.ctx.request_repaint_after(Duration::from_secs(20));
        }
    }

    pub(crate) fn picked(&mut self, pick: Pick) {
        match pick {
            Pick::Open => self.come_forward(),
            Pick::Lock => {
                if matches!(self.screen, Screen::Open(_)) {
                    self.lock(None);
                }
            }
            Pick::Quit => {
                self.quitting = true;
                if matches!(self.screen, Screen::Open(_)) {
                    self.lock(None);
                }
                self.ctx.send_viewport_cmd(ViewportCommand::Close);
            }
            Pick::Toggle(BROWSER) => self.set_browser(self.bridge.is_none()),
            Pick::Toggle(BREACHES) => {
                let on = !self.settings.breach_check;
                let mut screen = std::mem::replace(&mut self.screen, Screen::Blank);
                if let Screen::Open(open) = &mut screen {
                    if on {
                        // It asks first, so that has to be seen.
                        self.settings.settings_group = Group::Online;
                        open.go(View::Settings);
                    }
                    self.set_breach_check(open, on);
                } else if on {
                    self.say("Unlock first, then turn on the breach check in Settings");
                }
                if matches!(self.screen, Screen::Blank) {
                    self.screen = screen;
                }
                if on {
                    self.come_forward();
                }
            }
            Pick::Toggle(PRIVATE) => {
                self.settings.private_window = !self.settings.private_window;
                self.apply_settings();
                self.save_settings();
            }
            Pick::Toggle(STARTUP) => {
                let on = !self.starts_with_windows();
                self.set_starts_with_windows(on);
            }
            Pick::Toggle(_) => {}
        }
    }

    pub fn tray_look(&mut self) -> Look {
        let (tip, first, open) = match &self.screen {
            Screen::Open(_) => {
                let limit = Duration::from_secs(u64::from(self.settings.lock_minutes) * 60);
                let idle = self.last_active.elapsed().unwrap_or(limit);
                let left = limit.saturating_sub(idle).as_secs();
                let when = match left.div_ceil(60) {
                    0 | 1 => "in under a minute".to_owned(),
                    n => format!("in {n} min"),
                };
                (format!("Veyl \u{b7} open, locks {when}"), "Open Veyl", true)
            }
            Screen::Lock(_) => ("Veyl \u{b7} locked".to_owned(), "Unlock Veyl\u{2026}", false),
            _ => ("Veyl".to_owned(), "Open Veyl", false),
        };
        let mut toggles = vec![
            ("Browser extension".to_owned(), self.bridge.is_some()),
            ("Check for breached passwords".to_owned(), self.settings.breach_check),
            ("Hide from screen capture".to_owned(), self.settings.private_window),
        ];
        if cfg!(windows) {
            toggles.push(("Start with Windows".to_owned(), self.starts_with_windows()));
        }
        Look { tip, open, first: first.into(), can_lock: open, toggles }
    }

    /// The window's X: into the tray, if that is wanted and there is one.
    /// True if it was hidden instead of closing.
    pub fn close_to_tray(&mut self) -> bool {
        if self.quitting || !self.settings.close_to_tray {
            return false;
        }
        let Some(link) = &self.tray else { return false };
        self.ctx.send_viewport_cmd(ViewportCommand::CancelClose);
        self.ctx.send_viewport_cmd(ViewportCommand::Visible(false));
        if !self.settings.told_tray {
            link.tell(
                "Veyl is still running",
                "It's in the tray by the clock. Right-click its icon to lock or quit.",
            );
            self.settings.told_tray = true;
            self.save_settings();
        }
        true
    }

    /// Asked of Windows at most every few seconds, as Task Manager can
    /// change it too.
    pub fn starts_with_windows(&mut self) -> bool {
        match self.starts_up {
            Some((on, at)) if at.elapsed() < Duration::from_secs(5) => on,
            _ => {
                let on = startup::is_on();
                self.starts_up = Some((on, Instant::now()));
                on
            }
        }
    }

    pub fn set_starts_with_windows(&mut self, on: bool) {
        self.starts_up = None;
        if let Err(e) = startup::set(on) {
            self.say(format!("Windows did not allow that: {e}"));
            self.come_forward();
        }
    }
}

/// Smaller, by averaging each block of pixels, weighted by how opaque they are.
fn shrink(rgba: &[u8], from: u32, to: u32) -> Vec<u8> {
    let mut out = Vec::with_capacity((to * to * 4) as usize);
    let span = |i: u32| (i * from / to, ((i + 1) * from).div_ceil(to).min(from));
    for y in 0..to {
        let (y0, y1) = span(y);
        for x in 0..to {
            let (x0, x1) = span(x);
            let mut sum = [0f32; 4];
            for sy in y0..y1 {
                for sx in x0..x1 {
                    let i = ((sy * from + sx) * 4) as usize;
                    let a = f32::from(rgba[i + 3]);
                    for c in 0..3 {
                        sum[c] += f32::from(rgba[i + c]) * a;
                    }
                    sum[3] += a;
                }
            }
            let n = ((y1 - y0) * (x1 - x0)) as f32;
            let a = sum[3];
            for c in sum.iter().take(3) {
                out.push(if a > 0.0 { (c / a).round() as u8 } else { 0 });
            }
            out.push((a / n).round() as u8);
        }
    }
    out
}

/// The icon with a green dot in its corner, for an open vault.
fn with_dot(rgba: &[u8], size: u32) -> Vec<u8> {
    let mut out = rgba.to_vec();
    let s = size as f32;
    let (cx, cy, r) = (s * 0.76, s * 0.76, s * 0.22);
    let ring = (s / 16.0).max(1.0);
    for y in 0..size {
        for x in 0..size {
            let d = ((x as f32 + 0.5 - cx).powi(2) + (y as f32 + 0.5 - cy).powi(2)).sqrt();
            let dot = (r - ring - d + 0.5).clamp(0.0, 1.0);
            // A dark ring keeps the dot apart from the mark under it.
            let edge = (r - d + 0.5).clamp(0.0, 1.0);
            if edge == 0.0 {
                continue;
            }
            let i = ((y * size + x) * 4) as usize;
            let paint = |base: u8, ring: u8, dot_c: u8| {
                let under = f32::from(base) * (1.0 - edge) + f32::from(ring) * edge;
                (under * (1.0 - dot) + f32::from(dot_c) * dot).round() as u8
            };
            let a = f32::from(out[i + 3]);
            out[i] = paint(out[i], 11, 63);
            out[i + 1] = paint(out[i + 1], 18, 214);
            out[i + 2] = paint(out[i + 2], 32, 143);
            out[i + 3] = (a * (1.0 - edge) + 255.0 * edge).round() as u8;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icons_come_in_any_size() {
        for size in [16, 20, 24, 32, 40] {
            let small = shrink(ICON, 128, size);
            assert_eq!(small.len(), (size * size * 4) as usize);
            let dotted = with_dot(&small, size);
            assert_eq!(dotted.len(), small.len());
            // The corner turns green; the middle keeps the mark.
            let at = |x: u32, y: u32| ((y * size + x) * 4) as usize;
            let c = at(size * 3 / 4, size * 3 / 4);
            assert!(dotted[c + 1] > 150 && dotted[c + 3] == 255, "size {size}");
            let m = at(size / 3, size / 3);
            assert_eq!(dotted[m..m + 4], small[m..m + 4]);
        }
    }

    #[test]
    fn clear_pixels_stay_clear() {
        let clear = vec![0u8; 8 * 8 * 4];
        assert!(shrink(&clear, 8, 4).iter().all(|&b| b == 0));
    }
}
