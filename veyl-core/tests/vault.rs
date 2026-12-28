use std::{fs, path::PathBuf};

use veyl_core::{
    pin::{self, MemoryStore, Status},
    Color, CustomField, Entry, Error, Id, KdfParams, RecoveryCode, Secret, Vault, VaultDir,
};

const CYAN: Color = Color::new(0x4f, 0xd8, 0xff);

struct Fixture {
    tmp: tempfile::TempDir,
    dir: VaultDir,
}

impl Fixture {
    fn new() -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let dir = VaultDir::open_with_kdf(tmp.path(), KdfParams::MINIMUM).unwrap();
        Self { tmp, dir }
    }

    fn vault(&self, name: &str) -> Vault {
        let mut vault = self.dir.create(name, CYAN, &master()).unwrap();
        vault.add(sample()).unwrap();
        vault.save().unwrap();
        vault
    }

    fn file(&self, id: Id) -> PathBuf {
        self.tmp.path().join(format!("{id}.veyl"))
    }
}

fn master() -> Secret {
    Secret::new("correct horse battery")
}

fn sample() -> Entry {
    let mut e = Entry::new("Harborline Bank");
    e.username = "sam.rivers".into();
    e.password = Secret::new("tQ7#vLm2!xRz9&Kd4pWs \"é\\");
    e.url = "harborline.example".into();
    e.notes = Secret::new("Call the branch\nbefore travelling.");
    e.tags = vec!["money".into()];
    e.custom_fields = vec![CustomField {
        label: "Member no.".into(),
        value: Secret::new("0042-SAMPLE"),
        hidden: true,
    }];
    e
}

#[test]
fn entries_survive_locking_and_unlocking() {
    let f = Fixture::new();
    let vault = f.vault("Personal");
    let (id, before) = (vault.info().id, vault.entries().to_vec());
    drop(vault);
    assert!(f.dir.unlock(id, &master()).unwrap().entries() == before);
}

#[test]
fn create_edit_search_remove() {
    let f = Fixture::new();
    let mut vault = f.vault("Personal");
    let id = vault.entries()[0].id();
    assert!(matches!(vault.add(vault.entries()[0].clone()), Err(Error::DuplicateEntry)));

    vault.update(id, |e| e.title = "Harbor Bank".into()).unwrap();
    vault.mark_used(id).unwrap();
    assert!(vault.is_dirty());
    vault.save().unwrap();

    let mut vault = f.dir.unlock(vault.info().id, &master()).unwrap();
    assert_eq!(vault.get(id).unwrap().title, "Harbor Bank");
    assert!(vault.get(id).unwrap().last_used_at().is_some());
    for (query, hits) in [("HARBOR", 1), ("rivers", 1), ("money", 1), ("tQ7#", 0), ("branch", 0)] {
        assert_eq!(vault.search(query).count(), hits, "{query}");
    }

    vault.remove(id).unwrap();
    vault.save().unwrap();
    assert!(f.dir.unlock(vault.info().id, &master()).unwrap().entries().is_empty());
    assert!(matches!(vault.remove(id), Err(Error::EntryNotFound)));
}

#[test]
fn a_wrong_password_is_refused() {
    let f = Fixture::new();
    let id = f.vault("Personal").info().id;
    for bad in ["", "correct horse batterY", "correct horse battery "] {
        assert!(matches!(f.dir.unlock(id, &Secret::new(bad)), Err(Error::WrongPassword)));
    }
    assert!(matches!(
        f.dir.create("X", CYAN, &Secret::new("too short")),
        Err(Error::PasswordTooShort(10))
    ));
}

#[test]
fn nothing_private_is_readable_on_disk_or_in_debug_output() {
    let f = Fixture::new();
    let vault = f.vault("Personal");
    let raw = fs::read(f.file(vault.info().id)).unwrap();
    let debug = format!("{vault:?} {:?} {:?}", vault.entries(), vault.entries()[0].custom_fields);
    for private in
        ["Harborline", "sam.rivers", "tQ7#", "harborline.example", "Call the", "money", "0042"]
    {
        assert!(!raw.windows(private.len()).any(|w| w == private.as_bytes()), "{private}");
        assert!(!debug.contains(private), "{private}");
    }
}

#[test]
fn file_size_does_not_reveal_an_added_entry() {
    let f = Fixture::new();
    let mut vault = f.vault("Personal");
    let path = f.file(vault.info().id);
    let before = fs::metadata(&path).unwrap().len();
    vault.add(sample()).unwrap();
    vault.save().unwrap();
    assert_eq!(fs::metadata(&path).unwrap().len(), before);
}

/// Flips a bit in each byte of the header and in a spread of body bytes.
#[test]
fn every_altered_byte_is_caught() {
    let f = Fixture::new();
    let id = f.vault("Personal").info().id;
    let path = f.file(id);
    let good = fs::read(&path).unwrap();
    let header_end = 16 + u32::from_le_bytes(good[12..16].try_into().unwrap()) as usize;
    let spots = (0..header_end + 24)
        .chain((header_end + 24..good.len()).step_by(97))
        .chain([good.len() - 1]);
    for at in spots {
        let mut bad = good.clone();
        bad[at] ^= 1;
        fs::write(&path, &bad).unwrap();
        assert!(f.dir.unlock(id, &master()).is_err(), "byte {at} was altered unnoticed");
    }
    fs::write(&path, &good).unwrap();
    f.dir.unlock(id, &master()).unwrap();
}

#[test]
fn a_renamed_header_is_caught_and_cut_files_never_panic() {
    let f = Fixture::new();
    let id = f.vault("Personal").info().id;
    let path = f.file(id);
    let good = fs::read(&path).unwrap();

    let at = good.windows(8).position(|w| w == b"Personal").unwrap();
    let mut bad = good.clone();
    bad[at..at + 8].copy_from_slice(b"Business");
    fs::write(&path, &bad).unwrap();
    assert!(matches!(f.dir.unlock(id, &master()), Err(Error::Damaged(_))));

    for len in (0..good.len()).step_by(61) {
        fs::write(&path, &good[..len]).unwrap();
        assert!(f.dir.unlock(id, &master()).is_err());
    }
    let mut future = good;
    future[8] = 2;
    fs::write(&path, &future).unwrap();
    assert!(matches!(f.dir.unlock(id, &master()), Err(Error::UnsupportedVersion(2))));
}

#[test]
fn profiles_are_isolated() {
    let f = Fixture::new();
    let personal = f.vault("Personal").info();
    let work_pw = Secret::new("another long password");
    let work = f.dir.create("Work", Color::new(1, 2, 3), &work_pw).unwrap().info();

    let list = f.dir.list().unwrap();
    assert_eq!(list.profiles.len(), 2);
    assert!(list.damaged.is_empty());
    assert!(list.profiles.contains(&personal) && list.profiles.contains(&work));
    assert!(matches!(f.dir.unlock(work.id, &master()), Err(Error::WrongPassword)));

    // One profile's file under the other's name is reported, not opened silently.
    fs::copy(f.file(personal.id), f.file(work.id)).unwrap();
    let list = f.dir.list().unwrap();
    assert_eq!((list.profiles.len(), list.damaged.len()), (1, 1));

    f.dir.delete(personal.id, &MemoryStore::default()).unwrap();
    assert!(matches!(f.dir.unlock(personal.id, &master()), Err(Error::ProfileNotFound)));
}

#[test]
fn renaming_a_profile() {
    let f = Fixture::new();
    let mut vault = f.vault("Personal");
    for bad in ["", "   ", "a\nb", &"x".repeat(65)] {
        assert!(matches!(vault.rename(bad), Err(Error::BadProfileName)));
    }
    vault.rename("  Privé 🔑 ").unwrap();
    vault.set_color(Color::new(9, 9, 9));
    vault.save().unwrap();
    let info = f.dir.unlock(vault.info().id, &master()).unwrap().info();
    assert_eq!((info.name.as_str(), info.color), ("Privé 🔑", Color::new(9, 9, 9)));
}

#[test]
fn two_open_copies_cannot_overwrite_each_other() {
    let f = Fixture::new();
    let mut a = f.vault("Personal");
    let mut b = f.dir.unlock(a.info().id, &master()).unwrap();
    a.add(Entry::new("From A")).unwrap();
    a.save().unwrap();
    b.add(Entry::new("From B")).unwrap();
    assert!(matches!(b.save(), Err(Error::Conflict)));
    assert!(matches!(b.change_password(&Secret::new("brand new password")), Err(Error::Conflict)));
    assert!(b.is_dirty(), "the unsaved change is still there");
    assert_eq!(f.dir.unlock(a.info().id, &master()).unwrap().search("From A").count(), 1);
}

#[cfg(unix)]
#[test]
fn a_failed_save_keeps_the_old_file_and_the_change() {
    let f = Fixture::new();
    let mut vault = f.vault("Personal");
    let path = f.file(vault.info().id);
    let moved = f.tmp.path().join("elsewhere");
    fs::rename(&path, &moved).unwrap();
    vault.add(Entry::new("New")).unwrap();
    assert!(vault.save().is_err());
    assert!(vault.create_recovery_code().is_err());
    assert!(!vault.has_recovery_code());
    assert!(vault.is_dirty());
    fs::rename(&moved, &path).unwrap();
    vault.save().unwrap();
    assert_eq!(f.dir.unlock(vault.info().id, &master()).unwrap().entries().len(), 2);
}

#[cfg(unix)]
#[test]
fn files_are_private_to_the_user() {
    use std::os::unix::fs::PermissionsExt;
    let f = Fixture::new();
    let vault = f.vault("Personal");
    pin::enable(&f.dir, &vault, &Secret::new("123456"), &MemoryStore::default()).unwrap();
    for item in fs::read_dir(f.tmp.path()).unwrap() {
        assert_eq!(item.unwrap().metadata().unwrap().permissions().mode() & 0o077, 0);
    }
}

#[test]
fn changing_the_password_locks_out_the_old_one_for_good() {
    let f = Fixture::new();
    let mut vault = f.vault("Personal");
    let id = vault.info().id;
    let store = MemoryStore::default();
    let pin = Secret::new("493817");
    pin::enable(&f.dir, &vault, &pin, &store).unwrap();
    let old_code = vault.create_recovery_code().unwrap();
    let old_file = fs::read(f.file(id)).unwrap();

    let new_pw = Secret::new("a different password");
    let new_code = vault.change_password(&new_pw).unwrap().expect("a replacement code");
    assert!(matches!(f.dir.unlock(id, &master()), Err(Error::WrongPassword)));
    assert!(matches!(f.dir.unlock_with_recovery(id, &old_code), Err(Error::WrongRecoveryCode)));
    assert_eq!(pin::status(&f.dir, id, &store).unwrap(), Status::Off);
    assert!(matches!(pin::unlock(&f.dir, id, &pin, &store), Err(Error::PinUnavailable)));
    f.dir.unlock(id, &new_pw).unwrap();
    f.dir.unlock_with_recovery(id, &new_code).unwrap();

    // Old header (old password still works on it) glued onto the new body.
    let new_file = fs::read(f.file(id)).unwrap();
    let split = |b: &[u8]| 16 + u32::from_le_bytes(b[12..16].try_into().unwrap()) as usize;
    let mut franken = old_file[..split(&old_file)].to_vec();
    franken.extend_from_slice(&new_file[split(&new_file)..]);
    fs::write(f.file(id), franken).unwrap();
    assert!(matches!(f.dir.unlock(id, &master()), Err(Error::Damaged(_))));
}

#[test]
fn recovery_code_opens_the_vault_and_sets_a_new_password() {
    let f = Fixture::new();
    let mut vault = f.vault("Personal");
    let id = vault.info().id;
    let any = RecoveryCode::parse(&"A".repeat(32)).unwrap();
    assert!(matches!(f.dir.unlock_with_recovery(id, &any), Err(Error::NoRecoveryCode)));

    let shown = vault.create_recovery_code().unwrap().display();
    assert!(matches!(f.dir.unlock_with_recovery(id, &any), Err(Error::WrongRecoveryCode)));
    let typed = RecoveryCode::parse(&shown.expose().to_lowercase()).unwrap();
    let mut vault = f.dir.unlock_with_recovery(id, &typed).unwrap();
    assert_eq!(vault.entries().len(), 1);
    let new_pw = Secret::new("remember this one");
    let _new_code = vault.change_password(&new_pw).unwrap();
    f.dir.unlock(id, &new_pw).unwrap().remove_recovery_code().unwrap();
    assert!(!f.dir.list().unwrap().profiles[0].has_recovery_code);
}

#[test]
fn pin_works_here_and_is_useless_elsewhere() {
    let f = Fixture::new();
    let vault = f.vault("Personal");
    let id = vault.info().id;
    let store = MemoryStore::default();
    assert_eq!(pin::status(&f.dir, id, &store).unwrap(), Status::Off);
    for bad in ["12345", "1234567890123", "12345a", "१२३४५६"] {
        assert!(matches!(
            pin::enable(&f.dir, &vault, &Secret::new(bad), &store),
            Err(Error::BadPin)
        ));
    }
    let pin = Secret::new("493817");
    pin::enable(&f.dir, &vault, &pin, &store).unwrap();
    assert_eq!(pin::unlock(&f.dir, id, &pin, &store).unwrap().entries().len(), 1);

    // A thief with the whole folder and even the right PIN, on another device.
    let thief = MemoryStore::default();
    assert!(matches!(pin::unlock(&f.dir, id, &pin, &thief), Err(Error::PinUnavailable)));

    pin::disable(&f.dir, id, &store).unwrap();
    assert!(matches!(pin::unlock(&f.dir, id, &pin, &store), Err(Error::PinUnavailable)));
}

#[test]
fn parallel_pin_guesses_do_not_beat_the_limit() {
    let f = Fixture::new();
    let vault = f.vault("Personal");
    let id = vault.info().id;
    let store = MemoryStore::default();
    pin::enable(&f.dir, &vault, &Secret::new("493817"), &store).unwrap();
    let checked = std::thread::scope(|s| {
        let tries: Vec<_> = (0..12)
            .map(|n| {
                let (dir, store) = (&f.dir, &store);
                s.spawn(move || pin::unlock(dir, id, &Secret::new(format!("{n:06}")), store))
            })
            .collect();
        tries
            .into_iter()
            .map(|t| t.join().unwrap())
            .filter(|r| matches!(r, Err(Error::WrongPin { .. })))
            .count()
    });
    assert_eq!(checked, 3, "the third miss starts the delay");
}

#[test]
fn a_thousand_entries() {
    let f = Fixture::new();
    let mut vault = f.dir.create("Big", CYAN, &master()).unwrap();
    for n in 0..1000 {
        let mut e = Entry::new(format!("Site {n}"));
        e.password = Secret::new(format!("password number {n}"));
        vault.add(e).unwrap();
    }
    vault.save().unwrap();
    assert_eq!(f.dir.unlock(vault.info().id, &master()).unwrap().entries().len(), 1000);
}

/// Uses the real system keychain, so it only runs when asked:
/// `cargo test -- --ignored`
#[cfg(feature = "os-keychain")]
#[test]
#[ignore]
fn pin_works_with_the_system_keychain() {
    let f = Fixture::new();
    let vault = f.vault("Keychain");
    let id = vault.info().id;
    let (store, code) = (pin::KeychainStore, Secret::new("493817"));
    pin::enable(&f.dir, &vault, &code, &store).unwrap();
    assert!(matches!(
        pin::unlock(&f.dir, id, &Secret::new("000000"), &store),
        Err(Error::WrongPin { attempts_left: 9 })
    ));
    assert_eq!(pin::status(&f.dir, id, &store).unwrap(), Status::Ready { attempts_left: 9 });
    pin::unlock(&f.dir, id, &code, &store).unwrap();
    f.dir.delete(id, &store).unwrap();
    pin::disable(&f.dir, id, &store).unwrap();
}

#[test]
fn replaced_passwords_are_kept() {
    let f = Fixture::new();
    let mut vault = f.vault("Personal");
    let id = vault.entries()[0].id();
    let first = vault.entries()[0].password.clone();
    let set = |v: &mut Vault, p: &str| v.update(id, |e| e.password = Secret::new(p)).unwrap();

    vault.update(id, |e| e.title = "Renamed".into()).unwrap();
    assert!(vault.get(id).unwrap().previous_passwords().is_empty());
    for n in 0..7 {
        set(&mut vault, &format!("password {n}"));
    }
    vault.save().unwrap();
    let mut vault = f.dir.unlock(vault.info().id, &master()).unwrap();
    let old = |v: &Vault| -> Vec<String> {
        let list = v.get(id).unwrap().previous_passwords();
        list.iter().map(|o| o.password.expose().to_owned()).collect()
    };
    assert_eq!(old(&vault), ["password 5", "password 4", "password 3", "password 2", "password 1"]);
    assert!(!old(&vault).contains(&first.expose().to_owned()), "only the last five are kept");

    set(&mut vault, "password 5");
    assert_eq!(old(&vault), ["password 6", "password 4", "password 3", "password 2", "password 1"]);
}

/// Files can arrive damaged or hostile. Whatever the bytes, opening one must
/// end in an error: never a crash, a hang or a huge allocation.
#[test]
fn random_damage_never_panics() {
    let f = Fixture::new();
    let id = f.vault("Personal").info().id;
    let good = fs::read(f.file(id)).unwrap();
    // A small fixed generator, so that a failure can be repeated.
    let mut x = 0x9E37_79B9_7F4A_7C15u64;
    let mut next = move |n: usize| {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        (x % n as u64) as usize
    };
    for _ in 0..4000 {
        let mut bad = good.clone();
        for _ in 0..=next(6) {
            let at = if next(4) > 0 { next(700.min(bad.len())) } else { next(bad.len()) };
            match next(4) {
                0 => bad[at] = next(256) as u8,
                1 => bad.truncate(at.max(1)),
                2 => drop(bad.drain(at..(at + next(40)).min(bad.len()))),
                _ => bad.insert(at, b"0{}[],\"\\9"[next(9)]),
            }
            if bad.is_empty() {
                bad.push(0);
            }
        }
        fs::write(f.file(id), &bad).unwrap();
        // Listing parses everything that is readable without a password.
        f.dir.list().unwrap();
    }
}

#[test]
fn deleted_entries_wait_in_the_trash() {
    let (_tmp, dir) = folder_only();
    let mut vault = dir.create("Personal", CYAN, &master()).unwrap();
    let id = vault.add(Entry::new("Fernmail")).unwrap();
    let other = vault.add(Entry::new("Harborline")).unwrap();
    vault.remove(id).unwrap();
    vault.save().unwrap();
    let profile = vault.info().id;
    drop(vault);

    let mut vault = dir.unlock(profile, &master()).unwrap();
    assert_eq!(vault.entries().len(), 1);
    assert_eq!(vault.trash()[0].entry.title, "Fernmail");
    vault.restore_entry(id).unwrap();
    assert!(vault.get(id).is_some() && vault.trash().is_empty());
    assert!(matches!(vault.restore_entry(id), Err(Error::EntryNotFound)));

    vault.remove(other).unwrap();
    vault.empty_trash();
    vault.save().unwrap();
    drop(vault);
    let vault = dir.unlock(profile, &master()).unwrap();
    assert!(vault.trash().is_empty() && vault.get(other).is_none());
}

#[test]
fn a_backup_brings_back_what_was_lost() {
    let (tmp, dir) = folder_only();
    let usb = tmp.path().join("usb");
    let mut vault = dir.create("Personal", CYAN, &master()).unwrap();
    let id = vault.info().id;
    vault.add(Entry::new("Fernmail")).unwrap();
    vault.save().unwrap();
    for folder in [&dir.backup_folder(), &usb] {
        dir.back_up_if_due(id, folder).unwrap();
        dir.back_up_if_due(id, folder).unwrap();
        assert_eq!(dir.backups(id, folder).len(), 1, "one a day");
    }
    // Backups are not mistaken for profiles.
    assert_eq!(dir.list().unwrap().profiles.len(), 1);
    assert!(dir.list().unwrap().damaged.is_empty());

    // Everything goes, then the computer.
    let e = vault.entries()[0].id();
    vault.remove(e).unwrap();
    vault.empty_trash();
    vault.save().unwrap();
    drop(vault);
    let copy = dir.backups(id, &usb)[0].path.clone();
    assert!(matches!(dir.restore(&copy, &Secret::new("not the one")), Err(Error::WrongPassword)));
    assert!(dir.unlock(id, &master()).unwrap().entries().is_empty(), "untouched after a miss");

    std::thread::sleep(std::time::Duration::from_millis(1100));
    let back = dir.restore(&copy, &master()).unwrap();
    assert_eq!(back.entries()[0].title, "Fernmail");
    assert_eq!(dir.backups(id, &dir.backup_folder()).len(), 2, "what it replaced was kept");
    drop(back);

    let store = MemoryStore::default();
    dir.delete(id, &store).unwrap();
    assert!(dir.backups(id, &dir.backup_folder()).is_empty());
    let mut back = dir.restore(&copy, &master()).unwrap();
    assert_eq!(back.info().name, "Personal");
    back.add(Entry::new("New")).unwrap();
    back.save().unwrap();
}

#[test]
fn a_damaged_vault_is_never_backed_up() {
    let (_tmp, dir) = folder_only();
    let id = dir.create("Personal", CYAN, &master()).unwrap().info().id;
    dir.back_up(id, &dir.backup_folder()).unwrap();
    let good = std::fs::read(&dir.backups(id, &dir.backup_folder())[0].path).unwrap();
    let file = dir.list().unwrap().profiles[0].id;
    let path = dir.backup_folder().parent().unwrap().join(format!("{file}.veyl"));
    std::fs::write(&path, b"gone").unwrap();
    assert!(dir.back_up(id, &dir.backup_folder()).is_err());
    let left = dir.backups(id, &dir.backup_folder());
    assert_eq!(std::fs::read(&left[0].path).unwrap(), good);
}

#[test]
fn allowed_browsers_live_inside_the_vault() {
    let (_tmp, dir) = folder_only();
    let mut vault = dir.create("Personal", CYAN, &master()).unwrap();
    vault.allow_browser("/opt/browser");
    vault.allow_browser("/opt/browser");
    vault.save().unwrap();
    let id = vault.info().id;
    drop(vault);
    let mut vault = dir.unlock(id, &master()).unwrap();
    assert_eq!(vault.browsers(), ["/opt/browser"]);
    vault.forget_browsers();
    assert!(vault.browsers().is_empty() && vault.is_dirty());
}

mod hello {
    use super::*;
    use std::{collections::HashMap, sync::Mutex};
    use veyl_core::hello::{self, Signer};
    use zeroize::Zeroizing;

    /// Like the real one: the same key and challenge give the same answer.
    #[derive(Default)]
    struct Fake(Mutex<(HashMap<String, u8>, bool)>);

    impl Signer for Fake {
        fn create(&self, name: &str) -> veyl_core::Result<()> {
            let mut me = self.0.lock().unwrap();
            let fresh = me.0.len() as u8 + 1;
            me.0.entry(name.into()).and_modify(|k| *k = k.wrapping_add(7)).or_insert(fresh);
            Ok(())
        }
        fn sign(&self, name: &str, challenge: &[u8]) -> veyl_core::Result<Zeroizing<Vec<u8>>> {
            let me = self.0.lock().unwrap();
            let key = me.0.get(name).filter(|_| !me.1).ok_or(Error::HelloFailed)?;
            Ok(Zeroizing::new(challenge.iter().map(|b| b ^ key).collect()))
        }
        fn delete(&self, name: &str) -> veyl_core::Result<()> {
            self.0.lock().unwrap().0.remove(name);
            Ok(())
        }
    }

    #[test]
    fn opens_only_with_the_right_key() {
        let (_tmp, dir) = folder_only();
        let signer = Fake::default();
        let mut vault = dir.create("Personal", CYAN, &master()).unwrap();
        let id = vault.info().id;
        assert!(!hello::is_on(&dir, id));
        hello::enable(&dir, &vault, &signer).unwrap();
        assert!(hello::is_on(&dir, id));
        assert_eq!(hello::unlock(&dir, id, &signer).unwrap().info().id, id);

        signer.0.lock().unwrap().1 = true;
        assert!(matches!(hello::unlock(&dir, id, &signer), Err(Error::HelloFailed)), "refused");
        signer.0.lock().unwrap().1 = false;
        signer.create(&format!("Veyl {id}")).unwrap();
        assert!(matches!(hello::unlock(&dir, id, &signer), Err(Error::HelloFailed)), "other key");

        hello::enable(&dir, &vault, &signer).unwrap();
        let _ = vault.change_password(&Secret::new("a different password")).unwrap();
        assert!(!hello::is_on(&dir, id), "a new master password turns it off");
        assert!(hello::unlock(&dir, id, &signer).is_err());

        hello::enable(&dir, &vault, &signer).unwrap();
        hello::disable(&dir, id, &signer).unwrap();
        assert!(!hello::is_on(&dir, id));
    }
}

fn folder_only() -> (tempfile::TempDir, VaultDir) {
    let f = Fixture::new();
    (f.tmp, f.dir)
}
