//! The `.veyl` file layout. See `docs/FORMAT.md`.
//!
//! ```text
//! magic (8) | version u32 | header length u32 | header JSON | nonce (24) | sealed body
//! ```
//!
//! Everything before the nonce is readable while locked, and is authenticated
//! together with the body, so any change to it makes the vault refuse to open.

use std::{fs, io::Write, path::Path};

use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use crate::{
    crypto::{self, SecretKey, WrappedKey, NONCE_LEN, TAG_LEN},
    entry::Deleted,
    Entry, Error, Id, Result,
};

const MAGIC: &[u8; 8] = b"VEYLVLT\0";
const VERSION: u32 = 1;
const PREFIX: usize = 16;
const MAX_HEADER: usize = 64 * 1024;
const MAX_FILE: u64 = 64 * 1024 * 1024;
/// The body is padded to a multiple of this, so the file size gives away
/// only roughly how much is stored.
const PAD: usize = 4096;

/// A profile's accent colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Color(#[serde(with = "hex::serde")] [u8; 3]);

impl Color {
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self([r, g, b])
    }

    pub const fn rgb(self) -> [u8; 3] {
        self.0
    }
}

/// The readable part. The lock screen needs the name and colour before
/// anyone has unlocked anything.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Header {
    pub id: Id,
    pub name: String,
    pub color: Color,
    pub created_at: u64,
    /// Goes up by one on each save, to notice another writer.
    pub revision: u64,
    /// Changes whenever the vault key does.
    pub key_id: Id,
    pub password: WrappedKey,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recovery: Option<WrappedKey>,
}

impl Header {
    /// Ties a wrapped key to this vault and this key, so that one cannot be
    /// moved into another file.
    pub fn slot_aad(&self) -> [u8; 32] {
        let mut aad = [0; 32];
        aad[..16].copy_from_slice(self.id.as_bytes());
        aad[16..].copy_from_slice(self.key_id.as_bytes());
        aad
    }
}

/// The encrypted part.
#[derive(Default, Serialize, Deserialize)]
pub(crate) struct Body {
    pub entries: Vec<Entry>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub trash: Vec<Deleted>,
    /// Programs that may ask for logins while this vault is open. In here so
    /// that nothing can add itself to the list.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub browsers: Vec<String>,
}

pub(crate) struct VaultFile {
    pub header: Header,
    /// The exact bytes that were read, as authenticated.
    aad: Vec<u8>,
    nonce: [u8; NONCE_LEN],
    sealed: Vec<u8>,
}

impl VaultFile {
    pub fn read(path: &Path) -> Result<Self> {
        let meta = fs::metadata(path)?;
        if meta.len() > MAX_FILE {
            return Err(Error::TooLarge);
        }
        Self::parse(&fs::read(path)?)
    }

    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let prefix = bytes.get(..PREFIX).ok_or(Error::Damaged("too short"))?;
        if &prefix[..8] != MAGIC {
            return Err(Error::Damaged("not a Veyl vault"));
        }
        let number =
            |at: usize| u32::from_le_bytes(prefix[at..at + 4].try_into().expect("4 bytes"));
        if number(8) != VERSION {
            return Err(Error::UnsupportedVersion(number(8)));
        }
        let header_len = number(12) as usize;
        if header_len > MAX_HEADER {
            return Err(Error::Damaged("bad header length"));
        }
        let body_at = PREFIX + header_len;
        let aad = bytes.get(..body_at).ok_or(Error::Damaged("cut short"))?;
        let header =
            serde_json::from_slice(&aad[PREFIX..]).map_err(|_| Error::Damaged("bad header"))?;
        let rest = &bytes[body_at..];
        if rest.len() < NONCE_LEN + TAG_LEN {
            return Err(Error::Damaged("cut short"));
        }
        let (nonce, sealed) = rest.split_at(NONCE_LEN);
        Ok(Self {
            header,
            aad: aad.to_vec(),
            nonce: nonce.try_into().expect("split at the nonce length"),
            sealed: sealed.to_vec(),
        })
    }

    pub fn decrypt(&self, key: &SecretKey) -> Result<Body> {
        const BAD: Error = Error::Damaged("contents do not match");
        let plain = crypto::open(key, &self.aad, &self.nonce, &self.sealed).ok_or(BAD)?;
        let (len, rest) = plain.split_first_chunk::<4>().ok_or(BAD)?;
        let json = rest.get(..u32::from_le_bytes(*len) as usize).ok_or(BAD)?;
        serde_json::from_slice(json).map_err(|_| BAD)
    }
}

pub(crate) fn encode(header: &Header, body: &Body, key: &SecretKey) -> Result<Vec<u8>> {
    let json = serde_json::to_vec(header).map_err(|_| Error::Damaged("bad header"))?;
    if json.len() > MAX_HEADER {
        return Err(Error::TooLarge);
    }
    let mut out = Vec::with_capacity(PREFIX + json.len());
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&VERSION.to_le_bytes());
    out.extend_from_slice(&(json.len() as u32).to_le_bytes());
    out.extend_from_slice(&json);

    let mut body = plaintext(body)?;
    let nonce = crypto::seal(key, &out, &mut body)?;
    if (out.len() + NONCE_LEN + body.len()) as u64 > MAX_FILE {
        return Err(Error::TooLarge);
    }
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&body);
    Ok(out)
}

/// Length, JSON, zero padding. Measures first and allocates once, because a
/// growing buffer would leave unwiped plaintext behind in freed memory.
fn plaintext(body: &Body) -> Result<Zeroizing<Vec<u8>>> {
    struct Count(usize);
    impl Write for Count {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0 += buf.len();
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut count = Count(0);
    serde_json::to_writer(&mut count, body).map_err(|_| Error::TooLarge)?;
    let len = u32::try_from(count.0).map_err(|_| Error::TooLarge)?;

    let padded = (4 + count.0).next_multiple_of(PAD);
    let mut out = Zeroizing::new(Vec::with_capacity(padded + TAG_LEN));
    out.extend_from_slice(&len.to_le_bytes());
    serde_json::to_writer(&mut *out, body).map_err(|_| Error::TooLarge)?;
    out.resize(padded, 0);
    Ok(out)
}

/// Replaces `path` in one step: after a crash or power cut the file is either
/// the old version or the new one, never half of each.
pub(crate) fn write_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    let dir = path.parent().ok_or(Error::ProfileNotFound)?;
    // tempfile creates it readable by the owner only.
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    tmp.write_all(bytes)?;
    tmp.as_file().sync_all()?;
    tmp.persist(path).map_err(|e| e.error)?;
    #[cfg(unix)]
    fs::File::open(dir)?.sync_all()?;
    Ok(())
}
