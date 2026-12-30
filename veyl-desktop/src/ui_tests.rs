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
    settings::Group,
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

        for view in [View::Favorites, View::Attention, View::Tag("work".into())] {
            r.open().view = view;
            r.settle("a view");
        }
        r.open().view = View::Settings;
        for group in Group::ALL {
            r.app.settings.settings_group = group;
            assert!(has(&r.settle(group.name()), group.name()));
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
        let words = r.open().generator.words_mode();
        *words = true;
        assert!(has(&r.settle("the generator, words"), "Number of words"));
        let fern = r.open().vault.entries().iter().find(|e| e.title == "Fernmail").unwrap().id();
        r.open().panel = Panel::view(fern);
        assert!(has(&r.settle("an entry with 2FA"), "Copy 2FA code"));
        r.open().panel = Panel::edit(r.open().vault.get(fern).unwrap());
        assert!(has(&r.settle("editing an entry with 2FA"), "Setup key"));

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
            Modal::ImportFile { path: String::new(), error: "No".into() },
            Modal::Imported {
                file: "/tmp/passwords.csv".into(),
                done: veyl_core::transfer::Applied { added: 3, updated: 1 },
            },
            Modal::export(String::new()),
            Modal::Breach,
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

/// Takes the open vault out of the app for a call that needs both.
fn with_open(r: &mut Robot, act: impl FnOnce(&mut Veyl, &mut Open)) {
    let Screen::Open(mut open) = std::mem::replace(&mut r.app.screen, Screen::Blank) else {
        panic!("no vault is open")
    };
    act(&mut r.app, &mut open);
    r.app.screen = Screen::Open(open);
}

/// A file is looked over, nothing is saved until Import, and the file can go.
#[test]
fn importing_a_file() {
    let mut r = Robot::new((1240.0, 800.0));
    r.app.start_demo();
    r.wait();
    r.settle("the vault");
    let before = r.open().vault.entries().len();
    let first = r.open().vault.entries()[0].clone();

    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("Chrome Passwords.csv");
    let csv = format!(
        "name,url,username,password,note\n\
         Sample shop,https://shop.example/,sam,shop-SAMPLE-pw,\n\
         {},https://{}/,{},{},\n",
        first.title,
        first.url,
        first.username,
        first.password.expose()
    );
    std::fs::write(&file, csv).unwrap();
    with_open(&mut r, |app, open| app.read_import(open, file.clone()).unwrap());
    let controls = r.settle("the import review");
    assert!(has(&controls, "Import 1"), "{controls:?}");
    assert!(has(&controls, "Add anyway"));
    assert_eq!(r.open().vault.entries().len(), before, "nothing added before Import");

    with_open(&mut r, |app, open| {
        let review = open.review.take().unwrap();
        app.apply_import(open, *review);
    });
    r.settle("after importing");
    assert_eq!(r.open().vault.entries().len(), before + 1);
    assert!(matches!(r.open().modal, Some(Modal::Imported { .. })));
    assert!(file.exists());
}

/// The master password is checked before anything is written.
#[test]
fn exporting_needs_the_master_password() {
    let mut r = Robot::new((1240.0, 800.0));
    r.app.start_demo();
    r.wait();
    r.settle("the vault");
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("export.csv");

    let wrong = veyl_core::Secret::new("not the demo password");
    with_open(&mut r, |app, open| app.export(open, wrong, file.clone()));
    r.settle("checking");
    r.wait();
    r.settle("after a wrong password");
    assert!(!file.exists());
    assert!(matches!(r.open().modal, Some(Modal::Export { .. })));

    let right = veyl_core::Secret::new("sample password");
    with_open(&mut r, |app, open| app.export(open, right, file.clone()));
    r.settle("checking");
    r.wait();
    r.settle("after exporting");
    let csv = std::fs::read_to_string(&file).unwrap();
    assert!(csv.starts_with("name,url,username,password,note,tags,favorite,fields"));
    for entry in r.open().vault.entries() {
        assert!(csv.contains(entry.password.expose()), "every entry is in the file");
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

/// A 2FA key typed in the editor is checked, saved, and its code copied.
#[test]
fn adding_a_2fa_key() {
    let mut r = Robot::new((1240.0, 800.0));
    r.app.start_demo();
    r.wait();
    r.settle("the vault");
    let id = r.open().vault.entries()[0].id();
    let entry = r.open().vault.get(id).unwrap().clone();
    r.open().panel = Panel::edit(&entry);
    r.settle("editing");
    r.open().panel.set_totp("not a key!");
    with_open(&mut r, |app, open| app.save_panel(open));
    assert!(r.open().vault.get(id).unwrap().totp.is_empty(), "a bad key is refused");

    r.open().panel.set_totp("otpauth://totp/Sample:sam?secret=JBSWY3DPEHPK3PXP&issuer=Sample");
    with_open(&mut r, |app, open| app.save_panel(open));
    assert!(!r.open().vault.get(id).unwrap().totp.is_empty());
    assert!(has(&r.settle("the entry"), "Copy 2FA code"));
}

/// The browser can give a login its 2FA key from a setup page, only for its
/// own site, and asks before replacing one.
#[test]
fn adding_a_2fa_key_from_a_page() {
    use base64::Engine;
    use veyl_core::Secret;
    use veyl_host::protocol::{Reply, Request};

    let mut r = Robot::new((1240.0, 800.0));
    r.app.start_demo();
    r.wait();
    r.settle("the vault");
    let browser = "C:/Programs/Sample/browser.exe".to_owned();
    r.open().vault.allow_browser(&browser);
    let entry = r.open().vault.entries().iter().find(|e| e.totp.is_empty() && !e.url.is_empty());
    let (id, site) = entry.map(|e| (e.id(), e.url.clone())).expect("a demo login without a key");
    let url = format!("https://{site}/settings/2fa");
    let link = "otpauth://totp/Sample:sam?secret=JBSWY3DPEHPK3PXP&issuer=Sample";
    let picture = base64::engine::general_purpose::STANDARD.encode(crate::qr::sample_png(link));
    let add = |url: &str, picture: Option<&str>, keys: &[&str], replace| Request::AddKey {
        id,
        url: url.to_owned(),
        picture: picture.map(Secret::new),
        keys: keys.iter().map(|k| Secret::new(*k)).collect(),
        replace,
    };

    let elsewhere = r
        .app
        .answer(add("https://elsewhere.example/2fa", Some(&picture), &[], false), browser.clone());
    assert!(matches!(elsewhere, Reply::Error { .. }), "another site's page");
    let nothing = r.app.answer(add(&url, None, &["not a key"], false), browser.clone());
    assert!(matches!(nothing, Reply::Error { .. }), "nothing readable");
    assert!(r.open().vault.get(id).unwrap().totp.is_empty());

    let added = r.app.answer(add(&url, Some(&picture), &[], false), browser.clone());
    assert!(matches!(added, Reply::Code { .. }), "{added:?}");
    assert_eq!(r.open().vault.get(id).unwrap().totp.expose(), link);

    let again = r.app.answer(add(&url, None, &["GEZD GNBV GY3T QOJQ"], false), browser.clone());
    assert!(matches!(again, Reply::HasKey));
    let replaced = r.app.answer(add(&url, None, &["GEZD GNBV GY3T QOJQ"], true), browser);
    assert!(matches!(replaced, Reply::Code { .. }), "{replaced:?}");
    assert_eq!(r.open().vault.get(id).unwrap().totp.expose(), "GEZD GNBV GY3T QOJQ");
}

#[test]
fn settings_come_in_groups_and_search_finds_any() {
    let mut r = Robot::new((1240.0, 800.0));
    r.app.start_demo();
    r.wait();
    r.open().go(View::Settings);
    r.app.settings.settings_group = Group::Locking;
    let c = r.settle("Locking & privacy");
    assert!(has(&c, "1 min") && has(&c, "Your data"));
    assert!(!has(&c, "Export to a CSV file…"), "only one group at a time");

    r.app.settings.settings_group = Group::Data;
    assert!(has(&r.settle("Your data"), "Export to a CSV file…"));

    // A search looks in every group, by name, words or group.
    r.open().query = "auto lock".into();
    let c = r.settle("searching");
    assert!(has(&c, "1 min") && !has(&c, "Export to a CSV file…"));
    r.open().query = "lock".into();
    let c = r.settle("searching for lock");
    assert!(has(&c, "1 min") && !has(&c, "Change password"), "not Unlock & recovery");
    r.open().query = "csv".into();
    let c = r.settle("searching again");
    assert!(has(&c, "Export to a CSV file…") && has(&c, "Choose a file…"));
    r.open().query = "nothing like this".into();
    let c = r.settle("searching for nothing");
    assert!(!has(&c, "1 min") && !has(&c, "Change password"));

    // Leaving Settings forgets the search.
    r.open().go(View::All);
    assert!(r.open().query.is_empty());
}

#[test]
fn the_tray_menu_does_what_it_says() {
    use veyl_guard::tray::Pick;

    let mut r = Robot::new((1240.0, 800.0));
    r.app.start_demo();
    r.wait();
    let look = r.app.tray_look();
    assert!(look.open && look.can_lock && look.first == "Open Veyl");
    assert!(look.tip.starts_with("Veyl · open, locks in"), "{}", look.tip);

    let private = r.app.settings.private_window;
    r.app.picked(Pick::Toggle(2));
    assert_ne!(r.app.settings.private_window, private);
    assert_eq!(r.app.tray_look().toggles[2].1, !private);

    // Turning on the breach check asks first, in Settings.
    assert!(!r.app.settings.breach_check);
    r.app.picked(Pick::Toggle(1));
    assert!(matches!(r.open().modal, Some(Modal::Breach)));
    assert!(r.open().view == View::Settings);
    assert_eq!(r.app.settings.settings_group, Group::Online);
    assert!(!r.app.settings.breach_check, "not before saying yes");

    r.app.picked(Pick::Lock);
    assert!(matches!(r.app.screen, Screen::Lock(_)));
    let look = r.app.tray_look();
    assert!(!look.open && !look.can_lock && look.first == "Unlock Veyl…");

    // Without a tray icon, the X still quits.
    assert!(r.app.tray.is_none());
    assert!(!r.app.close_to_tray());
}
