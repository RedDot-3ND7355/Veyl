//! The only module that touches cryptographic primitives.
//!
//! Argon2id turns something a person knows into a key. XChaCha20-Poly1305
//! encrypts. Its 192-bit nonces are safe to pick at random, which the 96-bit
//! nonces of AES-GCM are not over a vault's lifetime of saves.

use std::ops::{Deref, DerefMut};

use argon2::{Algorithm, Argon2, AssociatedData, ParamsBuilder, Version};
use chacha20poly1305::{aead::AeadInOut, KeyInit, XChaCha20Poly1305};
use serde::{Deserialize, Serialize};
use unicode_normalization::UnicodeNormalization;
use veyl_guard::Locked;
use zeroize::Zeroizing;

use crate::{Error, Result};

pub(crate) const KEY_LEN: usize = 32;
pub(crate) const NONCE_LEN: usize = 24;
pub(crate) const TAG_LEN: usize = 16;

/// A key, in memory that is never swapped to disk.
#[derive(Clone)]
pub(crate) struct SecretKey(Locked);

impl Default for SecretKey {
    fn default() -> Self {
        Self(Locked::zeroed(KEY_LEN))
    }
}

impl Deref for SecretKey {
    type Target = [u8; KEY_LEN];
    fn deref(&self) -> &Self::Target {
        (&*self.0).try_into().expect("always this long")
    }
}

impl DerefMut for SecretKey {
    fn deref_mut(&mut self) -> &mut Self::Target {
        (&mut *self.0).try_into().expect("always this long")
    }
}

#[cfg(test)]
impl PartialEq for SecretKey {
    fn eq(&self, other: &Self) -> bool {
        **self == **other
    }
}

#[cfg(test)]
impl std::fmt::Debug for SecretKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SecretKey(***)")
    }
}

pub(crate) fn random<const N: usize>() -> Result<[u8; N]> {
    let mut out = [0; N];
    getrandom::fill(&mut out).map_err(|_| Error::Random)?;
    Ok(out)
}

pub(crate) fn random_key() -> Result<SecretKey> {
    let mut key = SecretKey::default();
    getrandom::fill(&mut *key).map_err(|_| Error::Random)?;
    Ok(key)
}

/// Argon2id cost settings. They are stored in each vault, so the default can
/// rise later without breaking old files.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KdfParams {
    pub memory_kib: u32,
    pub passes: u32,
    pub lanes: u32,
}

impl Default for KdfParams {
    /// 256 MiB and 3 passes, well above the OWASP minimum.
    fn default() -> Self {
        Self { memory_kib: 256 * 1024, passes: 3, lanes: 4 }
    }
}

impl KdfParams {
    /// The weakest settings Veyl accepts (OWASP's minimum: 19 MiB, 2 passes).
    /// Meant for tests.
    pub const MINIMUM: Self = Self { memory_kib: 19 * 1024, passes: 2, lanes: 1 };

    /// Settings come from the file before it is authenticated, so bound them:
    /// too low would weaken the key, too high would hang or crash the app.
    fn check(&self) -> Result<()> {
        let ok = (Self::MINIMUM.memory_kib..=1024 * 1024).contains(&self.memory_kib)
            && (Self::MINIMUM.passes..=16).contains(&self.passes)
            && (1..=16).contains(&self.lanes);
        ok.then_some(()).ok_or(Error::BadKdfParams)
    }
}

/// Derives a key from `input`. `pepper` is a second secret that must also be
/// known (empty for none). `context` separates uses of the function.
pub(crate) fn derive_key(
    input: &str,
    pepper: &[u8],
    salt: &[u8],
    params: KdfParams,
    context: &'static [u8],
) -> Result<SecretKey> {
    params.check()?;
    let params = ParamsBuilder::new()
        .m_cost(params.memory_kib)
        .t_cost(params.passes)
        .p_cost(params.lanes)
        .output_len(KEY_LEN)
        .data(AssociatedData::new(context).map_err(|_| Error::BadKdfParams)?)
        .build()
        .map_err(|_| Error::BadKdfParams)?;
    let argon = Argon2::new_with_secret(pepper, Algorithm::Argon2id, Version::V0x13, params)
        .map_err(|_| Error::BadKdfParams)?;

    // The same password can be typed as different bytes on different systems
    // ("é" as one character or two), so settle on one form first. NFKC can
    // expand text, so leave room to avoid unwiped copies from regrowth.
    let mut text = Zeroizing::new(String::with_capacity(input.len() * 18 + 16));
    text.extend(input.nfkc());

    let mut key = SecretKey::default();
    argon.hash_password_into(text.as_bytes(), salt, &mut *key).map_err(|_| Error::BadKdfParams)?;
    Ok(key)
}

/// Encrypts `data` in place and appends the tag. Returns the fresh nonce.
pub(crate) fn seal(key: &SecretKey, aad: &[u8], data: &mut Vec<u8>) -> Result<[u8; NONCE_LEN]> {
    let nonce = random()?;
    let tag = XChaCha20Poly1305::new((&**key).into())
        .encrypt_inout_detached((&nonce).into(), aad, data.as_mut_slice().into())
        .map_err(|_| Error::TooLarge)?;
    data.extend_from_slice(&tag);
    Ok(nonce)
}

/// Undoes [`seal`]. `None` means a wrong key or altered data.
pub(crate) fn open(
    key: &SecretKey,
    aad: &[u8],
    nonce: &[u8; NONCE_LEN],
    sealed: &[u8],
) -> Option<Zeroizing<Vec<u8>>> {
    let split = sealed.len().checked_sub(TAG_LEN)?;
    let (body, tag) = sealed.split_at(split);
    let mut data = Zeroizing::new(body.to_vec());
    let tag: &[u8; TAG_LEN] = tag.try_into().ok()?;
    XChaCha20Poly1305::new((&**key).into())
        .decrypt_inout_detached(nonce.into(), aad, data.as_mut_slice().into(), tag.into())
        .ok()?;
    Some(data)
}

/// A vault key encrypted under a key derived from a password, code or PIN.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct WrappedKey {
    kdf: KdfParams,
    #[serde(with = "hex::serde")]
    salt: [u8; 16],
    #[serde(with = "hex::serde")]
    nonce: [u8; NONCE_LEN],
    #[serde(with = "hex::serde")]
    sealed: [u8; KEY_LEN + TAG_LEN],
}

impl WrappedKey {
    pub(crate) fn wrap(
        vault_key: &SecretKey,
        input: &str,
        pepper: &[u8],
        kdf: KdfParams,
        context: &'static [u8],
        aad: &[u8],
    ) -> Result<Self> {
        let salt = random()?;
        let key = derive_key(input, pepper, &salt, kdf, context)?;
        // Room for the tag up front: growing would leave a plain copy behind.
        let mut data = Vec::with_capacity(KEY_LEN + TAG_LEN);
        data.extend_from_slice(&**vault_key);
        let nonce = seal(&key, aad, &mut data)?;
        let sealed = data.try_into().expect("a sealed key has a fixed length");
        Ok(Self { kdf, salt, nonce, sealed })
    }

    /// `Ok(None)` means the input was wrong.
    pub(crate) fn unwrap(
        &self,
        input: &str,
        pepper: &[u8],
        context: &'static [u8],
        aad: &[u8],
    ) -> Result<Option<SecretKey>> {
        let key = derive_key(input, pepper, &self.salt, self.kdf, context)?;
        Ok(open(&key, aad, &self.nonce, &self.sealed).map(|plain| {
            let mut vault_key = SecretKey::default();
            vault_key.copy_from_slice(&plain);
            vault_key
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RFC 9106, section 5.3. Proves the pepper and context reach Argon2id
    /// the way the standard says, by going around our cost floor.
    #[test]
    fn argon2id_matches_the_rfc() {
        let params = ParamsBuilder::new()
            .m_cost(32)
            .t_cost(3)
            .p_cost(4)
            .output_len(32)
            .data(AssociatedData::new(&[4; 12]).unwrap())
            .build()
            .unwrap();
        let mut out = [0; 32];
        Argon2::new_with_secret(&[3; 8], Algorithm::Argon2id, Version::V0x13, params)
            .unwrap()
            .hash_password_into(&[1; 32], &[2; 16], &mut out)
            .unwrap();
        assert_eq!(
            hex::encode(out),
            "0d640df58d78766c08c037a34a8b53c9d01ef0452d75b65eb52520e96b01e659"
        );
    }

    #[test]
    fn pepper_context_and_salt_all_change_the_key() {
        let k = |pepper: &[u8], salt: &[u8], ctx| {
            derive_key("123456", pepper, salt, KdfParams::MINIMUM, ctx).unwrap()
        };
        let base = k(b"", &[0; 16], b"a");
        assert_eq!(base, k(b"", &[0; 16], b"a"));
        assert_ne!(base, k(b"x", &[0; 16], b"a"));
        assert_ne!(base, k(b"", &[1; 16], b"a"));
        assert_ne!(base, k(b"", &[0; 16], b"b"));
    }

    #[test]
    fn the_same_password_typed_two_ways_is_one_password() {
        let k = |s| derive_key(s, b"", &[0; 16], KdfParams::MINIMUM, b"t").unwrap();
        assert_eq!(k("caf\u{e9}"), k("cafe\u{301}"));
    }

    #[test]
    fn weak_or_absurd_settings_are_refused() {
        for bad in [
            KdfParams { memory_kib: 8, ..KdfParams::default() },
            KdfParams { memory_kib: u32::MAX, ..KdfParams::default() },
            KdfParams { passes: 1, ..KdfParams::default() },
            KdfParams { lanes: 0, ..KdfParams::default() },
        ] {
            assert!(matches!(derive_key("x", b"", &[0; 16], bad, b"t"), Err(Error::BadKdfParams)));
        }
    }

    #[test]
    fn open_needs_the_right_key_and_context() {
        let key = random_key().unwrap();
        let mut data = b"hello".to_vec();
        let nonce = seal(&key, b"aad", &mut data).unwrap();
        assert_eq!(open(&key, b"aad", &nonce, &data).unwrap().as_slice(), b"hello");
        assert!(open(&key, b"other", &nonce, &data).is_none());
        assert!(open(&random_key().unwrap(), b"aad", &nonce, &data).is_none());
        assert!(open(&key, b"aad", &nonce, &data[..3]).is_none());
    }
}
