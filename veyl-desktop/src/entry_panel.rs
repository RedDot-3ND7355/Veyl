//! The side panel: view an entry, edit it, or generate a password.

use eframe::egui::{
    vec2, Align2, Id, Label, RichText, ScrollArea, Sense, Slider, Stroke, StrokeKind, Ui,
};
use veyl_core::{strength, CustomField, Entry, PasswordRules, Secret};
use zeroize::{Zeroize, ZeroizeOnDrop};

use crate::{
    app::Veyl,
    icons::Icon,
    theme::*,
    vault_view::{secret, Open, View},
    widgets::{self, button, button_pair, checkbox, icon_button, icon_button_at, Field, Kind},
};

type EntryId = veyl_core::Id;

#[derive(Default)]
pub enum Panel {
    #[default]
    None,
    View {
        id: EntryId,
        reveal: bool,
        /// Which hidden custom fields are showing.
        shown: Vec<usize>,
        sure: bool,
    },
    Edit(Box<Draft>),
    Generator,
}

impl Panel {
    pub fn view(id: EntryId) -> Self {
        Self::View { id, reveal: false, shown: Vec::new(), sure: false }
    }

    pub fn new_entry() -> Self {
        Self::Edit(Box::default())
    }

    /// True while leaving would throw away something typed.
    pub fn has_unsaved(&self) -> bool {
        matches!(self, Self::Edit(d) if d.touched)
    }

    pub fn entry(&self) -> Option<EntryId> {
        match self {
            Self::View { id, .. } => Some(*id),
            Self::Edit(d) => d.id,
            _ => None,
        }
    }
}

#[derive(Default, Zeroize, ZeroizeOnDrop)]
pub struct Draft {
    #[zeroize(skip)]
    id: Option<EntryId>,
    title: String,
    username: String,
    url: String,
    tags: String,
    password: String,
    notes: String,
    custom: Vec<(String, String, bool)>,
    reveal: bool,
    generating: bool,
    /// Set once anything was typed, to guard against losing it.
    touched: bool,
    focused: bool,
    error: String,
}

impl Draft {
    fn of(e: &Entry) -> Self {
        let mut d = Self::default();
        d.id = Some(e.id());
        d.title = e.title.clone();
        d.username = e.username.clone();
        d.url = e.url.clone();
        d.tags = e.tags.join(", ");
        d.password = e.password.expose().into();
        d.notes = e.notes.expose().into();
        d.custom = e
            .custom_fields
            .iter()
            .map(|f| (f.label.clone(), f.value.expose().into(), f.hidden))
            .collect();
        d
    }

    fn apply(&self, e: &mut Entry) {
        e.title = self.title.trim().into();
        e.username = self.username.trim().into();
        e.url = self.url.trim().into();
        e.password = secret(&self.password);
        e.notes = secret(&self.notes);
        let mut tags = Vec::new();
        for tag in self.tags.split(',').map(|t| t.trim().trim_start_matches('#').to_lowercase()) {
            if !tag.is_empty() && !tags.contains(&tag) {
                tags.push(tag);
            }
        }
        e.tags = tags;
        e.custom_fields = self
            .custom
            .iter()
            .filter(|(label, value, _)| !(label.trim().is_empty() && value.is_empty()))
            .map(|(label, value, hidden)| CustomField {
                label: label.trim().into(),
                value: secret(value),
                hidden: *hidden,
            })
            .collect();
    }
}

#[derive(Default)]
pub struct Generator {
    rules: PasswordRules,
    password: Secret,
}

impl Generator {
    /// True when the button was pressed; the password is in `self.password`.
    fn show(&mut self, ui: &mut Ui, use_label: &str) -> bool {
        let mut again = self.password.is_empty();
        let mut used = false;
        let edge = Stroke::new(1.0, fade(VIOLET, 0.7));
        eframe::egui::Frame::NONE
            .fill(fade(VIOLET, 0.13))
            .stroke(edge)
            .corner_radius(18)
            .inner_margin(16)
            .show(ui, |ui| {
                let words = RichText::new(self.password.expose()).font(mono(17.0));
                // Fixed height, so the slider does not move while dragging it.
                let (rect, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 74.0), Sense::hover());
                ui.put(rect, Label::new(words).wrap_mode(eframe::egui::TextWrapMode::Wrap));
                widgets::meter(ui, strength(&self.password));
                let mut length = self.rules.length;
                widgets::text(ui, format!("Length: {length}"), body(15.0), TEXT);
                ui.spacing_mut().slider_width = ui.available_width();
                let bar = Slider::new(&mut length, PasswordRules::LENGTHS)
                    .show_value(false)
                    .trailing_fill(true);
                ui.visuals_mut().selection.bg_fill = accent(ui.ctx());
                ui.add(bar).accessible_name("Password length");
                if length != self.rules.length {
                    self.rules.length = length;
                    again = true;
                }
                let before = self.rules;
                let r = &mut self.rules;
                ui.columns(2, |c| {
                    checkbox(&mut c[0], &mut r.upper, "A to Z");
                    checkbox(&mut c[1], &mut r.lower, "a to z");
                    checkbox(&mut c[0], &mut r.digits, "Numbers");
                    checkbox(&mut c[1], &mut r.symbols, "Symbols");
                });
                if !(r.upper || r.lower || r.digits || r.symbols) {
                    *r = before;
                }
                again |= *r != before;
                let (more, take) =
                    button_pair(ui, ("Try another", Kind::Plain), (use_label, Kind::Primary));
                again |= more;
                used = take;
            });
        if again {
            if let Ok(password) = self.rules.generate() {
                self.password = password;
            }
            ui.ctx().request_repaint();
        }
        used
    }
}

/// What a click in the panel asks for, done after drawing.
enum Act {
    Close,
    Edit,
    CopyPassword,
    Copy(String, Secret),
    Delete,
    Save,
    Cancel,
}

impl Veyl {
    pub fn entry_panel(&mut self, ui: &mut Ui, open: &mut Open) {
        // Taken out so the vault can be read while the panel changes.
        let mut panel = std::mem::take(&mut open.panel);
        let heading = match &panel {
            Panel::View { id, .. } => open.vault.get(*id).map_or("", |e| &e.title).to_owned(),
            Panel::Edit(d) if d.id.is_some() => "Edit entry".into(),
            Panel::Edit(_) => "New entry".into(),
            Panel::Generator => "Password generator".into(),
            Panel::None => return,
        };
        let mut act = None;
        ui.horizontal(|ui| {
            let w = ui.available_width() - 50.0;
            let (rect, _) = ui.allocate_exact_size(vec2(w, 40.0), Sense::hover());
            let at = rect.left_center() + vec2(4.0, 0.0);
            widgets::line(ui, at, Align2::LEFT_CENTER, w - 4.0, &heading, title(20.0), TEXT);
            if icon_button(ui, Icon::Close, "Close").clicked() {
                act = Some(Act::Close);
            }
        });
        let key = Id::unique(("panel", panel.entry(), matches!(panel, Panel::Edit(_))));
        ScrollArea::vertical().id_salt(key).auto_shrink(false).show(ui, |ui| {
            // Keep clear of the scroll bar.
            ui.set_max_width(ui.available_width() - 8.0);
            match &mut panel {
                Panel::View { id, reveal, shown, sure } => {
                    if let Some(a) = view_entry(ui, open, *id, reveal, shown, sure) {
                        act = Some(a);
                    }
                }
                Panel::Edit(draft) => {
                    if let Some(a) = edit_entry(ui, draft, &mut open.generator) {
                        act = Some(a);
                    }
                }
                Panel::Generator => {
                    if open.generator.show(ui, "Copy") {
                        let password = open.generator.password.clone();
                        act = Some(Act::Copy("Password".into(), password));
                    }
                }
                Panel::None => {}
            }
            ui.add_space(8.0);
        });
        let id = panel.entry();
        open.panel = match act {
            None => panel,
            Some(Act::Close) => Panel::None,
            Some(Act::Cancel) => id.map_or(Panel::None, Panel::view),
            Some(Act::Edit) => id
                .and_then(|id| open.vault.get(id))
                .map_or(Panel::None, |e| Panel::Edit(Box::new(Draft::of(e)))),
            Some(Act::Copy(what, text)) => {
                self.copy(&what, &text);
                panel
            }
            Some(Act::CopyPassword) => {
                if let Some(id) = id {
                    self.copy_password(open, id);
                }
                panel
            }
            Some(Act::Delete) => {
                if let Some(id) = id {
                    if open.vault.remove(id).is_ok() {
                        open.health.update(open.vault.entries(), id);
                        if self.save(open) {
                            self.say("Moved to the trash");
                        }
                    }
                }
                Panel::None
            }
            Some(Act::Save) => self.save_draft(open, panel),
        };
    }

    fn save_draft(&mut self, open: &mut Open, panel: Panel) -> Panel {
        let Panel::Edit(mut draft) = panel else { return panel };
        if draft.title.trim().is_empty() {
            draft.error = "Give it a name first.".into();
            return Panel::Edit(draft);
        }
        let done = match draft.id {
            Some(id) => open.vault.update(id, |e| draft.apply(e)).map(|()| id),
            None => Entry::try_new("").and_then(|mut e| {
                draft.apply(&mut e);
                open.vault.add(e)
            }),
        };
        match done {
            Ok(id) => {
                open.health.update(open.vault.entries(), id);
                // A new entry might not fit the current filter: show it.
                if draft.id.is_none() || matches!(open.view, View::Settings | View::Trash) {
                    open.view = View::All;
                    open.query.clear();
                }
                if self.save(open) {
                    self.say("Entry saved");
                }
                Panel::view(id)
            }
            Err(e) => {
                draft.error = e.to_string();
                Panel::Edit(draft)
            }
        }
    }
}

/// One value in a box, with its buttons. Returns (copy, reveal) clicks.
fn value_box(
    ui: &mut Ui,
    key: Id,
    label: &str,
    value: &str,
    masked: Option<bool>,
    font_mono: bool,
) -> (bool, bool) {
    let width = ui.available_width();
    let buttons = if masked.is_some() { 84.0 } else { 44.0 };
    let shown = if masked == Some(true) { "••••••••••••" } else { value };
    let font = if font_mono { mono(15.0) } else { body(16.0) };
    let galley =
        ui.painter().layout(shown.to_owned(), font, TEXT, (width - buttons - 26.0).max(40.0));
    let height = (galley.size().y + 40.0).max(62.0);
    let (rect, r) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    r.widget_info(|| {
        let read = if masked == Some(true) { "hidden" } else { value };
        eframe::egui::WidgetInfo::labeled(
            eframe::egui::Role::Label,
            true,
            format!("{label}: {read}"),
        )
    });
    let p = ui.painter();
    p.rect(rect, 14.0, fade(WELL, 0.75), Stroke::new(1.0, LINE), StrokeKind::Inside);
    p.text(rect.min + vec2(14.0, 9.0), Align2::LEFT_TOP, label, body(14.0), DIM);
    p.galley(rect.min + vec2(14.0, 30.0), galley, TEXT);
    let spot = |n: f32| {
        eframe::egui::Rect::from_center_size(
            rect.right_center() - vec2(26.0 + 40.0 * n, 0.0),
            vec2(38.0, 38.0),
        )
    };
    let name = format!("Copy {}", label.to_lowercase());
    let copy = icon_button_at(ui, spot(0.0), key.with("copy"), Icon::Copy, &name, SOFT).clicked();
    let reveal = masked.is_some_and(|hidden| {
        let (icon, name) = if hidden { (Icon::Eye, "Show") } else { (Icon::EyeOff, "Hide") };
        let name = format!("{name} {}", label.to_lowercase());
        icon_button_at(ui, spot(1.0), key.with("eye"), icon, &name, SOFT).clicked()
    });
    (copy, reveal)
}

fn toggle(shown: &mut Vec<usize>, i: usize) {
    match shown.iter().position(|n| *n == i) {
        Some(at) => drop(shown.remove(at)),
        None => shown.push(i),
    }
}

fn view_entry(
    ui: &mut Ui,
    open: &Open,
    id: EntryId,
    reveal: &mut bool,
    shown: &mut Vec<usize>,
    sure: &mut bool,
) -> Option<Act> {
    let e = open.vault.get(id)?;
    let mut act = None;
    let key = Id::unique(("field", id));
    for (label, value) in [("Username", &e.username), ("Website", &e.url)] {
        if !value.is_empty() && value_box(ui, key.with(label), label, value, None, false).0 {
            act = Some(Act::Copy(label.into(), Secret::new(value.as_str())));
        }
        if label == "Username" {
            let (copy, flip) = value_box(
                ui,
                key.with("pw"),
                "Password",
                e.password.expose(),
                Some(!*reveal),
                true,
            );
            *reveal ^= flip;
            if copy {
                act = Some(Act::CopyPassword);
            }
        }
    }
    for (i, f) in e.custom_fields.iter().enumerate() {
        let masked = f.hidden.then(|| !shown.contains(&i));
        let (copy, flip) = value_box(ui, key.with(i), &f.label, f.value.expose(), masked, false);
        if flip {
            toggle(shown, i);
        }
        if copy {
            act = Some(Act::Copy(f.label.clone(), f.value.clone()));
        }
    }
    ui.add_space(2.0);
    widgets::meter(ui, open.health.strength(id));
    let (status, color) = open.status(id);
    widgets::text(ui, status, body(15.0), color);
    if !e.notes.is_empty() {
        widgets::text(ui, "Notes", body(14.0), DIM);
        let notes = RichText::new(e.notes.expose()).font(body(15.5));
        ui.add(Label::new(notes).wrap());
    }
    if !e.tags.is_empty() {
        let tags: Vec<_> = e.tags.iter().map(|t| format!("#{t}")).collect();
        widgets::text(ui, tags.join("  "), body(15.0), accent(ui.ctx()));
    }
    for (i, old) in e.previous_passwords().iter().enumerate() {
        // Numbered apart from the custom fields.
        let i = 1000 + i;
        let label =
            format!("Previous password, replaced {}", crate::vault_view::ago(old.replaced_at));
        let hidden = Some(!shown.contains(&i));
        let (copy, flip) = value_box(ui, key.with(i), &label, old.password.expose(), hidden, true);
        if flip {
            toggle(shown, i);
        }
        if copy {
            act = Some(Act::Copy("Previous password".into(), old.password.clone()));
        }
    }
    ui.add_space(4.0);
    let (copy, edit) = button_pair(ui, ("Copy password", Kind::Primary), ("Edit", Kind::Plain));
    if copy {
        act = Some(Act::CopyPassword);
    }
    if edit {
        act = Some(Act::Edit);
    }
    let w = ui.available_width();
    let label = if *sure { "Click again to delete it" } else { "Delete entry" };
    if button(ui, label, Kind::Danger, Some(w)).clicked() {
        if *sure {
            act = Some(Act::Delete);
        }
        *sure = true;
    }
    act
}

fn edit_entry(ui: &mut Ui, d: &mut Draft, generator: &mut Generator) -> Option<Act> {
    let mut act = None;
    let key = Id::unique(("edit", d.id));
    let field = |label, hint| Field { label, hint, ..Default::default() };
    let mut touched = false;
    let name = field("Name", "What is it for?").show(ui, key.with("title"), &mut d.title);
    if !std::mem::replace(&mut d.focused, true) {
        name.request_focus();
    }
    touched |= name.changed();
    touched |= field("Username", "Username or email")
        .show(ui, key.with("user"), &mut d.username)
        .changed();

    let password =
        Field { secret: !d.reveal, mono: true, ..field("Password", "Type or generate one") };
    touched |= password.show(ui, key.with("password"), &mut d.password).changed();
    if !d.password.is_empty() {
        widgets::meter(ui, strength(&secret(&d.password)));
    }
    let reveal = if d.reveal { "Hide" } else { "Show" };
    let generate = if d.generating { "Hide generator" } else { "Generate" };
    let (show, gen) = button_pair(ui, (reveal, Kind::Plain), (generate, Kind::Plain));
    d.reveal ^= show;
    d.generating ^= gen;
    if d.generating && generator.show(ui, "Use this") {
        d.password.zeroize();
        d.password.push_str(generator.password.expose());
        d.generating = false;
        touched = true;
        // Do not offer the same password for the next entry.
        generator.password = Secret::default();
    }

    touched |= field("Website", "site.example").show(ui, key.with("url"), &mut d.url).changed();
    touched |= field("Tags", "work, email").show(ui, key.with("tags"), &mut d.tags).changed();
    touched |=
        Field { rows: 3, ..field("Notes", "") }.show(ui, key.with("notes"), &mut d.notes).changed();

    let mut remove = None;
    for (i, (label, value, hidden)) in d.custom.iter_mut().enumerate() {
        let key = key.with(("custom", i));
        ui.horizontal(|ui| {
            let w = ui.available_width() - 50.0;
            touched |= ui
                .allocate_ui(vec2(w, 44.0), |ui| {
                    Field { show_label: false, ..field("Field name", "Field name") }.show(
                        ui,
                        key.with("k"),
                        label,
                    )
                })
                .inner
                .changed();
            if icon_button(ui, Icon::Close, "Remove field").clicked() {
                remove = Some(i);
            }
        });
        let field = Field { show_label: false, ..field("Field value", "Value") };
        touched |= field.show(ui, key.with("v"), value).changed();
        touched |= checkbox(ui, hidden, "Hide this value until asked").clicked();
    }
    if let Some(i) = remove {
        d.custom.remove(i);
        touched = true;
    }
    let w = ui.available_width();
    if button(ui, "Add custom field", Kind::Plain, Some(w)).clicked() {
        d.custom.push(Default::default());
    }
    d.touched |= touched;
    if !d.error.is_empty() {
        widgets::text(ui, &d.error, body(15.0), WARN);
    }
    let (cancel, save) = button_pair(ui, ("Cancel", Kind::Plain), ("Save entry", Kind::Primary));
    if cancel {
        act = Some(Act::Cancel);
    }
    if save {
        act = Some(Act::Save);
    }
    act
}
