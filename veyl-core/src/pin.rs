//! PIN quick unlock, tied to one device.
//!
//! A PIN alone is far too short to encrypt anything: six digits can be tried
//! in full by anyone holding the file. So the PIN is mixed with a random
//! 256-bit device secret that lives in the system keychain and never in the
//! vault folder. Copying the folder gives an attacker nothing to guess against.
//!
//! What this does not stop: malware already running as the signed-in user can
//! ask the keychain for the secret, then guess the PIN without our delays.

use std::{collections::HashMap, fs, io, sync::Mutex, time::Duration};

use serde::{Deserialize, Serialize};
use zeroize::{Zeroize, ZeroizeOnDrop, Zeroizing};

use crate::{
    crypto::{self, WrappedKey, KEY_LEN},
    format::write_atomic,
    profile::remove_if_present,
    unix_now, Error, Id, Result, Secret, Vault, VaultDir,
};

/// After this many wrong PINs in a row, the device secret is destroyed and
/// only the master password works.
pub const MAX_ATTEMPTS: u32 = 10;

const CONTEXT: &[u8] = b"veyl v1 pin";

/// Somewhere outside the vault folder that keeps small secrets.
pub trait DeviceStore: Send + Sync {
    fn get(&self, name: &str) -> Result<Option<Zeroizing<Vec<u8>>>>;
    fn set(&self, name: &str, value: &[u8]) -> Result<()>;
    /// Succeeds if there is nothing to delete.
    fn delete(&self, name: &str) -> Result<()>;
}

/// Kept in the device store. The counter lives beside the secret so that
/// restoring an old copy of the vault folder does not reset it.
#[derive(Serialize, Deserialize, Zeroize, ZeroizeOnDrop)]
struct Record {
    #[serde(with = "hex::serde")]
    secret: [u8; KEY_LEN],
    failures: u32,
    last_failure: u64,
}

#[derive(Serialize, Deserialize)]
struct PinFile {
    key_id: Id,
    wrapped: WrappedKey,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// Not set up, locked out, or the master password has changed since.
    Off,
    Ready {
        attempts_left: u32,
    },
    Wait(Duration),
}

/// Turns on PIN unlock for an open vault, replacing any earlier PIN.
pub fn enable(dir: &VaultDir, vault: &Vault, pin: &Secret, store: &dyn DeviceStore) -> Result<()> {
    let digits = pin.expose();
    if !(6..=12).contains(&digits.len()) || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return Err(Error::BadPin);
    }
    let header = vault.header();
    let record = Record { secret: crypto::random()?, failures: 0, last_failure: 0 };
    let wrapped = WrappedKey::wrap(
        vault.key(),
        digits,
        &record.secret,
        vault.kdf(),
        CONTEXT,
        &header.slot_aad(),
    )?;
    let file = PinFile { key_id: header.key_id, wrapped };
    let json = serde_json::to_vec(&file).map_err(|_| Error::PinUnavailable)?;
    save(store, header.id, &record)?;
    write_atomic(&dir.pin_path(header.id), &json).inspect_err(|_| {
        // The old PIN file no longer matches the new secret: turn PIN off.
        let _ = disable(dir, header.id, store);
    })
}

pub fn disable(dir: &VaultDir, id: Id, store: &dyn DeviceStore) -> Result<()> {
    // Try both even if one fails: either alone is enough to end PIN unlock.
    let secret = store.delete(&key_name(id));
    remove_if_present(&dir.pin_path(id))?;
    secret
}

/// For the lock screen: is there a PIN, and can it be tried now?
pub fn status(dir: &VaultDir, id: Id, store: &dyn DeviceStore) -> Result<Status> {
    let (_, vault_file) = dir.read(id)?;
    let (Some(file), Some(record)) = (load_file(dir, id)?, load(store, id)?) else {
        return Ok(Status::Off);
    };
    if file.key_id != vault_file.header.key_id || record.failures >= MAX_ATTEMPTS {
        return Ok(Status::Off);
    }
    Ok(match wait_left(&record, unix_now()) {
        Some(wait) => Status::Wait(wait),
        None => Status::Ready { attempts_left: MAX_ATTEMPTS - record.failures },
    })
}

/// Only one attempt may run at a time across the process: otherwise parallel
/// guesses could all pass the delay check before any failure is recorded.
static ATTEMPT: Mutex<()> = Mutex::new(());

pub fn unlock(dir: &VaultDir, id: Id, pin: &Secret, store: &dyn DeviceStore) -> Result<Vault> {
    unlock_at(dir, id, pin, store, unix_now)
}

fn unlock_at(
    dir: &VaultDir,
    id: Id,
    pin: &Secret,
    store: &dyn DeviceStore,
    clock: impl Fn() -> u64,
) -> Result<Vault> {
    let _one_at_a_time = ATTEMPT.lock().unwrap_or_else(|e| e.into_inner());

    let (path, vault_file) = dir.read(id)?;
    let file = load_file(dir, id)?.ok_or(Error::PinUnavailable)?;
    let mut record = load(store, id)?.ok_or(Error::PinUnavailable)?;
    if file.key_id != vault_file.header.key_id || record.failures >= MAX_ATTEMPTS {
        disable(dir, id, store)?;
        return Err(Error::PinUnavailable);
    }
    if let Some(wait) = wait_left(&record, clock()) {
        return Err(Error::PinThrottled(wait));
    }

    // Count the attempt before checking it, so killing the app mid-check
    // does not buy a free guess.
    record.failures += 1;
    record.last_failure = clock();
    save(store, id, &record)?;

    let aad = vault_file.header.slot_aad();
    match file.wrapped.unwrap(pin.expose(), &record.secret, CONTEXT, &aad)? {
        Some(key) => {
            record.failures = 0;
            record.last_failure = 0;
            save(store, id, &record)?;
            Vault::from_file(path, vault_file, key, dir.kdf())
        }
        None if record.failures >= MAX_ATTEMPTS => {
            disable(dir, id, store)?;
            Err(Error::PinUnavailable)
        }
        None => {
            // Start the wait when the answer is given, not when it was asked.
            record.last_failure = clock();
            save(store, id, &record)?;
            Err(Error::WrongPin { attempts_left: MAX_ATTEMPTS - record.failures })
        }
    }
}

/// Two free misses, then 5s, 15s, 45s, 135s, and 5 minutes from there on.
fn delay(failures: u32) -> u64 {
    match failures {
        0..=2 => 0,
        n => 5u64.saturating_mul(3u64.saturating_pow(n - 3)).min(300),
    }
}

fn wait_left(record: &Record, now: u64) -> Option<Duration> {
    let delay = delay(record.failures);
    // A clock set back counts as no time passed. One set forward does skip a
    // wait, but MAX_ATTEMPTS still holds.
    let waited = now.saturating_sub(record.last_failure);
    (waited < delay).then(|| Duration::from_secs(delay - waited))
}

fn key_name(id: Id) -> String {
    format!("pin-{id}")
}

fn load(store: &dyn DeviceStore, id: Id) -> Result<Option<Record>> {
    // An unreadable record is as good as none.
    Ok(store.get(&key_name(id))?.and_then(|bytes| serde_json::from_slice(&bytes).ok()))
}

fn save(store: &dyn DeviceStore, id: Id, record: &Record) -> Result<()> {
    let mut json = Zeroizing::new(Vec::with_capacity(256));
    serde_json::to_writer(&mut *json, record).map_err(|_| Error::PinUnavailable)?;
    store.set(&key_name(id), &json)
}

fn load_file(dir: &VaultDir, id: Id) -> Result<Option<PinFile>> {
    match fs::read(dir.pin_path(id)) {
        Ok(bytes) => Ok(serde_json::from_slice(&bytes).ok()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

/// Keeps secrets in memory only. For tests, and for running without a
/// keychain: the PIN is then forgotten when the app closes.
#[derive(Default)]
pub struct MemoryStore(Mutex<HashMap<String, Zeroizing<Vec<u8>>>>);

impl MemoryStore {
    fn map(&self) -> std::sync::MutexGuard<'_, HashMap<String, Zeroizing<Vec<u8>>>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl DeviceStore for MemoryStore {
    fn get(&self, name: &str) -> Result<Option<Zeroizing<Vec<u8>>>> {
        Ok(self.map().get(name).cloned())
    }

    fn set(&self, name: &str, value: &[u8]) -> Result<()> {
        self.map().insert(name.to_owned(), Zeroizing::new(value.to_vec()));
        Ok(())
    }

    fn delete(&self, name: &str) -> Result<()> {
        self.map().remove(name);
        Ok(())
    }
}

/// Windows Credential Manager, macOS Keychain or the Linux Secret Service.
#[cfg(feature = "os-keychain")]
#[derive(Clone, Copy, Debug, Default)]
pub struct KeychainStore;

#[cfg(feature = "os-keychain")]
impl KeychainStore {
    fn entry(name: &str) -> Result<keyring::Entry> {
        keyring::Entry::new("Veyl", name).map_err(|e| Error::Keychain(e.to_string()))
    }
}

#[cfg(feature = "os-keychain")]
impl DeviceStore for KeychainStore {
    fn get(&self, name: &str) -> Result<Option<Zeroizing<Vec<u8>>>> {
        match Self::entry(name)?.get_secret() {
            Ok(bytes) => Ok(Some(Zeroizing::new(bytes))),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(Error::Keychain(e.to_string())),
        }
    }

    fn set(&self, name: &str, value: &[u8]) -> Result<()> {
        Self::entry(name)?.set_secret(value).map_err(|e| Error::Keychain(e.to_string()))
    }

    fn delete(&self, name: &str) -> Result<()> {
        match Self::entry(name)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(Error::Keychain(e.to_string())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Color, KdfParams};

    fn setup() -> (tempfile::TempDir, VaultDir, Id, MemoryStore) {
        let tmp = tempfile::tempdir().unwrap();
        let dir = VaultDir::open_with_kdf(tmp.path(), KdfParams::MINIMUM).unwrap();
        let vault = dir.create("P", Color::new(0, 0, 0), &Secret::new("master password")).unwrap();
        let store = MemoryStore::default();
        enable(&dir, &vault, &Secret::new("493817"), &store).unwrap();
        (tmp, dir, vault.info().id, store)
    }

    #[test]
    fn delays_grow_then_the_pin_is_destroyed() {
        let (_tmp, dir, id, store) = setup();
        let bad = Secret::new("000000");
        let mut now = 1_000_000;
        for (n, wait) in [0, 0, 5, 15, 45, 135, 300, 300, 300].into_iter().enumerate() {
            let left = MAX_ATTEMPTS - n as u32 - 1;
            let e = unlock_at(&dir, id, &bad, &store, || now).unwrap_err();
            assert!(matches!(e, Error::WrongPin { attempts_left } if attempts_left == left), "{e}");
            if wait > 0 {
                // Even the right PIN has to wait, and asking early costs nothing.
                let good = Secret::new("493817");
                let e = unlock_at(&dir, id, &good, &store, || now + wait - 1).unwrap_err();
                assert!(matches!(e, Error::PinThrottled(d) if d.as_secs() == 1), "{e}");
                // Setting the clock back does not help.
                let e = unlock_at(&dir, id, &good, &store, || 5).unwrap_err();
                assert!(matches!(e, Error::PinThrottled(d) if d.as_secs() == wait), "{e}");
            }
            now += wait;
        }
        assert!(matches!(unlock_at(&dir, id, &bad, &store, || now), Err(Error::PinUnavailable)));
        assert!(store.map().is_empty(), "the device secret is gone");
        assert_eq!(status(&dir, id, &store).unwrap(), Status::Off);
        dir.unlock(id, &Secret::new("master password")).unwrap();
    }

    #[test]
    fn a_right_pin_resets_the_count() {
        let (_tmp, dir, id, store) = setup();
        for _ in 0..2 {
            unlock(&dir, id, &Secret::new("111111"), &store).unwrap_err();
        }
        assert_eq!(status(&dir, id, &store).unwrap(), Status::Ready { attempts_left: 8 });
        unlock(&dir, id, &Secret::new("493817"), &store).unwrap();
        assert_eq!(status(&dir, id, &store).unwrap(), Status::Ready { attempts_left: 10 });
    }

    #[test]
    fn an_attempt_is_counted_before_it_is_checked() {
        struct DiesAfterCounting(MemoryStore, Mutex<u32>);
        impl DeviceStore for DiesAfterCounting {
            fn get(&self, n: &str) -> Result<Option<Zeroizing<Vec<u8>>>> {
                self.0.get(n)
            }
            fn set(&self, n: &str, v: &[u8]) -> Result<()> {
                let mut calls = self.1.lock().unwrap();
                *calls += 1;
                if *calls > 1 {
                    Err(Error::Keychain("crash".into()))
                } else {
                    self.0.set(n, v)
                }
            }
            fn delete(&self, n: &str) -> Result<()> {
                self.0.delete(n)
            }
        }
        let (_tmp, dir, id, store) = setup();
        let store = DiesAfterCounting(store, Mutex::new(0));
        unlock(&dir, id, &Secret::new("111111"), &store).unwrap_err();
        assert_eq!(status(&dir, id, &store).unwrap(), Status::Ready { attempts_left: 9 });
    }
}
