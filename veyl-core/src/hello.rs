//! Unlocking with Windows Hello: face, fingerprint or the Windows PIN.
//!
//! Hello keeps a private key, in the computer's security chip where there is
//! one, and signs with it only after the person has shown who they are. The
//! signature of a fixed random challenge is always the same, and nobody else
//! can make it, so it serves as the key that wraps the vault key.
//!
//! Unlike the PIN, there is nothing here that another program could guess in
//! silence: each try shows Windows' own prompt.

use std::{fs, io};

use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use crate::{
    crypto::{self, WrappedKey},
    format::write_atomic,
    profile::remove_if_present,
    Error, Id, KdfParams, Result, Vault, VaultDir,
};

const CONTEXT: &[u8] = b"veyl v1 hello";

/// Something that signs for a person after checking that it is them.
pub trait Signer: Send + Sync {
    /// Makes a new key called `name`, replacing any earlier one.
    fn create(&self, name: &str) -> Result<()>;
    /// Signs with it. The same input has to give the same signature.
    fn sign(&self, name: &str, challenge: &[u8]) -> Result<Zeroizing<Vec<u8>>>;
    fn delete(&self, name: &str) -> Result<()>;
}

#[derive(Serialize, Deserialize)]
struct HelloFile {
    key_id: Id,
    #[serde(with = "hex::serde")]
    challenge: [u8; 32],
    wrapped: WrappedKey,
}

/// Turns it on for an open vault. Shows the prompt.
pub fn enable(dir: &VaultDir, vault: &Vault, signer: &dyn Signer) -> Result<()> {
    let header = vault.header();
    let name = key_name(header.id);
    let challenge = crypto::random()?;
    signer.create(&name)?;
    let answer = as_text(&signer.sign(&name, &challenge)?);
    // The answer is far beyond guessing, so stretching it adds nothing.
    let cheap = KdfParams::MINIMUM;
    let wrapped = WrappedKey::wrap(vault.key(), &answer, b"", cheap, CONTEXT, &header.slot_aad())?;
    let file = HelloFile { key_id: header.key_id, challenge, wrapped };
    let json = serde_json::to_vec(&file).map_err(|_| Error::HelloFailed)?;
    write_atomic(&dir.hello_path(header.id), &json)
}

pub fn disable(dir: &VaultDir, id: Id, signer: &dyn Signer) -> Result<()> {
    // The file is what matters: without it the key opens nothing.
    remove_if_present(&dir.hello_path(id))?;
    signer.delete(&key_name(id))
}

/// Whether it is set up and still fits the vault.
pub fn is_on(dir: &VaultDir, id: Id) -> bool {
    let current = dir.read(id).map(|(_, vault)| vault.header.key_id);
    matches!((load(dir, id), current), (Ok(Some(file)), Ok(now)) if file.key_id == now)
}

/// Shows the prompt, then opens the vault.
pub fn unlock(dir: &VaultDir, id: Id, signer: &dyn Signer) -> Result<Vault> {
    let (path, vault_file) = dir.read(id)?;
    let file = load(dir, id)?.ok_or(Error::HelloFailed)?;
    if file.key_id != vault_file.header.key_id {
        return Err(Error::HelloFailed);
    }
    let answer = as_text(&signer.sign(&key_name(id), &file.challenge)?);
    let key = file
        .wrapped
        .unwrap(&answer, b"", CONTEXT, &vault_file.header.slot_aad())?
        .ok_or(Error::HelloFailed)?;
    Vault::from_file(path, vault_file, key, dir.kdf())
}

fn as_text(bytes: &[u8]) -> Zeroizing<String> {
    Zeroizing::new(hex::encode(bytes))
}

fn key_name(id: Id) -> String {
    format!("Veyl {id}")
}

fn load(dir: &VaultDir, id: Id) -> Result<Option<HelloFile>> {
    match fs::read(dir.hello_path(id)) {
        Ok(bytes) => Ok(serde_json::from_slice(&bytes).ok()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}
