//! Vaults written by earlier versions of Veyl must always open.
//!
//! `tests/old-vaults/<version>/` holds a vault made by that release, with
//! sample entries only, and its recovery code. They were written with the
//! lowest Argon2 costs a vault may ask for, so the tests stay fast. Add a
//! folder for each release that changes what a vault holds, and never edit
//! an old one.

use std::path::{Path, PathBuf};

use veyl_core::{Entry, KdfParams, RecoveryCode, Secret, Vault, VaultDir};

/// The master password of every sample vault.
const PASSWORD: &str = "sample master password";

const VERSIONS: [&str; 3] = ["0.5", "0.6", "0.7"];

fn folder(version: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/old-vaults").join(version)
}

/// A copy of the old vault in a folder of its own, so tests may change it.
fn copy_of(version: &str) -> (tempfile::TempDir, VaultDir) {
    let tmp = tempfile::tempdir().unwrap();
    for item in std::fs::read_dir(folder(version)).unwrap() {
        let path = item.unwrap().path();
        if path.extension().is_some_and(|e| e == "veyl") {
            std::fs::copy(&path, tmp.path().join(path.file_name().unwrap())).unwrap();
        }
    }
    let dir = VaultDir::open_with_kdf(tmp.path(), KdfParams::MINIMUM).unwrap();
    (tmp, dir)
}

fn open(dir: &VaultDir) -> Vault {
    let listing = dir.list().unwrap();
    assert!(listing.damaged.is_empty(), "{:?}", listing.damaged);
    assert_eq!(listing.profiles.len(), 1);
    let info = &listing.profiles[0];
    assert_eq!(info.name, "Sample");
    assert!(info.has_recovery_code);
    dir.unlock(info.id, &Secret::new(PASSWORD)).unwrap()
}

fn by_title<'a>(vault: &'a Vault, title: &str) -> &'a Entry {
    vault.entries().iter().find(|e| e.title == title).unwrap_or_else(|| panic!("no {title}"))
}

/// What every sample vault holds, whichever version wrote it.
fn check_contents(vault: &Vault) {
    assert_eq!(vault.entries().len(), 2);

    let bank = by_title(vault, "Harborline Bank");
    assert_eq!(bank.username, "sam.rivers");
    assert_eq!(bank.password.expose(), "tQ7#vLm2!xRz9&Kd4pWs \"é\\");
    assert_eq!(bank.url, "harborline.example");
    assert_eq!(bank.notes.expose(), "Call the branch\nbefore travelling.");
    assert_eq!(bank.tags, ["money"]);
    assert!(bank.favorite);
    assert_eq!(bank.custom_fields.len(), 1);
    assert_eq!(bank.custom_fields[0].label, "Member no.");
    assert_eq!(bank.custom_fields[0].value.expose(), "0042-SAMPLE");
    assert!(bank.custom_fields[0].hidden);
    assert!(bank.totp.is_empty(), "no vault before 0.8 had 2FA keys");
    let old = bank.previous_passwords();
    assert_eq!(old.len(), 1);
    assert_eq!(old[0].password.expose(), "first-SAMPLE-pass");

    let mail = by_title(vault, "Fernmail");
    assert_eq!(mail.username, "sam@fernmail.example");
    assert_eq!(mail.password.expose(), "correct horse battery staple");
    assert_eq!(mail.url, "https://fernmail.example/login");
}

#[test]
fn old_vaults_open_with_their_password() {
    for version in VERSIONS {
        let (_tmp, dir) = copy_of(version);
        check_contents(&open(&dir));
    }
}

#[test]
fn old_vaults_open_with_their_recovery_code() {
    for version in VERSIONS {
        let (_tmp, dir) = copy_of(version);
        let id = dir.list().unwrap().profiles[0].id;
        let code = std::fs::read_to_string(folder(version).join("recovery.txt")).unwrap();
        let code = RecoveryCode::parse(code.trim()).unwrap();
        check_contents(&dir.unlock_with_recovery(id, &code).unwrap());
    }
}

#[test]
fn a_wrong_password_is_still_refused() {
    for version in VERSIONS {
        let (_tmp, dir) = copy_of(version);
        let id = dir.list().unwrap().profiles[0].id;
        assert!(dir.unlock(id, &Secret::new("not the sample password")).is_err());
    }
}

#[test]
fn old_vaults_keep_everything_once_saved_by_this_version() {
    for version in VERSIONS {
        let (_tmp, dir) = copy_of(version);
        let mut vault = open(&dir);
        let id = vault.info().id;
        let fern = by_title(&vault, "Fernmail").id();
        vault.update(fern, |e| e.tags.push("mail".into())).unwrap();
        vault.save().unwrap();
        drop(vault);

        let vault = dir.unlock(id, &Secret::new(PASSWORD)).unwrap();
        check_contents(&vault);
        assert_eq!(by_title(&vault, "Fernmail").tags, ["mail"]);
    }
}

#[test]
fn what_0_7_added_is_kept() {
    let (_tmp, dir) = copy_of("0.7");
    let vault = open(&dir);
    // Deleted on the day the sample was made, so it may since have left the
    // 30-day trash: only check it when it is still due to be there.
    if let Some(gone) = vault.trash().first() {
        assert_eq!(gone.entry.title, "Old forum");
    }
    assert_eq!(vault.browsers(), [r"C:\Program Files\Google\Chrome\Application\chrome.exe"]);
}
