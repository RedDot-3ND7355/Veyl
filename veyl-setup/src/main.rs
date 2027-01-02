//! Veyl Setup: installs Veyl for the current Windows account, updates it, or
//! with `--uninstall` removes it. `--quiet` does either without a window.
//!
//! VEYL_SETUP_SANDBOX=FOLDER puts everything in that folder and under a test
//! registry key instead, for trying setup without installing anything.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![forbid(unsafe_code)]

mod install;
mod look;
mod pack;

use std::{path::PathBuf, sync::Arc};

use eframe::egui::{
    self, pos2, vec2, Align2, Color32, FontId, Label, Pos2, Rect, RichText, Sense, Shape,
    TextureHandle, Ui, ViewportCommand,
};
use install::{Existing, Helper, Options, Places, Problem, Progress, Shared};
use look::{Kind, MUTED, SOFT, TEXT};

fn main() {
    let uninstall = std::env::args().any(|a| a == "--uninstall")
        || std::env::current_exe()
            .ok()
            .and_then(|e| e.file_stem().map(|n| n.to_string_lossy().to_lowercase()))
            .is_some_and(|n| n.starts_with("uninstall"));
    let quiet = std::env::args().any(|a| a == "--quiet");
    let sandbox = std::env::var_os("VEYL_SETUP_SANDBOX").map(PathBuf::from);
    let places = |dir: PathBuf| match &sandbox {
        Some(root) => Places { dir, ..Places::sandbox(root) },
        None => Places::real(dir),
    };
    let base = match &sandbox {
        Some(root) => Places::sandbox(root),
        None => Places::real(install::default_dir()),
    };
    let existing = install::existing(&base);
    let places = if uninstall {
        // The folder the uninstaller is in, else where Installed apps says.
        let here = std::env::current_exe().ok().and_then(|e| e.parent().map(PathBuf::from));
        let dir = here
            .filter(|d| d.join("veyl.exe").is_file() || d.join("files.txt").is_file())
            .or(existing.as_ref().map(|e| e.dir.clone()))
            .unwrap_or_else(|| base.dir.clone());
        places(dir)
    } else {
        places(existing.as_ref().map_or_else(|| base.dir.clone(), |e| e.dir.clone()))
    };

    if quiet {
        let progress = Shared::default();
        if uninstall {
            install::uninstall(&places, &progress);
        } else {
            let opts = Options {
                desktop: existing.is_none() || install::has_desktop_link(&places),
                start_with_windows: install::starts_with_windows(&places),
                launch: false,
            };
            install::install(&places, &opts, &progress);
        }
        let ok = progress.lock().map(|p| p.done).unwrap_or(false);
        if ok && uninstall {
            install::remove_self_later(&places);
        }
        std::process::exit(if ok { 0 } else { 1 });
    }

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(if uninstall { "Uninstall Veyl" } else { "Veyl Setup" })
            .with_app_id("veyl-setup")
            .with_icon(Arc::new(egui::IconData {
                rgba: include_bytes!("../../veyl-desktop/assets/icon-128.rgba").to_vec(),
                width: 128,
                height: 128,
            }))
            .with_inner_size(look::WINDOW)
            .with_resizable(false)
            .with_decorations(false)
            .with_transparent(true),
        centered: true,
        ..Default::default()
    };
    let result = eframe::run_native(
        "Veyl Setup",
        options,
        Box::new(move |cc| Ok(Box::new(Setup::new(&cc.egui_ctx, places, existing, uninstall)))),
    );
    if let Err(e) = result {
        eprintln!("Veyl Setup could not start: {e}");
        std::process::exit(1);
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Screen {
    /// Choices, before anything happens.
    Start,
    Working,
    Done,
    Uninstall,
    Removing,
    Removed,
}

struct Setup {
    places: Places,
    existing: Option<Existing>,
    screen: Screen,
    opts: Options,
    progress: Shared,
    /// What the bar shows: it moves towards the real figure at a steady pace.
    shown: f32,
    full_at: Option<f64>,
    logo: TextureHandle,
    /// The backdrop and the scale it was drawn at.
    backdrop: Option<(f32, TextureHandle)>,
    launched: bool,
}

/// Where the content of the card goes.
fn content() -> Rect {
    let inner = look::CARD.shrink(1.5);
    Rect::from_min_max(
        pos2(inner.left() + 40.0, inner.top() + look::BAR + 34.0),
        pos2(inner.right() - 40.0, inner.bottom() - 32.0),
    )
}

fn step_names(updating: bool) -> [&'static str; 4] {
    [
        "Closing Veyl",
        "Copying Veyl",
        if updating { "Updating the browser helper" } else { "Setting up the browser helper" },
        "Registering with Windows",
    ]
}

impl Setup {
    fn new(
        ctx: &egui::Context,
        places: Places,
        existing: Option<Existing>,
        uninstall: bool,
    ) -> Self {
        look::fonts(ctx);
        let updating = existing.is_some();
        let opts = Options {
            desktop: !updating || install::has_desktop_link(&places),
            start_with_windows: install::starts_with_windows(&places),
            launch: true,
        };
        Self {
            logo: look::logo(ctx),
            places,
            existing,
            screen: if uninstall { Screen::Uninstall } else { Screen::Start },
            opts,
            progress: Shared::default(),
            shown: 0.0,
            full_at: None,
            backdrop: None,
            launched: false,
        }
    }

    fn updating(&self) -> bool {
        self.existing.is_some()
    }

    fn busy(&self) -> bool {
        matches!(self.screen, Screen::Working | Screen::Removing) && self.state().problem.is_none()
    }

    fn state(&self) -> Progress {
        self.progress.lock().map(|p| p.clone()).unwrap_or_default()
    }

    fn start(&mut self, ctx: &egui::Context) {
        let uninstall = matches!(self.screen, Screen::Uninstall | Screen::Removing);
        self.screen = if uninstall { Screen::Removing } else { Screen::Working };
        self.progress = Shared::default();
        self.shown = 0.0;
        self.full_at = None;
        let (places, opts, progress, ctx) =
            (self.places.clone(), self.opts.clone(), self.progress.clone(), ctx.clone());
        std::thread::spawn(move || {
            // Repaints as it goes, so the bar moves.
            let watch = {
                let (progress, ctx) = (progress.clone(), ctx.clone());
                std::thread::spawn(move || loop {
                    ctx.request_repaint();
                    std::thread::sleep(std::time::Duration::from_millis(50));
                    let p = progress.lock().map(|p| p.clone()).unwrap_or_default();
                    if p.done || p.problem.is_some() {
                        break;
                    }
                })
            };
            if uninstall {
                install::uninstall(&places, &progress);
            } else {
                install::install(&places, &opts, &progress);
            }
            let _ = watch.join();
            ctx.request_repaint();
        });
    }

    fn close(&self, ctx: &egui::Context) {
        if self.screen == Screen::Removed {
            install::remove_self_later(&self.places);
        }
        ctx.send_viewport_cmd(ViewportCommand::Close);
    }

    fn version_label(&self) -> String {
        format!("v{}", install::VERSION)
    }
}

/// Text that screen readers can read, placed at `at` and wrapped to `width`.
/// Says how tall it turned out.
fn text(ui: &mut Ui, at: Pos2, width: f32, words: &str, font: FontId, colour: Color32) -> f32 {
    let galley = ui.painter().layout(words.to_string(), font.clone(), colour, width);
    let rect = Rect::from_min_size(at, vec2(width, galley.size().y));
    let left =
        egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min));
    ui.scope_builder(left, |ui| {
        ui.add(Label::new(RichText::new(words).font(font).color(colour)).wrap())
    });
    galley.size().y
}

/// Lines of small print, the last one ending at `bottom`.
fn small_print(ui: &mut Ui, left: f32, bottom: f32, width: f32, lines: &[(String, Color32)]) {
    let line = 21.0;
    let mut y = bottom - line * lines.len() as f32;
    for (words, colour) in lines {
        let rect = Rect::from_min_size(pos2(left, y + 2.0), vec2(width, line));
        let label =
            Label::new(RichText::new(words).font(look::body(13.0)).color(*colour)).truncate();
        let layout =
            egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min));
        ui.scope_builder(layout, |ui| ui.add(label));
        y += line;
    }
}

impl eframe::App for Setup {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0; 4]
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let area = content();

        // The window's own close (Alt+F4) waits while setup works.
        if ctx.input(|i| i.viewport().close_requested()) {
            if self.busy() {
                ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            } else if self.screen == Screen::Removed {
                install::remove_self_later(&self.places);
            }
        }

        let scale = ctx.pixels_per_point();
        if self.backdrop.as_ref().is_none_or(|(s, _)| *s != scale) {
            let image = look::backdrop(scale, look::tile_rect(area));
            let texture = ctx.load_texture("backdrop", image, egui::TextureOptions::LINEAR);
            self.backdrop = Some((scale, texture));
        }
        if let Some((_, texture)) = &self.backdrop {
            ui.painter().image(
                texture.id(),
                Rect::from_min_size(Pos2::ZERO, look::WINDOW),
                Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                Color32::WHITE,
            );
        }
        self.title_bar(ui);
        // The logo in its tile.
        let tile = look::tile_rect(area);
        ui.painter().image(
            self.logo.id(),
            Rect::from_center_size(tile.center(), vec2(56.0, 56.0)),
            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
            Color32::WHITE,
        );

        match self.screen {
            Screen::Start => self.start_screen(ui, area),
            Screen::Working => self.working_screen(ui, area),
            Screen::Done => self.done_screen(ui, area),
            Screen::Uninstall | Screen::Removing | Screen::Removed => {
                self.uninstall_screen(ui, area)
            }
        }

        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) && !self.busy() {
            self.close(&ctx);
        }
        // Focus moves a frame after a key: show where it went.
        if ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Key { .. }))) {
            ctx.request_repaint();
        }
    }
}

impl Setup {
    fn title_bar(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let inner = look::CARD.shrink(1.5);
        let bar = Rect::from_min_size(inner.min, vec2(inner.width(), look::BAR));
        // Dragging the bar moves the window. Read from the pointer, so the bar
        // is not a stop for Tab.
        let buttons = Rect::from_min_max(pos2(bar.right() - 100.0, bar.top()), bar.max);
        let pressed =
            ctx.input(|i| i.pointer.primary_pressed().then(|| i.pointer.interact_pos()).flatten());
        if pressed.is_some_and(|p| bar.contains(p) && !buttons.contains(p)) {
            ctx.send_viewport_cmd(ViewportCommand::StartDrag);
        }
        let painter = ui.painter().clone();
        look::divider(&painter, bar.left()..=bar.right(), bar.bottom() + 0.5);
        let y = bar.center().y;
        painter.image(
            self.logo.id(),
            Rect::from_center_size(pos2(bar.left() + 27.0, y), vec2(18.0, 18.0)),
            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
            Color32::WHITE,
        );
        let uninstalling =
            matches!(self.screen, Screen::Uninstall | Screen::Removing | Screen::Removed);
        let name = if uninstalling { "Uninstall Veyl" } else { "Veyl Setup" };
        let title = painter.text(
            pos2(bar.left() + 46.0, y),
            Align2::LEFT_CENTER,
            name,
            look::title(14.0),
            TEXT,
        );
        let mut version = self.version_label();
        if self.places.sandbox {
            version.push_str("  ·  sandbox");
        }
        painter.text(
            pos2(title.right() + 8.0, y + 0.5),
            Align2::LEFT_CENTER,
            version,
            look::mono(11.5),
            MUTED,
        );

        let busy = self.busy();
        let close = Rect::from_center_size(pos2(bar.right() - 14.0 - 18.0, y), vec2(36.0, 32.0));
        let minimise = close.translate(vec2(-36.0, 0.0));
        if look::bar_button(ui, minimise, "Minimize", false, true).clicked() {
            ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
        }
        if look::bar_button(ui, close, "Close", true, !busy).clicked() {
            self.close(&ctx);
        }
    }

    /// The logo tile's neighbour: a big title and a line under it.
    fn hero(&self, ui: &mut Ui, area: Rect, heading: &str, sub: &str) {
        let tile = look::tile_rect(area);
        let left = tile.right() + 22.0;
        let width = area.right() - left;
        let sub_height = ui.painter().layout(sub.into(), look::body(15.0), SOFT, width).size().y;
        let heading_height = 38.0;
        let top = tile.center().y - (heading_height + 6.0 + sub_height) / 2.0;
        text(ui, pos2(left, top), width, heading, look::title(30.0), TEXT);
        text(ui, pos2(left, top + heading_height + 6.0), width, sub, look::body(15.0), SOFT);
    }

    /// The buttons at the bottom right, last one first in line. Says which
    /// one was pressed.
    fn buttons(&self, ui: &mut Ui, area: Rect, list: &[(&str, Kind, bool)]) -> Option<usize> {
        let mut right = area.right();
        let mut pressed = None;
        let mut rects = Vec::new();
        for (text, kind, _) in list.iter().rev() {
            let w = look::button_width(ui, text, *kind);
            rects.push(Rect::from_min_max(
                pos2(right - w, area.bottom() - 46.0),
                pos2(right, area.bottom()),
            ));
            right -= w + 12.0;
        }
        rects.reverse();
        // In reading order, so Tab goes left to right.
        let nothing_focused = ui.ctx().memory(|m| m.focused().is_none());
        let enter = nothing_focused && ui.ctx().input(|i| i.key_pressed(egui::Key::Enter));
        let last = list.len() - 1;
        for (i, ((text, kind, enabled), rect)) in list.iter().zip(rects).enumerate() {
            let main = i == last && *enabled;
            if look::button(ui, rect, text, *kind, *enabled).clicked() || (main && enter) {
                pressed = Some(i);
            }
        }
        pressed
    }

    fn footer_width(&self, ui: &Ui, area: Rect, list: &[(&str, Kind)]) -> f32 {
        let buttons: f32 = list.iter().map(|(t, k)| look::button_width(ui, t, *k) + 12.0).sum();
        area.width() - buttons - 16.0
    }

    fn start_screen(&mut self, ui: &mut Ui, area: Rect) {
        let ctx = ui.ctx().clone();
        let same = self.existing.as_ref().is_some_and(|e| e.version == install::VERSION);
        let (heading, sub, go) = match &self.existing {
            None => (
                "Install Veyl".to_string(),
                "A password manager that keeps your vaults on this PC.".to_string(),
                "Install",
            ),
            Some(_) if same => (
                "Reinstall Veyl".to_string(),
                format!(
                    "Puts Veyl {} back as it was. Your vaults and settings stay as they are.",
                    install::VERSION
                ),
                "Reinstall",
            ),
            Some(e) => (
                "Update Veyl".to_string(),
                format!(
                    "{} to {}. Your vaults and settings stay as they are.",
                    e.version,
                    install::VERSION
                ),
                "Update",
            ),
        };
        self.hero(ui, area, &heading, &sub);

        // Where it goes.
        let mut y = area.top() + 76.0 + 22.0;
        let painter = ui.painter().clone();
        painter.text(pos2(area.left(), y), Align2::LEFT_TOP, "INSTALL TO", look::mono(11.5), MUTED);
        y += 23.0;
        let can_change = cfg!(windows) && !self.updating();
        let change_w =
            if can_change { look::button_width(ui, "Change…", Kind::Small) + 2.0 } else { 0.0 };
        let well = Rect::from_min_size(
            pos2(area.left(), y),
            vec2(area.width() - if can_change { change_w + 12.0 } else { 0.0 }, 44.0),
        );
        look::well(&painter, well);
        let path = self.places.dir.display().to_string();
        let galley = look::one_line(&painter, &path, look::mono(13.5), TEXT, well.width() - 28.0);
        painter.galley(
            pos2(well.left() + 14.0, well.center().y - galley.size().y / 2.0),
            galley,
            TEXT,
        );
        let shown = ui.interact(well, ui.scope_id().with("path"), Sense::hover());
        shown.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Label, true, format!("Install to {path}"))
        });
        if can_change {
            let rect = Rect::from_min_size(pos2(well.right() + 12.0, y), vec2(change_w, 44.0));
            let change = look::button(ui, rect, "Change…", Kind::Small, true);
            if change.clicked() {
                self.pick_folder();
            }
        }
        y += 44.0 + 22.0;

        // Choices.
        let rows = [
            ("Desktop shortcut", "Put Veyl on your desktop"),
            ("Start with Windows", "Waits in the tray, locked, when you sign in"),
            (
                "Open Veyl when setup finishes",
                if self.updating() { "Where you left off" } else { "To make your first vault" },
            ),
        ];
        let row_h = 68.0;
        let card = Rect::from_min_size(
            pos2(area.left(), y),
            vec2(area.width(), row_h * rows.len() as f32),
        );
        look::panel(&painter, card, None);
        for (i, (name, about)) in rows.iter().enumerate() {
            let row = Rect::from_min_size(
                pos2(card.left(), card.top() + row_h * i as f32),
                vec2(card.width(), row_h),
            );
            if i > 0 {
                look::divider(&painter, row.left()..=row.right(), row.top());
            }
            let value = match i {
                0 => &mut self.opts.desktop,
                1 => &mut self.opts.start_with_windows,
                _ => &mut self.opts.launch,
            };
            look::switch_row(ui, row, name, about, value);
        }

        // Small print and buttons.
        let list = [("Cancel", Kind::Plain), (go, Kind::Main)];
        let width = self.footer_width(ui, area, &list);
        small_print(
            ui,
            area.left(),
            area.bottom(),
            width,
            &[
                ("Veyl has not had an independent security review yet.".into(), look::AMBER),
                ("For your Windows account only, no administrator rights needed".into(), MUTED),
                (format!("Windows 10 or 11 (64-bit) · about {}", size_text()), MUTED),
            ],
        );
        match self.buttons(ui, area, &[("Cancel", Kind::Plain, true), (go, Kind::Main, true)]) {
            Some(0) => self.close(&ctx),
            Some(_) => self.start(&ctx),
            None => {}
        }
    }

    fn pick_folder(&mut self) {
        #[cfg(windows)]
        {
            let start = self.places.dir.parent().map(PathBuf::from).unwrap_or_default();
            if let Some(mut chosen) = rfd::FileDialog::new().set_directory(start).pick_folder() {
                // Picking "Programs" means a Veyl folder inside it.
                if !chosen.file_name().is_some_and(|n| n.eq_ignore_ascii_case("Veyl")) {
                    chosen.push("Veyl");
                }
                self.places.dir = chosen;
                self.opts.start_with_windows = install::starts_with_windows(&self.places);
            }
        }
    }

    fn working_screen(&mut self, ui: &mut Ui, area: Rect) {
        let ctx = ui.ctx().clone();
        let state = self.state();
        let updating = self.updating();
        let (heading, sub) = match &self.existing {
            Some(e) if e.version == install::VERSION => (
                "Reinstalling Veyl",
                format!("Veyl {}. Your vaults and settings stay as they are.", install::VERSION),
            ),
            Some(e) => (
                "Updating Veyl",
                format!(
                    "{} to {}. Your vaults and settings stay as they are.",
                    e.version,
                    install::VERSION
                ),
            ),
            None => {
                ("Installing Veyl", format!("Veyl {}, for your Windows account.", install::VERSION))
            }
        };
        self.hero(ui, area, heading, &sub);

        // The bar flows towards the real figure, so it always visibly fills.
        let dt = ctx.input(|i| i.stable_dt).min(0.1);
        self.shown = (self.shown + dt * 90.0).min(state.pct.max(self.shown));
        let now = ctx.input(|i| i.time);
        if state.done && self.shown >= 99.9 {
            let at = *self.full_at.get_or_insert(now);
            if now - at > 0.5 {
                self.screen = Screen::Done;
                if self.opts.launch && !self.launched {
                    self.launched = true;
                    install::open_veyl(&self.places);
                }
            }
        }
        // Keeps the bar, the spinner and the move to the next screen going.
        ctx.request_repaint();

        let mut y = area.top() + 76.0 + 22.0;
        let painter = ui.painter().clone();
        let bar = Rect::from_min_size(pos2(area.left(), y), vec2(area.width(), 8.0));
        look::progress(&painter, bar, self.shown / 100.0);
        let pct = self.shown.round() as u32;
        ui.interact(bar, ui.scope_id().with("bar"), Sense::hover()).widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::Role::ProgressIndicator,
                true,
                format!("{heading}, {pct} percent"),
            )
        });
        y += 8.0 + 22.0;

        let names = step_names(updating);
        // Steps tick off as the bar passes them, not all at once.
        let passed = [10.0, 75.0, 85.0, 100.0].iter().filter(|t| self.shown >= **t - 0.1).count();
        let step = passed.min(if state.done { 4 } else { state.step });
        let abouts = [
            if step > 0 {
                if state.was_open {
                    "It was open, so it locked first"
                } else {
                    "It was not open"
                }
            } else {
                "If it is open, it locks first"
            },
            "veyl.exe, the browser helper and the extension",
            match state.helper {
                Some(Helper::Updated) | None => "So Chrome and Edge keep finding Veyl",
                Some(Helper::NotSetUp) => "Veyl sets it up when you turn on the extension",
                Some(Helper::Elsewhere) => "Another copy of Veyl has it, so it stays as it is",
            },
            "Start menu and Installed apps",
        ];
        let row_h = 66.0;
        let card = Rect::from_min_size(pos2(area.left(), y), vec2(area.width(), row_h * 4.0));
        look::panel(&painter, card, None);
        let time = ctx.input(|i| i.time);
        for i in 0..4 {
            let row = Rect::from_min_size(
                pos2(card.left(), card.top() + row_h * i as f32),
                vec2(card.width(), row_h),
            );
            if i > 0 {
                look::divider(&painter, row.left()..=row.right(), row.top());
            }
            let finished = i < step;
            let now = !finished && i == step;
            let mark = pos2(row.left() + 18.0 + 11.0, row.center().y);
            let failed = now && state.problem.is_some();
            if finished {
                look::check(&painter, mark, 20.0, look::GREEN);
            } else if failed {
                painter.circle_filled(mark, 5.0, look::PINK);
            } else if now {
                look::spinner(&painter, mark, time);
            } else {
                painter.circle_filled(mark, 5.0, Color32::from_rgb(58, 76, 108));
            }
            let colour = if finished || now { TEXT } else { MUTED };
            let left = row.left() + 18.0 + 22.0 + 16.0;
            let width = row.right() - 18.0 - left;
            text(ui, pos2(left, row.top() + 13.0), width, names[i], look::title(15.0), colour);
            text(ui, pos2(left, row.top() + 35.0), width, abouts[i], look::body(13.5), MUTED);
        }

        // What is happening, or what went wrong.
        let list_all = [("Close", Kind::Plain), ("Try again", Kind::Main)];
        match &state.problem {
            None => {
                let words = format!("{}…", names[step.min(3)]);
                small_print(ui, area.left(), area.bottom() - 12.0, area.width(), &[(words, MUTED)]);
            }
            Some(problem) => {
                let width = self.footer_width(ui, area, &list_all);
                let words = match problem {
                    Problem::StillOpen => "Veyl is still running. Right-click its icon by the clock, choose Quit Veyl, then Try again.".to_string(),
                    Problem::Empty => "This setup was built without Veyl inside. Download Veyl Setup again from the Releases page.".to_string(),
                    Problem::Failed(why) => why.clone(),
                };
                let h = ui
                    .painter()
                    .layout(words.clone(), look::body(13.5), look::PINK, width)
                    .size()
                    .y;
                text(
                    ui,
                    pos2(area.left(), area.bottom() - h - 12.0),
                    width,
                    &words,
                    look::body(13.5),
                    look::PINK,
                );
                let retry = *problem != Problem::Empty;
                match self.buttons(
                    ui,
                    area,
                    &[("Close", Kind::Plain, true), ("Try again", Kind::Main, retry)],
                ) {
                    Some(0) => self.close(&ctx),
                    Some(_) => self.start(&ctx),
                    None => {}
                }
            }
        }
    }

    fn done_screen(&mut self, ui: &mut Ui, area: Rect) {
        let ctx = ui.ctx().clone();
        let state = self.state();
        let sub = match &self.existing {
            Some(_) => format!(
                "Updated to {}. Your vaults are kept in {}.",
                install::VERSION,
                self.places.data.display()
            ),
            None => format!(
                "Installed for your account. Vaults are kept in {}.",
                self.places.data.display()
            ),
        };
        self.hero(ui, area, "Veyl is ready", &sub);
        let mut y = area.top() + 76.0 + 22.0 + 4.0;
        text(ui, pos2(area.left(), y), area.width(), "Next, if you like", look::title(16.0), TEXT);
        y += 22.0 + 14.0;

        let rows = [
            (
                "Add it to Chrome or Edge",
                "Fill and save logins in the browser. Seven short steps.",
                Some("Show how"),
            ),
            (
                "Bring your logins",
                "Import from your browser or another password manager, in Settings, Your data.",
                None,
            ),
            (
                "Keep a second backup",
                "Veyl copies your vault each day. Add a USB drive or OneDrive folder in Settings.",
                None,
            ),
        ];
        let row_h = 68.0;
        let painter = ui.painter().clone();
        let card = Rect::from_min_size(pos2(area.left(), y), vec2(area.width(), row_h * 3.0));
        look::panel(&painter, card, None);
        for (i, (name, about, action)) in rows.iter().enumerate() {
            let row = Rect::from_min_size(
                pos2(card.left(), card.top() + row_h * i as f32),
                vec2(card.width(), row_h),
            );
            if i > 0 {
                look::divider(&painter, row.left()..=row.right(), row.top());
            }
            let mut right = row.right() - 18.0;
            if let Some(action) = action {
                let w = look::button_width(ui, action, Kind::Small);
                let rect =
                    Rect::from_min_size(pos2(right - w, row.center().y - 19.0), vec2(w, 38.0));
                if look::button(ui, rect, action, Kind::Small, true).clicked() {
                    install::show(&self.places.dir.join("START-HERE.txt"));
                }
                right -= w + 16.0;
            }
            let left = row.left() + 18.0;
            text(ui, pos2(left, row.top() + 14.0), right - left, name, look::title(15.0), TEXT);
            text(ui, pos2(left, row.top() + 36.0), right - left, about, look::body(13.5), MUTED);
        }

        let list = [("Close", Kind::Plain), ("Open Veyl", Kind::Main)];
        let width = self.footer_width(ui, area, &list);
        let mut lines = vec![(
            "Uninstall it any time from Installed apps in Windows Settings.".to_string(),
            MUTED,
        )];
        if let Some(note) = state.note {
            lines.insert(0, (note, look::AMBER));
        }
        small_print(ui, area.left(), area.bottom() - 12.0, width, &lines);
        let can_open = !self.places.sandbox;
        match self.buttons(
            ui,
            area,
            &[("Close", Kind::Plain, true), ("Open Veyl", Kind::Main, can_open)],
        ) {
            Some(0) => self.close(&ctx),
            Some(_) => {
                install::open_veyl(&self.places);
                self.close(&ctx);
            }
            None => {}
        }
    }

    fn uninstall_screen(&mut self, ui: &mut Ui, area: Rect) {
        let ctx = ui.ctx().clone();
        let state = self.state();
        if self.screen == Screen::Removing && state.done {
            self.screen = Screen::Removed;
        }
        let removed = self.screen == Screen::Removed;
        let working = self.screen == Screen::Removing && state.problem.is_none();
        let data = self.places.data.display().to_string();
        if removed {
            self.hero(
                ui,
                area,
                "Veyl is uninstalled",
                "The app, its shortcuts, the browser helper and Start with Windows are gone.",
            );
        } else {
            self.hero(
                ui,
                area,
                "Uninstall Veyl",
                "Removes the app, its shortcuts, the browser helper and Start with Windows.",
            );
        }

        // The note that vaults stay.
        let painter = ui.painter().clone();
        let y = area.top() + 76.0 + 22.0;
        let behind = painter.add(Shape::Noop);
        let left = area.left() + 18.0 + 22.0 + 14.0;
        let width = area.right() - 18.0 - left;
        let mut h = 18.0;
        h += text(
            ui,
            pos2(left, y + h),
            width,
            "Your vaults stay on this PC",
            look::title(15.0),
            TEXT,
        );
        h += 5.0;
        let words = format!(
            "They and their backups stay in {data}, so installing Veyl again opens them as before. To remove them for good, delete that folder yourself."
        );
        h += text(ui, pos2(left, y + h), width, &words, look::body(14.0), SOFT);
        h += 12.0;
        let w = look::button_width(ui, "Show the folder", Kind::Small);
        let rect = Rect::from_min_size(pos2(left, y + h), vec2(w, 38.0));
        if look::button(ui, rect, "Show the folder", Kind::Small, self.places.data.is_dir())
            .clicked()
        {
            install::show(&self.places.data);
        }
        h += 38.0 + 18.0;
        let card = Rect::from_min_size(pos2(area.left(), y), vec2(area.width(), h));
        painter.set(behind, look::panel_shape(card, Some(Color32::from_rgb(47, 106, 87))));
        look::shield(&painter, pos2(area.left() + 18.0, y + 19.0), look::GREEN);

        if !removed {
            text(
                ui,
                pos2(area.left(), card.bottom() + 22.0),
                area.width(),
                "If Veyl is open, it locks and closes first. In Chrome and Edge, remove the Veyl extension from their extensions page.",
                look::body(14.0),
                SOFT,
            );
        }

        let list = [("Cancel", Kind::Plain), ("Uninstall", Kind::Danger)];
        let width = self.footer_width(ui, area, &list);
        let where_ = format!("Veyl {} · {}", install::VERSION, self.places.dir.display());
        match (&state.problem, removed) {
            (Some(problem), _) => {
                let words = match problem {
                    Problem::StillOpen => "Veyl is still running. Right-click its icon by the clock, choose Quit Veyl, then Try again.".to_string(),
                    Problem::Empty => String::new(),
                    Problem::Failed(why) => why.clone(),
                };
                let h = ui
                    .painter()
                    .layout(words.clone(), look::body(13.5), look::PINK, width)
                    .size()
                    .y;
                text(
                    ui,
                    pos2(area.left(), area.bottom() - h - 12.0),
                    width,
                    &words,
                    look::body(13.5),
                    look::PINK,
                );
                match self.buttons(
                    ui,
                    area,
                    &[("Close", Kind::Plain, true), ("Try again", Kind::Danger, true)],
                ) {
                    Some(0) => self.close(&ctx),
                    Some(_) => {
                        self.screen = Screen::Uninstall;
                        self.start(&ctx);
                    }
                    None => {}
                }
            }
            (None, true) => {
                small_print(ui, area.left(), area.bottom() - 12.0, width, &[(where_, MUTED)]);
                if self.buttons(ui, area, &[("Close", Kind::Main, true)]).is_some() {
                    self.close(&ctx);
                }
            }
            (None, false) => {
                small_print(ui, area.left(), area.bottom() - 12.0, width, &[(where_, MUTED)]);
                let go = if working { "Uninstalling…" } else { "Uninstall" };
                match self.buttons(
                    ui,
                    area,
                    &[("Cancel", Kind::Plain, !working), (go, Kind::Danger, !working)],
                ) {
                    Some(0) => self.close(&ctx),
                    Some(_) => self.start(&ctx),
                    None => {}
                }
                if working {
                    ctx.request_repaint();
                }
            }
        }
    }
}

/// "about 20 MB", from what is inside.
fn size_text() -> String {
    let bytes: u64 = install::PAYLOAD_SIZE.parse().unwrap_or(0);
    let mb = (bytes as f64 / 1_000_000.0).round().max(1.0);
    format!("{mb} MB")
}
