//! Deleted entries, until they are gone for good.

use eframe::egui::{pos2, vec2, Align2, Rect, ScrollArea, Sense, Ui, UiBuilder};
use veyl_core::TRASH_DAYS;

use crate::{
    app::Veyl,
    theme::*,
    vault_view::{ago, Open},
    widgets::{self, button, Kind},
};

impl Veyl {
    pub fn trash_view(&mut self, ui: &mut Ui, open: &mut Open) {
        widgets::text(ui, "Trash", title(23.0), TEXT);
        let about = format!("Deleted entries stay here for {TRASH_DAYS} days.");
        widgets::text(ui, about, body(15.0), SOFT);
        ui.add_space(4.0);
        let mut back = None;
        let gone: Vec<_> = open
            .vault
            .trash()
            .iter()
            .map(|d| {
                let name = if d.entry.title.is_empty() { "Untitled" } else { &d.entry.title };
                let sub = match d.entry.username.as_str() {
                    "" => format!("Deleted {}", ago(d.deleted_at)),
                    user => format!("{user}, deleted {}", ago(d.deleted_at)),
                };
                (d.entry.id(), name.to_owned(), sub)
            })
            .collect();
        if gone.is_empty() {
            widgets::text(ui, "It is empty.", title(17.0), TEXT);
            return;
        }
        let label = if open.empty_sure { "Click again to erase them all" } else { "Empty trash" };
        if button(ui, label, Kind::Danger, None).clicked() {
            if open.empty_sure {
                open.vault.empty_trash();
                if self.save(open) {
                    self.say("The trash is empty");
                }
            }
            open.empty_sure = !open.empty_sure;
            return;
        }
        ui.add_space(4.0);
        ScrollArea::vertical().id_salt("trash").auto_shrink(false).show(ui, |ui| {
            let width = (ui.available_width() - 14.0).min(760.0);
            for (id, name, sub) in gone {
                let (rect, _) = ui.allocate_exact_size(vec2(width, 66.0), Sense::hover());
                if !ui.is_rect_visible(rect) {
                    continue;
                }
                ui.painter().add(Backdrop::get(ui.ctx()).glass(ui.ctx(), rect, 18, 0.0));
                let at = rect.left_center() + vec2(18.0, 0.0);
                let w = width - 160.0;
                widgets::line(ui, at, Align2::LEFT_BOTTOM, w, &name, title(15.5), TEXT);
                widgets::line(ui, at + vec2(0.0, 2.0), Align2::LEFT_TOP, w, &sub, body(14.0), SOFT);
                let spot = Rect::from_min_size(
                    pos2(rect.right() - 116.0, rect.center().y - 22.0),
                    vec2(104.0, 44.0),
                );
                ui.scope_builder(UiBuilder::new().max_rect(spot).id_salt(id), |ui| {
                    if button(ui, "Restore", Kind::Plain, Some(104.0)).clicked() {
                        back = Some(id);
                    }
                });
            }
        });
        if let Some(id) = back {
            if open.vault.restore_entry(id).is_ok() {
                open.health.update(open.vault.entries(), id);
                if self.save(open) {
                    self.say("Entry restored");
                }
            }
        }
    }
}
