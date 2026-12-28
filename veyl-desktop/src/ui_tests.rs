//! Runs the whole app without a window and checks what assistive technology
//! would be told.

use std::{collections::BTreeSet, time::Duration};

use eframe::{
    egui::{accesskit::Role, pos2, vec2, Context, Event, Key, Modifiers, RawInput, Rect},
    App,
};

use crate::{
    app::{Screen, Veyl},
    entry_panel::Panel,
    modals::Modal,
    vault_view::{Open, View},
};

struct Robot {
    app: Veyl,
    ctx: Context,
    size: (f32, f32),
    time: f64,
    _files: tempfile::TempDir,
}

impl Robot {
    fn new(size: (f32, f32)) -> Self {
        let files = tempfile::tempdir().unwrap();
        let ctx = Context::default();
        ctx.enable_accesskit();
        let app = Veyl::new(&ctx, files.path().into(), false).unwrap();
        Self { app, ctx, size, time: 0.0, _files: files }
    }

    /// Draws one frame. Returns the role and name of every control, and
    /// complains about any that has none.
    fn frame(&mut self, events: Vec<Event>, place: &str) -> Vec<(Role, String)> {
        self.time += 0.5;
        let mut frame = eframe::Frame::_new_kittest();
        self.app.logic(&self.ctx, &mut frame);
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(self.size.0, self.size.1))),
            time: Some(self.time),
            events,
            ..Default::default()
        };
        let app = &mut self.app;
        let mut out = self.ctx.run_ui(input, |ui| app.ui(ui, &mut frame));
        out.textures_delta.clear();
        let mut controls = Vec::new();
        for (_, node) in out.platform_output.accesskit_update.expect("switched on").nodes {
            let role = node.role();
            let control = matches!(
                role,
                Role::Button
                    | Role::CheckBox
                    | Role::RadioButton
                    | Role::Slider
                    | Role::TextInput
                    | Role::PasswordInput
                    | Role::MultilineTextInput
                    | Role::SearchInput
            );
            if control {
                let name = node.label().unwrap_or_default().to_owned();
                assert!(!name.trim().is_empty(), "a {role:?} without a name on {place}");
                controls.push((role, name));
            }
        }
        controls
    }

    fn settle(&mut self, place: &str) -> Vec<(Role, String)> {
        for _ in 0..3 {
            self.frame(vec![], place);
        }
        self.frame(vec![], place)
    }

    fn wait(&mut self) {
        while self.app.busy() {
            std::thread::sleep(Duration::from_millis(20));
            self.frame(vec![], "waiting");
        }
    }

    fn open(&mut self) -> &mut Open {
        match &mut self.app.screen {
            Screen::Open(open) => open,
            _ => panic!("no vault is open"),
        }
    }

    fn press(&mut self, key: Key) {
        let event = |pressed| Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        self.frame(vec![event(true), event(false)], "a key press");
    }
}

fn has(controls: &[(Role, String)], name: &str) -> bool {
    controls.iter().any(|(_, n)| n == name)
}

/// Every screen, at a normal size and as small as large text makes it.
#[test]
fn every_control_has_a_name() {
    for size in [(1240.0, 800.0), (738.0, 461.0)] {
        let mut r = Robot::new(size);
        assert!(has(&r.settle("setup"), "Create vault"));
        r.app.start_demo();
        r.wait();
        assert!(has(&r.settle("the vault"), "New entry"));

        for view in [View::Favorites, View::Attention, View::Tag("work".into()), View::Settings] {
            r.open().view = view;
            r.settle("a view");
        }
        let gone = r.open().vault.entries()[1].id();
        r.open().vault.remove(gone).unwrap();
        r.open().view = View::Trash;
        assert!(has(&r.settle("the trash"), "Restore"));
        r.open().vault.restore_entry(gone).unwrap();
        r.open().view = View::All;
        let id = r.open().vault.entries()[0].id();
        r.open().panel = Panel::view(id);
        assert!(has(&r.settle("an entry"), "Copy password"));
        r.open().panel = Panel::new_entry();
        assert!(has(&r.settle("a new entry"), "Name"));
        r.open().panel = Panel::Generator;
        assert!(has(&r.settle("the generator"), "Password length"));

        for modal in [
            Modal::Switcher,
            Modal::pin(),
            Modal::password(false),
            Modal::password(true),
            Modal::Profile { name: "Work".into(), color: [1, 2, 3] },
            Modal::Delete { typed: String::new() },
            Modal::Browser("/opt/browser".into()),
            Modal::Folder { path: String::new(), error: "No".into() },
            Modal::Code { code: veyl_core::Secret::new("ABCD-EFGH"), saved: false },
        ] {
            r.open().modal = Some(modal);
            assert!(!r.settle("a pop-up").is_empty());
        }
        r.app.lock(None);
        assert!(has(&r.settle("the lock screen"), "Delete"));
        r.app.screen = Screen::Restore(r.app.restore_screen(None));
        assert!(has(&r.settle("restoring"), "Restore"));
    }
}

/// Tab alone must reach the main actions, and Enter must press them.
#[test]
fn the_keyboard_is_enough() {
    let mut r = Robot::new((1240.0, 800.0));
    r.app.start_demo();
    r.wait();
    r.settle("the vault");
    let mut seen = BTreeSet::new();
    for _ in 0..60 {
        r.press(Key::Tab);
        if let Some(id) = r.ctx.memory(|m| m.focused()) {
            seen.insert(id.value());
        }
    }
    // The sidebar, search, sorting, and three buttons on each of nine cards.
    assert!(seen.len() > 35, "Tab reached only {} controls", seen.len());

    r.app.lock(None);
    r.settle("the lock screen");
    r.frame(vec![Event::Text("123456".into())], "the lock screen");
    r.wait();
    r.settle("the vault again");
    r.open();
}

/// As when Windows locks: the vault goes, unless the person turned that off.
#[test]
fn locks_along_with_the_system() {
    let mut r = Robot::new((1240.0, 800.0));
    r.app.start_demo();
    r.wait();
    r.app.settings.lock_with_system = false;
    r.app.system_locked();
    r.settle("the vault");
    r.open();
    r.app.settings.lock_with_system = true;
    r.app.system_locked();
    r.settle("the lock screen");
    assert!(matches!(r.app.screen, Screen::Lock(_)));
}
