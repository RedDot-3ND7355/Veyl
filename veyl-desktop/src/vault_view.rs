//! The open vault: sidebar, entry cards and settings.

use std::collections::BTreeMap;

use eframe::egui::{
    self, pos2, vec2, Align2, Color32, CursorIcon, Id, Key, Modifiers, Rect, Role, ScrollArea,
    Sense, Stroke, StrokeKind, Ui, UiBuilder, Vec2, WidgetInfo,
};
use veyl_core::{hello, pin, Entry, Health, Secret, Strength, Vault};

use crate::{
    app::{Screen, Then, Veyl},
    entry_panel::{Generator, Panel},
    icons::{self, Icon},
    modals::Modal,
    pwned::{News, Standing},
    settings::{Group, Motion, Sort},
    theme::*,
    widgets::{self, button, icon_button_at, segments, Field, Kind},
};

type EntryId = veyl_core::Id;

#[derive(Clone, PartialEq, Eq)]
pub enum View {
    All,
    Favorites,
    Attention,
    Tag(String),
    Trash,
    Settings,
    /// Looking over a file before importing it.
    Import,
}

pub struct Open {
    pub vault: Vault,
    pub health: Health,
    pub view: View,
    pub query: String,
    pub panel: Panel,
    pub generator: Generator,
    pub modal: Option<Modal>,
    pub leave: Option<Leave>,
    /// Asked of the keychain only when it may have changed.
    pub pin_on: Option<bool>,
    /// How old the last backups are, in words. Read when Settings opens.
    pub backups: Option<String>,
    pub empty_sure: bool,
    focus_search: bool,
    /// The file being imported, while [`View::Import`] shows it.
    pub review: Option<Box<crate::import::Review>>,
    /// Breach checks under way, while that setting is on.
    pub breaches: crate::pwned::Checks,
}

type VaultWork = Box<dyn FnOnce(&mut Open) -> Option<String> + Send>;

/// Ways out of this screen, acted on once it has been drawn.
pub enum Leave {
    Lock(Option<EntryId>),
    NewProfile,
    Restore,
    /// Slow work on the vault, with a label to show meanwhile. The text it
    /// returns is shown when the vault is back.
    Work(&'static str, VaultWork),
}

impl Open {
    pub fn new(vault: Vault) -> Self {
        Self {
            health: Health::check(vault.entries()),
            vault,
            view: View::All,
            query: String::new(),
            panel: Panel::None,
            generator: Generator::default(),
            modal: None,
            leave: None,
            pin_on: None,
            backups: None,
            empty_sure: false,
            focus_search: false,
            review: None,
            breaches: Default::default(),
        }
    }

    /// Changes the view. An unfinished edit stays open beside it.
    pub fn go(&mut self, view: View) {
        if view != View::Import {
            // Leaving the review drops the file's logins.
            self.review = None;
        }
        self.view = view;
        self.backups = None;
        self.empty_sure = false;
        self.query.clear();
        if !self.panel.has_unsaved() {
            self.panel = Panel::None;
        }
    }

    /// Entries to list, filtered and sorted.
    fn listed(&self, sort: Sort) -> Vec<EntryId> {
        let mut list: Vec<&Entry> = self
            .vault
            .search(&self.query)
            .filter(|e| match &self.view {
                View::Favorites => e.favorite,
                View::Attention => self.health.needs_attention(e.id()),
                View::Tag(t) => e.tags.contains(t),
                View::All | View::Settings | View::Trash | View::Import => true,
            })
            .collect();
        list.sort_by_cached_key(|e| e.title.to_lowercase());
        match sort {
            Sort::Name => {}
            Sort::Recent => {
                list.sort_by_key(|e| std::cmp::Reverse(e.last_used_at().unwrap_or(e.created_at())))
            }
            Sort::Weakest => {
                list.sort_by(|a, b| {
                    let value = |e: &Entry| self.health.strength(e.id()).1;
                    value(a).total_cmp(&value(b))
                });
            }
        }
        list.into_iter().map(Entry::id).collect()
    }

    pub fn status(&self, id: EntryId) -> (&'static str, Color32) {
        if self.health.times_breached(id) > 0 {
            return ("Found in data breaches", DANGER);
        }
        let (level, _) = self.health.strength(id);
        match (level, self.health.is_reused(id)) {
            (Strength::Weak, true) => ("Weak and reused", WARN),
            (Strength::Weak, false) => ("Weak password", WARN),
            (_, true) => ("Reused password", WARN),
            (Strength::Fair, false) => ("Fair password", GOLD),
            (Strength::Strong, false) => ("Strong password", GOOD),
        }
    }
}

impl Veyl {
    /// Shows `panel`, unless that would lose an unfinished edit.
    fn show_panel(&mut self, open: &mut Open, panel: Panel) {
        if open.panel.has_unsaved() {
            self.say("Save or cancel your changes first");
        } else {
            open.panel = panel;
        }
    }

    /// Saves, and says so if that fails. The change stays in memory then.
    pub fn save(&mut self, open: &mut Open) -> bool {
        match open.vault.save() {
            Ok(()) => true,
            Err(e) => {
                self.say(format!("Not saved yet: {e}"));
                false
            }
        }
    }

    pub fn copy_password(&mut self, open: &mut Open, id: EntryId) {
        let Some(entry) = open.vault.get(id) else { return };
        if self.copy("Password", &entry.password) && open.vault.mark_used(id).is_ok() {
            self.save(open);
        }
    }

    pub fn show_open(&mut self, ui: &mut Ui, mut open: Box<Open>) -> Screen {
        if open.modal.is_none() {
            self.shortcuts(ui, &mut open);
        }
        if self.settings.breach_check {
            let open = &mut *open;
            match open.breaches.poll(ui.ctx(), &open.vault, &mut open.health) {
                Some(News::Failed(why)) => self.say(why),
                Some(News::Done { checked, found: 0 }) => self.say(format!(
                    "All clear: none of your {} are in known breaches",
                    passwords(checked)
                )),
                Some(News::Done { found, .. }) => {
                    let text = match found {
                        1 => "1 password was found in breaches".to_owned(),
                        n => format!("{n} passwords were found in breaches"),
                    };
                    self.say_with(text, "Show them", View::Attention);
                }
                None => {}
            }
        }
        let area = ui.available_rect_before_wrap().shrink(16.0);
        let side = Rect::from_min_size(area.min, vec2(244.0, area.height()));
        let showing = !matches!(open.panel, Panel::None);
        let t = ease(crate::theme::glide(ui.ctx(), Id::unique("panel"), showing, 0.24));

        // Leave at least one column of cards. In a small window, or with large
        // text, there is no room beside the panel: then it covers the cards.
        let room = area.width() - 244.0 - 32.0 - 296.0;
        let covers = room < 320.0;
        let most = room.clamp(320.0, 540.0);
        self.settings.panel_width = self.settings.panel_width.clamp(320.0, most);
        let width = self.settings.panel_width;
        let panel = Rect::from_min_size(
            pos2(area.right() - width + (width + 24.0) * (1.0 - t), area.top()),
            vec2(width, area.height()),
        );
        let main = Rect::from_min_max(
            pos2(side.right() + 16.0, area.top()),
            pos2(area.right() - if covers { 0.0 } else { (width + 16.0) * t }, area.bottom()),
        );

        self.glass_in(ui, side, 0.0, |app, ui| app.sidebar(ui, &mut open));
        ui.scope_builder(UiBuilder::new().max_rect(main).id_salt("main"), |ui| {
            ui.shrink_clip_rect(main.expand2(vec2(12.0, 4.0)));
            match open.view {
                View::Settings => self.settings_view(ui, &mut open),
                View::Trash => self.trash_view(ui, &mut open),
                View::Import => self.import_view(ui, &mut open),
                _ => self.entries_view(ui, &mut open),
            }
        });
        if t > 0.0 {
            self.glass_in(ui, panel, 0.75, |app, ui| {
                ui.multiply_opacity(t);
                app.entry_panel(ui, &mut open);
            });
            self.resize_handle(ui, panel);
        }
        // Not over something that is being typed.
        if open.modal.is_none() && !open.panel.has_unsaved() {
            open.modal = self.asking.take().map(Modal::Browser);
        }
        self.show_modal(ui, &mut open);

        match open.leave.take() {
            None => Screen::Open(open),
            Some(Leave::Lock(pick)) => {
                let pick = pick.or(Some(open.vault.info().id));
                drop(open);
                self.lock(pick);
                Screen::Blank
            }
            Some(Leave::NewProfile) => {
                drop(open);
                self.lock(None);
                self.screen = Screen::Blank;
                Screen::Setup(crate::setup::Setup::new(false))
            }
            Some(Leave::Restore) => {
                let id = open.vault.info().id;
                drop(open);
                self.lock(Some(id));
                self.screen = Screen::Blank;
                Screen::Restore(self.restore_screen(Some(id)))
            }
            Some(Leave::Work(label, work)) => {
                self.run(move || -> Then {
                    let said = work(&mut open);
                    Box::new(move |app| {
                        app.opened(*open);
                        if let Some(text) = said {
                            app.say(text);
                        }
                    })
                });
                Screen::Working(label)
            }
        }
    }

    fn shortcuts(&mut self, ui: &Ui, open: &mut Open) {
        let hit = |key| ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, key));
        if hit(Key::F) {
            // Settings has a search of its own.
            if matches!(open.view, View::Trash | View::Import) {
                open.go(View::All);
            }
            open.focus_search = true;
        }
        if hit(Key::N) {
            self.show_panel(open, Panel::new_entry());
        }
        if hit(Key::L) {
            open.leave = Some(Leave::Lock(None));
        }
        let editing = matches!(open.panel, Panel::Edit(_));
        if !editing && ui.input(|i| i.key_pressed(Key::Escape)) {
            open.panel = Panel::None;
        }
    }

    fn glass_in(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        glow: f32,
        add: impl FnOnce(&mut Self, &mut Ui),
    ) {
        let glass = Backdrop::get(ui.ctx()).glass(ui.ctx(), rect, widgets::ROUND.nw, glow);
        ui.painter().add(glass);
        let builder = UiBuilder::new().max_rect(rect.shrink(16.0)).id_salt(rect.width() as i32);
        ui.scope_builder(builder, |ui| {
            ui.shrink_clip_rect(rect.shrink(1.0));
            add(self, ui);
        });
    }

    fn resize_handle(&mut self, ui: &Ui, panel: Rect) {
        let strip = Rect::from_center_size(panel.left_center(), vec2(10.0, panel.height() - 48.0));
        let r = ui
            .interact(strip, Id::unique("panel-resize"), Sense::drag())
            .on_hover_and_drag_cursor(CursorIcon::ResizeHorizontal);
        if r.hovered() || r.dragged() {
            let grip = Rect::from_center_size(panel.left_center(), vec2(3.0, 56.0));
            ui.painter().rect_filled(grip, 2.0, accent(ui.ctx()));
        }
        self.settings.panel_width -= r.drag_delta().x;
        if r.drag_stopped() {
            self.save_settings();
        }
    }

    fn sidebar(&mut self, ui: &mut Ui, open: &mut Open) {
        ui.spacing_mut().item_spacing.y = 4.0;
        let info = open.vault.info();
        let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 56.0), Sense::click());
        r.widget_info(|| {
            WidgetInfo::labeled(Role::Button, true, format!("{}, switch profile", info.name))
        });
        let c = accent(ui.ctx());
        if r.hovered() || r.has_focus() {
            ui.painter().rect_filled(rect, 14.0, fade(c, 0.12));
        }
        widgets::initial(ui, rect.left_center() + vec2(26.0, 0.0), 20.0, &info.name, c);
        let x = rect.left() + 58.0;
        let w = rect.width() - 62.0;
        let at = pos2(x, rect.center().y - 1.0);
        widgets::line(ui, at, Align2::LEFT_BOTTOM, w, &info.name, brand(15.5), TEXT);
        let at = pos2(x, rect.center().y + 2.0);
        widgets::line(ui, at, Align2::LEFT_TOP, w, "Switch profile", body(14.0), SOFT);
        if r.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            open.modal = Some(Modal::Switcher);
        }
        ui.add_space(8.0);

        let entries = open.vault.entries();
        let all = entries.len();
        let favorites = entries.iter().filter(|e| e.favorite).count();
        let risky = entries.iter().filter(|e| open.health.needs_attention(e.id())).count();
        let mut tags: BTreeMap<String, usize> = BTreeMap::new();
        for tag in entries.iter().flat_map(|e| &e.tags) {
            *tags.entry(tag.clone()).or_default() += 1;
        }

        let bottom = 146.0;
        let height = (ui.available_height() - bottom).max(60.0);
        ScrollArea::vertical().max_height(height).auto_shrink(false).show(ui, |ui| {
            let gen = matches!(open.panel, Panel::Generator);
            for (view, label, icon, count) in [
                (View::All, "All entries", Icon::Grid, Some(all)),
                (View::Favorites, "Favorites", Icon::Star, Some(favorites)),
                (View::Attention, "Needs attention", Icon::Alert, Some(risky)),
            ] {
                if nav(ui, open.view == view && !gen, Ok(icon), label, count) {
                    open.go(view);
                }
            }
            if nav(ui, gen, Ok(Icon::Wand), "Generator", None) {
                self.show_panel(open, Panel::Generator);
            }
            let trashed = open.vault.trash().len();
            if trashed > 0 || open.view == View::Trash {
                let on = open.view == View::Trash && !gen;
                if nav(ui, on, Ok(Icon::Trash), "Trash", Some(trashed)) {
                    open.go(View::Trash);
                }
            }
            let on = matches!(open.view, View::Settings | View::Import) && !gen;
            if nav(ui, on, Ok(Icon::Sliders), "Settings", None) {
                open.go(View::Settings);
            }
            if !tags.is_empty() {
                ui.add_space(12.0);
                widgets::text(ui, "   Tags", body(14.0), DIM);
                for (tag, count) in tags {
                    let on = open.view == View::Tag(tag.clone()) && !gen;
                    if nav(ui, on, Err("#"), &tag, Some(count)) {
                        open.go(View::Tag(tag));
                    }
                }
            }
        });

        ui.add_space(8.0);
        let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 78.0), Sense::click());
        let score = 100 - (100 * risky).checked_div(all).unwrap_or(0);
        let words = if risky == 0 { "All good".into() } else { format!("{risky} to fix") };
        r.widget_info(|| {
            WidgetInfo::labeled(Role::Button, true, format!("Healthy passwords {score}%, {words}"))
        });
        let edge = if r.hovered() || r.has_focus() { c } else { LINE };
        ui.painter().rect(rect, 16.0, fade(WELL, 0.7), Stroke::new(1.0, edge), StrokeKind::Inside);
        let ring = rect.left_center() + vec2(41.0, 0.0);
        let shown = crate::theme::glide_to(ui.ctx(), r.id, score as f32 / 100.0, 0.5);
        ui.painter().circle_stroke(ring, 24.0, Stroke::new(5.0, Color32::from_rgb(38, 52, 80)));
        let arc: Vec<_> = (0..=48)
            .map(|i| {
                let a = std::f32::consts::TAU * (shown * i as f32 / 48.0 - 0.25);
                ring + 24.0 * vec2(a.cos(), a.sin())
            })
            .collect();
        ui.painter().line(arc, Stroke::new(5.0, c));
        ui.painter().text(ring, Align2::CENTER_CENTER, score, bold(16.0), TEXT);
        let x = rect.left() + 80.0;
        let w = rect.right() - x - 8.0;
        let at = pos2(x, rect.center().y);
        widgets::line(ui, at, Align2::LEFT_BOTTOM, w, "Password health", bold(14.5), TEXT);
        widgets::line(ui, at, Align2::LEFT_TOP, w, &words, body(14.0), SOFT);
        if r.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            open.go(View::Attention);
        }
        ui.add_space(4.0);
        if nav(ui, false, Ok(Icon::Lock), "Lock now", None) {
            open.leave = Some(Leave::Lock(None));
        }
    }

    fn entries_view(&mut self, ui: &mut Ui, open: &mut Open) {
        ui.horizontal(|ui| {
            let id = Id::unique("search");
            let w = ui.available_width() - 142.0;
            let r = ui.allocate_ui(vec2(w, 44.0), |ui| {
                let hint = "Search names, usernames, sites or tags";
                Field { label: "Search", hint, show_label: false, ..Default::default() }.show(
                    ui,
                    id,
                    &mut open.query,
                )
            });
            if std::mem::take(&mut open.focus_search) {
                r.inner.request_focus();
            }
            if button(ui, "New entry", Kind::Primary, Some(132.0)).clicked() {
                self.show_panel(open, Panel::new_entry());
            }
        });
        ui.add_space(6.0);

        let list = open.listed(self.settings.sort);
        let heading = match &open.view {
            View::Favorites => "Favorites".into(),
            View::Attention => "Needs attention".into(),
            View::Tag(t) => format!("#{t}"),
            _ => "All entries".into(),
        };
        let roomy = ui.available_width() > 560.0;
        ui.horizontal(|ui| {
            let controls = if roomy { 293.0 } else { 0.0 };
            let (rect, _) = ui.allocate_exact_size(
                vec2((ui.available_width() - controls).max(80.0), 44.0),
                Sense::hover(),
            );
            let w = rect.width() - 50.0;
            let at = rect.left_center();
            let drawn = widgets::line(ui, at, Align2::LEFT_CENTER, w, &heading, title(23.0), TEXT);
            let at = drawn.right_center() + vec2(12.0, 2.0);
            let count = list.len().to_string();
            ui.painter().text(at, Align2::LEFT_CENTER, count, body(16.0), DIM);
            if roomy {
                self.list_controls(ui);
            }
        });
        if !roomy {
            ui.horizontal(|ui| self.list_controls(ui));
        }
        ui.add_space(2.0);

        if list.is_empty() {
            let glass = Backdrop::get(ui.ctx());
            let (rect, _) =
                ui.allocate_exact_size(vec2(ui.available_width(), 130.0), Sense::hover());
            ui.painter().add(glass.glass(ui.ctx(), rect, 20, 0.0));
            let words = if !open.query.trim().is_empty() {
                "No entry matches that search."
            } else if open.view == View::Attention {
                "Every password here is strong and used only once."
            } else if open.vault.entries().is_empty() {
                "Add your first login with New entry."
            } else {
                "Nothing here yet."
            };
            ui.painter().text(rect.center(), Align2::CENTER_CENTER, words, title(17.0), TEXT);
            return;
        }

        let rows_mode = self.settings.rows;
        let gap = if rows_mode { 8.0 } else { 14.0 };
        let height = if rows_mode { 66.0 } else { 134.0 };
        ScrollArea::vertical().id_salt("cards").auto_shrink(false).show(ui, |ui| {
            // Room for the scroll bar and for glows at the edges.
            let width = ui.available_width() - 12.0;
            let columns = if rows_mode {
                1
            } else {
                ((width + gap) / (248.0 + gap)).floor().max(1.0) as usize
            };
            let w = (width - gap * (columns - 1) as f32) / columns as f32;
            ui.add_space(4.0);
            let lines = list.len().div_ceil(columns);
            let total = lines as f32 * (height + gap) + 70.0;
            let (area, _) = ui.allocate_exact_size(vec2(width, total), Sense::hover());
            for (i, id) in list.into_iter().enumerate() {
                let (row, col) = (i / columns, i % columns);
                let min = area.min + vec2(col as f32 * (w + gap), row as f32 * (height + gap));
                let rect = Rect::from_min_size(min, vec2(w, height));
                // Only draw what can be seen, so big vaults stay quick.
                if ui.is_rect_visible(rect) {
                    self.card(ui, open, id, rect, rows_mode);
                }
            }
        });
    }

    fn list_controls(&mut self, ui: &mut Ui) {
        let mut changed = segments(
            ui,
            &mut self.settings.sort,
            &[(Sort::Recent, "Recent"), (Sort::Name, "A to Z"), (Sort::Weakest, "Weakest")],
        );
        let (icon, label) = if self.settings.rows {
            (Icon::Grid, "Show as grid")
        } else {
            (Icon::Rows, "Show as list")
        };
        if widgets::icon_button(ui, icon, label).clicked() {
            self.settings.rows = !self.settings.rows;
            changed = true;
        }
        if changed {
            self.save_settings();
        }
    }

    fn card(&mut self, ui: &mut Ui, open: &mut Open, id: EntryId, rect: Rect, row: bool) {
        let Some(e) = open.vault.get(id) else { return };
        let r = ui.interact(rect, Id::unique(("card", id)), Sense::click());
        r.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Open {}", e.title)));
        let selected = open.panel.entry() == Some(id);
        let lit = r.hovered() || r.has_focus() || selected;
        let h = crate::theme::glide(ui.ctx(), r.id, lit, 0.16);
        let rect = rect.translate(vec2(0.0, if row { 0.0 } else { -2.0 * h }));
        ui.painter().add(Backdrop::get(ui.ctx()).glass(ui.ctx(), rect, 18, h));

        let tint = letter_color(&e.title);
        let tile = if row {
            Rect::from_center_size(rect.left_center() + vec2(37.0, 0.0), Vec2::splat(44.0))
        } else {
            Rect::from_min_size(rect.min + vec2(16.0, 16.0), Vec2::splat(46.0))
        };
        let p = ui.painter();
        p.rect(tile, 13.0, fade(WELL, 0.8), Stroke::new(1.0, tint), StrokeKind::Inside);
        let letter = e.title.chars().next().unwrap_or('?').to_uppercase().to_string();
        p.text(tile.center(), Align2::CENTER_CENTER, letter, brand(19.0), tint);

        let button = |x: f32, y: f32| Rect::from_center_size(pos2(x, y), Vec2::splat(38.0));
        let (star, copy, status_at, status_align, name_right) = if row {
            let y = rect.center().y;
            let x = rect.right();
            (button(x - 72.0, y), button(x - 32.0, y), pos2(x - 102.0, y), true, x - 250.0)
        } else {
            let x = rect.right() - 30.0;
            let low = rect.bottom() - 30.0;
            (
                button(x, tile.center().y),
                button(x, low),
                pos2(rect.left() + 16.0, low),
                false,
                x - 20.0,
            )
        };
        let x = tile.right() + 13.0;
        let w = (name_right - x).max(30.0);
        let y = tile.center().y;
        let name = if e.title.is_empty() { "Untitled" } else { &e.title };
        widgets::line(ui, pos2(x, y - 1.0), Align2::LEFT_BOTTOM, w, name, title(15.5), TEXT);
        widgets::line(ui, pos2(x, y + 2.0), Align2::LEFT_TOP, w, &e.username, body(14.0), SOFT);

        let (status, color) = open.status(id);
        let used = match e.last_used_at() {
            Some(at) => format!("Used {}", ago(at)),
            None => format!("Added {}", ago(e.created_at())),
        };
        let (up, down) = if status_align {
            (Align2::RIGHT_BOTTOM, Align2::RIGHT_TOP)
        } else {
            (Align2::LEFT_BOTTOM, Align2::LEFT_TOP)
        };
        let w = if row { 140.0 } else { rect.width() - 80.0 };
        widgets::line(ui, status_at - vec2(0.0, 1.0), up, w, status, body(14.0), color);
        widgets::line(ui, status_at + vec2(0.0, 1.0), down, w, &used, body(13.5), DIM);

        let favorite = e.favorite;
        let (icon, tint) = if favorite { (Icon::StarFilled, GOLD) } else { (Icon::Star, SOFT) };
        let label = if favorite { "Remove from favorites" } else { "Add to favorites" };
        if icon_button_at(ui, star, r.id.with("star"), icon, label, tint).clicked() {
            // Not an edit worth a new "updated" time, but the vault has one door.
            let _ = open.vault.update(id, |e| e.favorite = !favorite);
            self.save(open);
        } else if icon_button_at(ui, copy, r.id.with("copy"), Icon::Copy, "Copy password", SOFT)
            .clicked()
        {
            self.copy_password(open, id);
        } else if r.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            self.show_panel(open, Panel::view(id));
        }
    }

    fn settings_view(&mut self, ui: &mut Ui, open: &mut Open) {
        ui.horizontal(|ui| {
            let w = ui.available_width();
            let at = ui.cursor().left_center() + vec2(0.0, 22.0);
            widgets::line(ui, at, Align2::LEFT_CENTER, w - 320.0, "Settings", title(23.0), TEXT);
            ui.add_space((w - 300.0).max(0.0));
            let r = ui.allocate_ui(vec2(300.0, 44.0), |ui| {
                let field = Field {
                    label: "Search settings",
                    hint: "Search settings",
                    show_label: false,
                    ..Default::default()
                };
                field.show(ui, Id::unique("settings search"), &mut open.query)
            });
            if std::mem::take(&mut open.focus_search) {
                r.inner.request_focus();
            }
        });
        ui.add_space(10.0);
        let mut find = Find::new(self.settings.settings_group, &open.query);
        ui.horizontal_top(|ui| {
            let list = vec2(212.0, ui.available_height());
            ui.allocate_ui_with_layout(list, egui::Layout::top_down(egui::Align::Min), |ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                for group in Group::ALL {
                    let on = !find.searching() && group == find.group;
                    if group_button(ui, on, group) {
                        self.settings.settings_group = group;
                        open.query.clear();
                        self.save_settings();
                    }
                }
            });
            ui.add_space(8.0);
            ui.vertical(|ui| self.settings_rows(ui, open, &mut find));
        });
    }

    fn settings_rows(&mut self, ui: &mut Ui, open: &mut Open, find: &mut Find) {
        let heading = match find.searching() {
            true => format!("Settings matching \u{201c}{}\u{201d}", open.query.trim()),
            false => find.group.name().to_owned(),
        };
        widgets::text(ui, heading, title(18.0), TEXT);
        ui.add_space(2.0);
        ScrollArea::vertical().id_salt("settings").auto_shrink(false).show(ui, |ui| {
            let width = (ui.available_width() - 14.0).min(760.0);
            let mut changed = false;

            let about = "Lock after this long without activity.";
            if let Some(tag) = find.wants(Group::Locking, "Auto-lock", about) {
                let lock = &mut self.settings.lock_minutes;
                setting(ui, width, tag, "Auto-lock", about, |ui| {
                    changed |= segments(ui, lock, &[(1, "1 min"), (5, "5 min"), (15, "15 min")]);
                });
            }
            let about = "Lock at once when the screen locks or the computer sleeps.";
            if cfg!(windows) {
                if let Some(tag) = find.wants(Group::Locking, "Lock with Windows", about) {
                    let with = &mut self.settings.lock_with_system;
                    setting(ui, width, tag, "Lock with Windows", about, |ui| {
                        changed |= segments(ui, with, &[(true, "On"), (false, "Off")]);
                    });
                }
            }
            let about = "Wipe anything you copy after this long.";
            if let Some(tag) = find.wants(Group::Locking, "Clear clipboard", about) {
                let clip = &mut self.settings.clipboard_seconds;
                setting(ui, width, tag, "Clear clipboard", about, |ui| {
                    changed |= segments(ui, clip, &[(10, "10s"), (20, "20s"), (60, "60s")]);
                });
            }
            let about = "Keeps Veyl out of screenshots, recordings and screen sharing.";
            if let Some(tag) = find.wants(Group::Locking, "Hide from screen capture", about) {
                let private = &mut self.settings.private_window;
                setting(ui, width, tag, "Hide from screen capture", about, |ui| {
                    changed |= segments(ui, private, &[(true, "On"), (false, "Off")]);
                });
            }

            let info = open.vault.info();
            let about = "Changing it turns off quick unlock and replaces the recovery code.";
            if let Some(tag) = find.wants(Group::Unlock, "Master password", about) {
                setting(ui, width, tag, "Master password", about, |ui| {
                    if button(ui, "Change password", Kind::Plain, None).clicked() {
                        open.modal = Some(Modal::password(false));
                    }
                });
            }
            let about = "Unlock with your face, fingerprint or Windows PIN. Safer than a Veyl \
                         PIN, because Windows itself checks that it is you.";
            let hello_here = crate::hello::available() && self.home.is_none();
            if let Some(tag) =
                find.wants(Group::Unlock, "Windows Hello", about).filter(|_| hello_here)
            {
                setting(ui, width, tag, "Windows Hello", about, |ui| {
                    if hello::is_on(&self.place.dir, info.id) {
                        if button(ui, "Turn off", Kind::Plain, None).clicked() {
                            match hello::disable(&self.place.dir, info.id, &crate::hello::Hello) {
                                Ok(()) => self.say("Windows Hello is off"),
                                Err(e) => self.say(e.to_string()),
                            }
                        }
                    } else if button(ui, "Turn on", Kind::Plain, None).clicked() {
                        let dir = self.place.dir.clone();
                        open.leave = Some(Leave::Work(
                            "Waiting for Windows Hello",
                            Box::new(move |open| {
                                let on = hello::enable(&dir, &open.vault, &crate::hello::Hello);
                                Some(match on {
                                    Ok(()) => "Windows Hello can now unlock this vault".into(),
                                    Err(_) => "Windows Hello was not turned on".into(),
                                })
                            }),
                        ));
                    }
                });
            }
            let about = "Works on this device only. Your master password still protects the vault.";
            if let Some(tag) = find.wants(Group::Unlock, "PIN quick unlock", about) {
                let (dir, store) = (&self.place.dir, &*self.place.store);
                let pin_on = *open.pin_on.get_or_insert_with(|| {
                    pin::status(dir, info.id, store).is_ok_and(|s| s != pin::Status::Off)
                });
                setting(ui, width, tag, "PIN quick unlock", about, |ui| {
                    let label = if pin_on { "Change PIN" } else { "Set a PIN" };
                    if button(ui, label, Kind::Plain, None).clicked() {
                        open.modal = Some(Modal::pin());
                    }
                    if pin_on && button(ui, "Turn off", Kind::Plain, None).clicked() {
                        open.pin_on = None;
                        match pin::disable(&self.place.dir, info.id, &*self.place.store) {
                            Ok(()) => self.say("PIN unlock is off"),
                            Err(e) => self.say(e.to_string()),
                        }
                    }
                });
            }
            let has_code = info.has_recovery_code;
            let about = if has_code {
                "You have one. Making a new code cancels the old one."
            } else {
                "The only way back in if you forget your master password."
            };
            if let Some(tag) = find.wants(Group::Unlock, "Recovery code", about) {
                setting(ui, width, tag, "Recovery code", about, |ui| {
                    let label = if has_code { "Make a new one" } else { "Make a code" };
                    if button(ui, label, Kind::Plain, None).clicked() {
                        open.leave = Some(Leave::Work(
                            "Making a recovery code",
                            Box::new(|open| match open.vault.create_recovery_code() {
                                Ok(code) => {
                                    open.modal = Some(crate::setup::show_code(&code));
                                    None
                                }
                                Err(e) => Some(e.to_string()),
                            }),
                        ));
                    }
                    if has_code && button(ui, "Remove", Kind::Plain, None).clicked() {
                        match open.vault.remove_recovery_code() {
                            Ok(()) => self.say("The recovery code no longer works"),
                            Err(e) => self.say(e.to_string()),
                        }
                    }
                });
            }

            let about = "Fill and save logins in Chrome and Edge while a vault is open.";
            if let Some(tag) = find.wants(Group::Online, "Browser extension", about) {
                let mut browser = self.bridge.is_some();
                setting(ui, width, tag, "Browser extension", about, |ui| {
                    let folder = crate::browser::extension_folder().filter(|_| browser);
                    if let Some(folder) = folder {
                        // For "Load unpacked", until the extension is in a store.
                        if button(ui, "Show folder", Kind::Plain, None).clicked() {
                            if let Err(e) = crate::browser::show_folder(&folder) {
                                self.say(format!("{}: {e}", folder.display()));
                            }
                        }
                    }
                    if !open.vault.browsers().is_empty() || !self.refused.is_empty() {
                        // Each browser then has to ask again.
                        if button(ui, "Forget browsers", Kind::Plain, None).clicked() {
                            open.vault.forget_browsers();
                            self.refused.clear();
                            if self.save(open) {
                                self.say("Browsers have to ask again");
                            }
                        }
                    }
                    if segments(ui, &mut browser, &[(true, "On"), (false, "Off")]) {
                        self.set_browser(browser);
                    }
                });
            }
            let about = "Looks for your passwords in lists leaked by hacked websites. The only \
                         feature that goes online, so it stays off until you turn it on.";
            if let Some(tag) = find.wants(Group::Online, "Check for breached passwords", about) {
                let note = self
                    .settings
                    .breach_check
                    .then(|| open.breaches.standing(&open.vault, &open.health))
                    .flatten()
                    .map(breach_note);
                let name = "Check for breached passwords";
                setting_with(ui, width, tag, name, about, note, |ui| {
                    let mut on = self.settings.breach_check;
                    if segments(ui, &mut on, &[(true, "On"), (false, "Off")]) {
                        self.set_breach_check(open, on);
                    }
                });
            }

            if self.home.is_none() {
                let last = open
                    .backups
                    .get_or_insert_with(|| {
                        let newest = |f: &std::path::PathBuf| {
                            let all = self.place.dir.backups(info.id, f);
                            all.first().map_or("none yet".into(), |b| ago(b.made_at))
                        };
                        let folders = self.backup_folders();
                        let here = format!("Last one: {}.", newest(&folders[0]));
                        match folders.get(1) {
                            Some(f) if !f.is_dir() => {
                                format!("{here} {} cannot be reached now.", f.display())
                            }
                            Some(f) => format!("{here} In {}: {}.", f.display(), newest(f)),
                            None => format!("{here} Add a second folder, in case this PC breaks."),
                        }
                    })
                    .clone();
                let about = format!("A copy each day, encrypted like the vault. {last}");
                if let Some(tag) = find.wants(Group::Data, "Backups", &about) {
                    setting(ui, width, tag, "Backups", &about, |ui| {
                        if button(ui, "Restore", Kind::Plain, None).clicked() {
                            open.leave = Some(Leave::Restore);
                        }
                        if button(ui, "Second folder", Kind::Plain, None).clicked() {
                            let now = self.settings.backup_folder.as_ref();
                            let path = now.map(|p| p.display().to_string()).unwrap_or_default();
                            open.modal = Some(Modal::Folder { path, error: String::new() });
                        }
                    });
                }
            }
            let about = "From Chrome, Edge, Firefox, Bitwarden, 1Password, KeePassXC or any CSV \
                         file. You see every login, and which are already saved, before \
                         anything is added.";
            if let Some(tag) = find.wants(Group::Data, "Import logins", about) {
                setting(ui, width, tag, "Import logins", about, |ui| {
                    if button(ui, "Choose a file…", Kind::Primary, None).clicked() {
                        self.choose_import(open);
                    }
                });
            }
            let about = "Saves every entry to a CSV file that most password managers can read. \
                         The file is not encrypted, so Veyl asks for your master password first.";
            if let Some(tag) = find.wants(Group::Data, "Export", about) {
                setting(ui, width, tag, "Export", about, |ui| {
                    if button(ui, "Export to a CSV file…", Kind::Plain, None).clicked() {
                        open.modal = Some(Modal::export(String::new()));
                    }
                });
            }

            if cfg!(windows) {
                let about = if self.settings.close_to_tray {
                    "Veyl starts in the tray, locked, when you sign in."
                } else {
                    "Veyl opens minimized and locked when you sign in."
                };
                if let Some(tag) = find.wants(Group::App, "Start with Windows", about) {
                    setting(ui, width, tag, "Start with Windows", about, |ui| {
                        let mut on = self.starts_with_windows();
                        if segments(ui, &mut on, &[(true, "On"), (false, "Off")]) {
                            self.set_starts_with_windows(on);
                        }
                    });
                }
                let about = "The X keeps Veyl running by the clock, off the taskbar. Quit it \
                             from the tray icon's menu.";
                if let Some(tag) = find.wants(Group::App, "Close to tray", about) {
                    let tray = &mut self.settings.close_to_tray;
                    setting(ui, width, tag, "Close to tray", about, |ui| {
                        changed |= segments(ui, tray, &[(true, "On"), (false, "Off")]);
                    });
                }
            }
            let about = "Makes everything larger. Ctrl and + or - work too.";
            if let Some(tag) = find.wants(Group::App, "Text size", about) {
                let zoom = &mut self.settings.zoom;
                setting(ui, width, tag, "Text size", about, |ui| {
                    changed |=
                        segments(ui, zoom, &[(1.0, "Normal"), (1.15, "Large"), (1.3, "Largest")]);
                });
            }
            let about = "Auto follows your system's setting.";
            if let Some(tag) = find.wants(Group::App, "Animations", about) {
                let motion = &mut self.settings.motion;
                setting(ui, width, tag, "Animations", about, |ui| {
                    let options =
                        [(Motion::System, "Auto"), (Motion::Full, "On"), (Motion::Reduced, "Off")];
                    changed |= segments(ui, motion, &options);
                });
            }

            let about = "Its name and colour, or delete it for good.";
            if let Some(tag) = find.wants(Group::Profile, "This profile", about) {
                setting(ui, width, tag, "This profile", about, |ui| {
                    if button(ui, "Edit", Kind::Plain, None).clicked() {
                        open.modal = Some(Modal::Profile {
                            name: info.name.clone(),
                            color: info.color.rgb(),
                        });
                    }
                    if button(ui, "Delete", Kind::Danger, None).clicked() {
                        open.modal = Some(Modal::Delete { typed: String::new() });
                    }
                });
            }

            if changed {
                self.apply_settings();
                self.save_settings();
            }
            if find.shown == 0 {
                let none = "No setting matches that. Try a word like lock, backup or browser.";
                widgets::text(ui, none, body(14.5), SOFT);
            }
            if !find.searching() && find.group == Group::Profile {
                ui.add_space(6.0);
                let place = format!("Vaults are kept in {}", self.place.root.display());
                widgets::text(ui, place, body(14.0), SOFT);
                let keys = "Shortcuts: Ctrl+F search, Ctrl+N new entry, Ctrl+L lock, Esc close.";
                widgets::text(ui, keys, body(14.0), SOFT);
            }
        });
    }

    /// From Settings or the tray. Turning it on asks first, as it goes online.
    pub fn set_breach_check(&mut self, open: &mut Open, on: bool) {
        if on {
            open.modal = Some(Modal::Breach);
        } else {
            self.settings.breach_check = false;
            open.breaches = Default::default();
            open.health.forget_breaches();
            self.save_settings();
        }
    }
}

/// The line under the breach check: how the last one went.
fn breach_note(standing: Standing) -> (String, Color32) {
    match standing {
        Standing::Checking(n) => (format!("Checking {}…", passwords(n)), SOFT),
        Standing::Failed => {
            ("Couldn't reach the breach check. Trying again in 10 minutes.".into(), WARN)
        }
        Standing::Done { checked, found, at } => {
            let what = match found {
                0 => "None found in breaches.".to_owned(),
                1 => "1 found in breaches.".to_owned(),
                n => format!("{n} found in breaches."),
            };
            let tone = if found == 0 { GOOD } else { DANGER };
            (format!("Checked {} {}. {what}", passwords(checked), ago(at)), tone)
        }
    }
}

/// Which settings show: one group's, or those matching a search in any group.
struct Find {
    group: Group,
    words: String,
    shown: usize,
}

impl Find {
    fn new(group: Group, query: &str) -> Self {
        Self { group, words: query.trim().to_lowercase(), shown: 0 }
    }

    fn searching(&self) -> bool {
        !self.words.is_empty()
    }

    /// None if this setting is not shown, else the tag to show beside its
    /// name: its group's, while searching.
    fn wants(&mut self, group: Group, name: &str, about: &str) -> Option<Option<&'static str>> {
        let hit = if self.searching() {
            // Each word must start a word there: "lock" finds Auto-lock but
            // not Unlock.
            let all = format!("{name} {about} {}", group.name()).to_lowercase();
            let theirs: Vec<&str> = all.split(|c: char| !c.is_alphanumeric()).collect();
            self.words.split_whitespace().all(|w| theirs.iter().any(|t| t.starts_with(w)))
        } else {
            group == self.group
        };
        hit.then(|| {
            self.shown += 1;
            self.searching().then(|| group.name())
        })
    }
}

/// One group in the list beside the settings.
fn group_button(ui: &mut Ui, on: bool, group: Group) -> bool {
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 56.0), Sense::click());
    r.widget_info(|| WidgetInfo::selected(Role::Button, true, on, group.name()));
    let c = accent(ui.ctx());
    let t = crate::theme::glide(ui.ctx(), r.id.with("on"), on, 0.18);
    let h = crate::theme::glide(ui.ctx(), r.id, r.hovered() || r.has_focus(), 0.12);
    let p = ui.painter();
    p.rect_filled(rect, 12.0, fade(c, 0.16 * t + 0.08 * h));
    let edge = Stroke::new(1.0, fade(c, (0.55 * t).max(if r.has_focus() { 1.0 } else { 0.0 })));
    p.rect_stroke(rect, 12.0, edge, StrokeKind::Inside);
    let w = rect.width() - 28.0;
    let at = rect.left_center() + vec2(14.0, 0.0);
    widgets::line(ui, at - vec2(0.0, 1.0), Align2::LEFT_BOTTOM, w, group.name(), title(14.5), TEXT);
    widgets::line(ui, at + vec2(0.0, 2.0), Align2::LEFT_TOP, w, group.about(), body(12.5), DIM);
    r.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

fn setting(
    ui: &mut Ui,
    width: f32,
    tag: Option<&str>,
    name: &str,
    about: &str,
    controls: impl FnOnce(&mut Ui),
) {
    setting_with(ui, width, tag, name, about, None, controls);
}

/// "1 password", "42 passwords".
fn passwords(n: usize) -> String {
    format!("{n} password{}", if n == 1 { "" } else { "s" })
}

/// A setting with a line of news under its words, in its own colour.
fn setting_with(
    ui: &mut Ui,
    width: f32,
    tag: Option<&str>,
    name: &str,
    about: &str,
    note: Option<(String, Color32)>,
    controls: impl FnOnce(&mut Ui),
) {
    let id = Id::unique(("setting", name));
    // How wide the controls were last time decides if the words fit beside them.
    let used: f32 = ui.ctx().data(|d| d.get_temp(id)).unwrap_or(200.0);
    let beside = width - used - 54.0;
    let stacked = beside < 230.0;
    let text_width = if stacked { width - 36.0 } else { beside };
    let words = ui.painter().layout(about.into(), body(14.5), SOFT, text_width);
    let note = note.map(|(text, color)| ui.painter().layout(text, body(14.5), color, text_width));
    let note_height = note.as_ref().map_or(0.0, |n| 8.0 + n.size().y);
    let text_height = 26.0 + words.size().y + note_height;
    let height = (text_height + 36.0).max(84.0) + if stacked { 52.0 } else { 0.0 };

    let min = pos2(ui.cursor().left() + 2.0, ui.cursor().top());
    let rect = Rect::from_min_size(min, vec2(width, height));
    ui.painter().add(Backdrop::get(ui.ctx()).glass(ui.ctx(), rect, 18, 0.0));
    let top = if stacked { rect.top() + 18.0 } else { rect.center().y - text_height / 2.0 };
    let at = pos2(rect.left() + 18.0, top);
    widgets::line(ui, at, Align2::LEFT_TOP, text_width, name, title(16.0), TEXT);
    if let Some(tag) = tag {
        // Which group a search result is in.
        let named = ui.painter().layout_no_wrap(name.into(), title(16.0), TEXT).size().x;
        let words = ui.painter().layout_no_wrap(tag.into(), body(12.5), DIM);
        let pill =
            Rect::from_min_size(at + vec2(named + 10.0, 1.0), words.size() + vec2(16.0, 4.0));
        if pill.right() < at.x + text_width {
            ui.painter().rect_stroke(pill, 99.0, Stroke::new(1.0, LINE), StrokeKind::Inside);
            ui.painter().galley(pill.min + vec2(8.0, 2.0), words, DIM);
        }
    }
    let below = at + vec2(0.0, 26.0 + words.size().y + 8.0);
    ui.painter().galley(at + vec2(0.0, 26.0), words, SOFT);
    if let Some(note) = note {
        ui.painter().galley(below, note, SOFT);
    }

    let mut spot = rect.shrink2(vec2(18.0, 18.0));
    let layout = if stacked {
        spot.set_top(rect.bottom() - 62.0);
        egui::Layout::left_to_right(egui::Align::Center)
    } else {
        // Right to left, so the first control added sits at the far right.
        egui::Layout::right_to_left(egui::Align::Center)
    };
    let builder = UiBuilder::new().max_rect(spot).id_salt(name).layout(layout);
    let now =
        ui.scope_builder(builder, |ui| ui.with_layout(layout, controls).response.rect.width());
    if (now.inner - used).abs() > 0.5 {
        ui.ctx().data_mut(|d| d.insert_temp(id, now.inner));
        ui.ctx().request_repaint();
    }
    ui.advance_cursor_after_rect(rect);
}

fn nav(ui: &mut Ui, on: bool, icon: Result<Icon, &str>, label: &str, count: Option<usize>) -> bool {
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 42.0), Sense::click());
    r.widget_info(|| WidgetInfo::selected(Role::Button, true, on, label));
    let c = accent(ui.ctx());
    let t = crate::theme::glide(ui.ctx(), r.id.with("on"), on, 0.18);
    let h = crate::theme::glide(ui.ctx(), r.id, r.hovered() || r.has_focus(), 0.12);
    let p = ui.painter();
    p.rect_filled(rect, 12.0, fade(c, 0.18 * t + 0.08 * h));
    let edge = Stroke::new(1.0, fade(c, (0.6 * t).max(if r.has_focus() { 1.0 } else { 0.0 })));
    p.rect_stroke(rect, 12.0, edge, StrokeKind::Inside);
    let ink = mix(SOFT, Color32::WHITE, t.max(h * 0.5));
    let spot = Rect::from_center_size(rect.left_center() + vec2(22.0, 0.0), Vec2::splat(20.0));
    match icon {
        Ok(icon) => icons::paint(p, icon, spot, 20.0, ink),
        Err(mark) => {
            p.text(spot.center(), Align2::CENTER_CENTER, mark, bold(16.0), c);
        }
    }
    let at = rect.left_center() + vec2(44.0, 0.0);
    widgets::line(ui, at, Align2::LEFT_CENTER, rect.width() - 84.0, label, body(15.0), ink);
    if let Some(n) = count {
        let at = rect.right_center() - vec2(12.0, 0.0);
        ui.painter().text(at, Align2::RIGHT_CENTER, n, body(14.0), ink);
    }
    r.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

fn letter_color(title: &str) -> Color32 {
    let n = title.bytes().fold(7usize, |n, b| n.wrapping_mul(31).wrapping_add(b.into()));
    let [r, g, b] = ACCENTS[n % ACCENTS.len()].1;
    Color32::from_rgb(r, g, b)
}

pub fn ago(at: u64) -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let s = now.saturating_sub(at);
    let some = |n: u64, unit: &str| format!("{n} {unit}{} ago", if n == 1 { "" } else { "s" });
    match s {
        0..=59 => "just now".into(),
        60..=3599 => format!("{} min ago", s / 60),
        3600..=86_399 => some(s / 3600, "hour"),
        86_400..=2_591_999 => some(s / 86_400, "day"),
        2_592_000..=31_535_999 => some(s / 2_592_000, "month"),
        _ => some(s / 31_536_000, "year"),
    }
}

/// A secret made from text typed in a form.
pub fn secret(text: &str) -> Secret {
    Secret::new(text)
}
