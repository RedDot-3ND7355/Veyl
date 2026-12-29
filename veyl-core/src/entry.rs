use std::fmt;

use serde::{Deserialize, Serialize};
use zeroize::{Zeroize, ZeroizeOnDrop};

use crate::{Id, Result, Secret};

/// One saved login. Everything here is encrypted on disk, titles and sites
/// included. New fields need `#[serde(default)]` so older vaults still open.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, Zeroize, ZeroizeOnDrop)]
pub struct Entry {
    pub(crate) id: Id,
    pub title: String,
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub password: Secret,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub notes: Secret,
    #[serde(default)]
    pub custom_fields: Vec<CustomField>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub favorite: bool,
    #[serde(default)]
    pub(crate) created_at: u64,
    #[serde(default)]
    pub(crate) updated_at: u64,
    #[serde(default)]
    pub(crate) last_used_at: Option<u64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) previous: Vec<OldPassword>,
    /// A 2FA setup key or `otpauth://` link; see [`crate::totp::Totp`].
    #[serde(default, skip_serializing_if = "Secret::is_empty")]
    pub totp: Secret,
}

/// A password that was replaced, kept in case the new one was a mistake.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Zeroize, ZeroizeOnDrop)]
pub struct OldPassword {
    pub password: Secret,
    /// Unix seconds.
    pub replaced_at: u64,
}

/// An entry in the trash.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Deleted {
    pub entry: Entry,
    /// Unix seconds.
    pub deleted_at: u64,
}

/// How many replaced passwords an entry keeps.
const KEEP_OLD: usize = 5;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Zeroize, ZeroizeOnDrop)]
pub struct CustomField {
    pub label: String,
    pub value: Secret,
    /// Whether the UI should mask the value until asked.
    #[serde(default)]
    pub hidden: bool,
}

impl Entry {
    /// # Panics
    /// If the system cannot provide random bytes. Use [`Entry::try_new`] to
    /// handle that case.
    pub fn new(title: impl Into<String>) -> Self {
        Self::try_new(title).expect("system random number generator")
    }

    pub fn try_new(title: impl Into<String>) -> Result<Self> {
        let now = crate::unix_now();
        Ok(Self {
            id: Id::random()?,
            title: title.into(),
            username: String::new(),
            password: Secret::default(),
            url: String::new(),
            notes: Secret::default(),
            custom_fields: Vec::new(),
            tags: Vec::new(),
            favorite: false,
            created_at: now,
            updated_at: now,
            last_used_at: None,
            previous: Vec::new(),
            totp: Secret::default(),
        })
    }

    pub fn id(&self) -> Id {
        self.id
    }

    /// Unix seconds.
    pub fn created_at(&self) -> u64 {
        self.created_at
    }

    pub fn updated_at(&self) -> u64 {
        self.updated_at
    }

    pub fn last_used_at(&self) -> Option<u64> {
        self.last_used_at
    }

    /// Replaced passwords, newest first.
    pub fn previous_passwords(&self) -> &[OldPassword] {
        &self.previous
    }

    pub(crate) fn remember(&mut self, old: Secret, now: u64) {
        if old.is_empty() || old == self.password {
            return;
        }
        // Going back to an older password should not list it as old.
        let current = self.password.clone();
        self.previous.retain(|o| o.password != current && o.password != old);
        self.previous.insert(0, OldPassword { password: old, replaced_at: now });
        self.previous.truncate(KEEP_OLD);
    }

    /// Searches names, usernames, sites and tags. Never passwords or notes.
    pub(crate) fn matches(&self, lowercase_query: &str) -> bool {
        [&self.title, &self.username, &self.url]
            .into_iter()
            .chain(&self.tags)
            .any(|text| text.to_lowercase().contains(lowercase_query))
    }
}

/// Shows only the id, so entries cannot leak into logs.
impl fmt::Debug for Entry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Entry").field("id", &self.id).finish_non_exhaustive()
    }
}
