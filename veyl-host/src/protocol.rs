//! Messages, as JSON. Both hops frame them the way browsers do: a length as
//! four bytes, then the text.

use std::io::{self, Read, Write};

use serde::{de::DeserializeOwned, Deserialize, Serialize};
use veyl_core::{Id, Secret};
use zeroize::Zeroizing;

/// Longest message in either direction. Browsers allow 1 MB from a helper.
const MAX: usize = 256 * 1024;

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Request {
    /// Entries for the page at `url`, plus any others that match `query`.
    List {
        #[serde(default)]
        url: String,
        #[serde(default)]
        query: String,
    },
    /// The login itself. Refused unless the entry belongs to `url`.
    Login { id: Id, url: String },
    /// The current 2FA code of an entry. Refused unless it belongs to `url`.
    Code { id: Id, url: String },
    /// A new password, made as the app's generator is set, for a sign-up or
    /// change-password form.
    Generate,
    /// Has the app copy a value, so that it never enters the browser.
    Copy { id: Id, what: Field },
    /// Whether a login that was just typed is worth saving.
    Check { url: String, username: String, password: Secret },
    /// Saves one. If `profile` is locked, the app asks to unlock it first.
    Save { url: String, username: String, password: Secret, profile: Id },
    /// Brings the app to the front, starting it if needed.
    Open,
    /// Gives an entry a 2FA key, from what a setup page shows: a picture of
    /// its QR code, as a PNG in base64, and any text on it that looks like a
    /// setup key. Refused unless the entry belongs to `url`. An entry that has
    /// a key already keeps it unless `replace`.
    AddKey {
        id: Id,
        url: String,
        #[serde(default)]
        picture: Option<Secret>,
        #[serde(default)]
        keys: Vec<Secret>,
        #[serde(default)]
        replace: bool,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Field {
    Username,
    Password,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Reply {
    List {
        profile: String,
        /// `#rrggbb`
        color: String,
        matches: Vec<Item>,
        others: Vec<Item>,
    },
    Login {
        username: Secret,
        password: Secret,
    },
    Code {
        code: Secret,
        seconds_left: u64,
    },
    /// A new password, and the open profile that it would be saved in.
    Generated {
        password: Secret,
        profile: Id,
        name: String,
    },
    Done,
    Check {
        status: Status,
        /// The entry that a changed password belongs to.
        title: Option<String>,
        profiles: Vec<Profile>,
    },
    /// Will be saved once the person unlocks that profile in the app.
    Unlock,
    /// The entry has a 2FA key already: ask before replacing it.
    HasKey,
    /// A vault is open, but its owner has not let this browser in yet. The app
    /// now asks.
    Approve {
        browser: String,
    },
    /// The app is running, with no vault open.
    Locked,
    NotRunning,
    Error {
        message: String,
    },
}

impl Reply {
    pub fn error(message: impl Into<String>) -> Self {
        Self::Error { message: message.into() }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    New,
    /// Same site and username, different password.
    Changed,
    /// Already saved as it is.
    Known,
    /// No vault is open to look in.
    Unsure,
}

/// What the lock screen shows of a profile anyway.
#[derive(Debug, Serialize, Deserialize)]
pub struct Profile {
    pub id: Id,
    pub name: String,
    /// `#rrggbb`
    pub color: String,
    pub open: bool,
}

/// An entry as listed: no password.
#[derive(Debug, Serialize, Deserialize)]
pub struct Item {
    pub id: Id,
    pub title: String,
    pub username: String,
    pub site: String,
    /// Unix seconds.
    #[serde(default)]
    pub used_at: Option<u64>,
    /// Whether it has a 2FA key, so the page can offer its codes.
    #[serde(default)]
    pub totp: bool,
}

/// `None` at a clean end of input.
pub fn read<T: DeserializeOwned>(from: &mut impl Read) -> io::Result<Option<T>> {
    let mut len = [0; 4];
    match from.read(&mut len[..1])? {
        0 => return Ok(None),
        _ => from.read_exact(&mut len[1..])?,
    }
    let len = u32::from_ne_bytes(len) as usize;
    if len > MAX {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "message too long"));
    }
    let mut body = Zeroizing::new(vec![0; len]);
    from.read_exact(&mut body)?;
    Ok(Some(serde_json::from_slice(&body)?))
}

pub fn write<T: Serialize>(to: &mut impl Write, message: &T) -> io::Result<()> {
    // Reserved up front, because growing would leave unwiped copies behind.
    let mut out = Zeroizing::new(Vec::with_capacity(MAX + 4));
    out.extend_from_slice(&[0; 4]);
    serde_json::to_writer(&mut *out, message)?;
    let len = out.len() - 4;
    if len > MAX {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "message too long"));
    }
    out[..4].copy_from_slice(&(len as u32).to_ne_bytes());
    to.write_all(&out)?;
    to.flush()
}
