//! Sample vaults in a throwaway folder, to look around without real data.

use std::sync::Arc;

use veyl_core::{
    pin::{self, MemoryStore},
    Color, CustomField, Entry, KdfParams, Secret, Vault, VaultDir,
};

use crate::{
    app::{Place, Screen, Then, Veyl},
    theme::ACCENTS,
    vault_view::Open,
};

type Sample = (&'static str, &'static str, &'static str, &'static str, &'static str, bool);

const PERSONAL: &[Sample] = &[
    ("Harborline Bank", "sam.rivers", "tQ7#vLm2!xRz9&Kd4pWs", "harborline.example", "money", true),
    ("Fernmail", "sam@fernmail.example", "Wc8$hTn5^bJq3*Yv6", "fernmail.example", "email", true),
    (
        "Cloudnest Storage",
        "sam@fernmail.example",
        "sunflower22",
        "cloudnest.example",
        "work",
        false,
    ),
    ("Trailpost", "samrivers", "sunflower22", "trailpost.example", "social", false),
    ("Reelhouse", "sam@fernmail.example", "nR4!pXe9@uGk2#Zm7", "reelhouse.example", "fun", true),
    ("Parcelwise", "sam.r", "Hy6&dSo1%fMw8", "parcelwise.example", "shopping", false),
    (
        "Northlight Power",
        "sam@fernmail.example",
        "Bk3^rVt7!aLc5$Qe",
        "northlight.example",
        "money",
        false,
    ),
    ("Codeharbor", "srivers-dev", "eJ9*wPz4&nUi6!Xs2@Tf", "codeharbor.example", "work", false),
    ("Maple Clinic Portal", "sam.rivers", "Gm5#yCh8^oDv1", "mapleclinic.example", "health", false),
];
const WORK: &[Sample] = &[
    ("Team Roster", "srivers", "Lp2!kNw8$zAe5^Ht", "roster.example", "admin", true),
    (
        "Invoice Desk",
        "accounts@studio.example",
        "Vd7&jQr3@mSb9#",
        "invoicedesk.example",
        "money",
        false,
    ),
];
const GAMING: &[Sample] = &[
    ("Pixelforge", "nightmoth", "Tz5$eBl9!qMj3&", "pixelforge.example", "store", true),
    ("Guildhall Chat", "nightmoth", "dragon99", "guildhall.example", "chat", false),
];

fn build() -> veyl_core::Result<(tempfile::TempDir, Place, Vault)> {
    let files = tempfile::tempdir()?;
    let dir = VaultDir::open_with_kdf(files.path(), KdfParams::MINIMUM)?;
    let store = MemoryStore::default();
    let mut first = None;
    for (n, (name, samples)) in
        [("Personal", PERSONAL), ("Work", WORK), ("Gaming", GAMING)].into_iter().enumerate()
    {
        let [r, g, b] = ACCENTS[n].1;
        let mut vault = dir.create(name, Color::new(r, g, b), &Secret::new("sample password"))?;
        for (title, user, password, url, tag, favorite) in samples {
            let mut e = Entry::try_new(*title)?;
            e.username = (*user).into();
            e.password = Secret::new(*password);
            e.url = (*url).into();
            e.tags = vec![(*tag).into()];
            e.favorite = *favorite;
            if *title == "Harborline Bank" {
                e.notes = Secret::new("Call the branch before travelling abroad.");
                e.custom_fields = vec![CustomField {
                    label: "Member number".into(),
                    value: Secret::new("0042-SAMPLE"),
                    hidden: true,
                }];
            }
            if *title == "Fernmail" {
                // RFC 4648's example key, not a real account's.
                e.totp = Secret::new("JBSWY3DPEHPK3PXP");
            }
            let id = vault.add(e)?;
            if *favorite {
                vault.mark_used(id)?;
            }
        }
        vault.save()?;
        pin::enable(&dir, &vault, &Secret::new("123456"), &store)?;
        first.get_or_insert(vault);
    }
    let place = Place { dir, root: files.path().into(), store: Arc::new(store) };
    Ok((files, place, first.expect("three were made")))
}

impl Veyl {
    pub fn start_demo(&mut self) {
        self.screen = Screen::Working("Preparing sample vaults");
        self.run(|| -> Then {
            let built = build().map(|(files, place, vault)| (files, place, Open::new(vault)));
            Box::new(move |app| match built {
                Ok((files, place, open)) => {
                    let real = std::mem::replace(&mut app.place, place);
                    let settings = std::mem::take(&mut app.settings);
                    // Keep how the window looks.
                    app.settings.zoom = settings.zoom;
                    app.settings.motion = settings.motion;
                    app.settings.private_window = settings.private_window;
                    app.home = Some((real, settings));
                    app.demo_files = Some(files);
                    app.opened(open);
                }
                Err(e) => {
                    app.go_to_start(None);
                    app.say(format!("The demo could not start: {e}"));
                }
            })
        });
    }

    pub fn leave_demo(&mut self) {
        if let Some((place, settings)) = self.home.take() {
            (self.place, self.settings) = (place, settings);
            self.demo_files = None;
            self.apply_settings();
        }
        self.lock(None);
    }
}
