//! Core of the Veyl password manager: encrypted vault files, profiles,
//! entries, and device-bound PIN unlock. No UI and no network code.
//!
//! ```no_run
//! use veyl_core::{Color, Entry, Secret, VaultDir};
//!
//! # fn main() -> veyl_core::Result<()> {
//! let dir = VaultDir::open("/path/to/veyl")?;
//! let password = Secret::new("a long master password");
//! let mut vault = dir.create("Personal", Color::new(0x4f, 0xd8, 0xff), &password)?;
//!
//! let mut entry = Entry::new("Fernmail");
//! entry.username = "sam@fernmail.example".into();
//! entry.password = Secret::new("correct horse battery staple");
//! vault.add(entry)?;
//! vault.save()?; // changes reach the disk only here
//! # Ok(())
//! # }
//! ```
//!
//! Dropping a [`Vault`] locks it: its key and entries are wiped from memory.
#![forbid(unsafe_code)]

mod backup;
pub mod breach;
mod crypto;
mod entry;
mod error;
mod format;
mod generator;
mod health;
pub mod hello;
mod id;
pub mod pin;
mod profile;
mod recovery;
mod secret;
mod site;
pub mod totp;
pub mod transfer;
mod vault;

pub use backup::Backup;
pub use crypto::KdfParams;
pub use entry::{CustomField, Deleted, Entry, OldPassword};
pub use error::{Error, Result};
pub use format::Color;
pub use generator::{PassphraseRules, PasswordRules};
pub use health::{strength, Health, Strength};
pub use id::Id;
pub use profile::{Listing, ProfileInfo, VaultDir};
pub use recovery::RecoveryCode;
pub use secret::Secret;
pub use site::{site_matches, site_of};
pub use vault::{Vault, MIN_PASSWORD_CHARS, TRASH_DAYS};

pub(crate) fn unix_now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Reads any bytes as a vault, both sealed and as if already decrypted, and as
/// a file to import.
#[cfg(feature = "fuzzing")]
pub fn fuzz_read(bytes: &[u8]) {
    let _ = format::VaultFile::parse(bytes);
    let _ = serde_json::from_slice::<format::Body>(bytes);
    transfer::fuzz(bytes);
}
