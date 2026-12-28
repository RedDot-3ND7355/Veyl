use std::fmt;

use serde::{de, Deserialize, Deserializer, Serialize, Serializer};
use veyl_guard::Locked;
use zeroize::Zeroize;

/// Text that is kept out of the swap file, wiped from memory when dropped, and
/// never printed by `{:?}`.
#[derive(Clone)]
pub struct Secret(Locked);

impl Secret {
    pub fn new(text: impl AsRef<str>) -> Self {
        Self(Locked::copy_of(text.as_ref().as_bytes()))
    }

    /// Named to stand out in review: every call is a place plaintext escapes.
    pub fn expose(&self) -> &str {
        std::str::from_utf8(&self.0).expect("only ever made from text")
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl Default for Secret {
    fn default() -> Self {
        Self::new("")
    }
}

impl PartialEq for Secret {
    fn eq(&self, other: &Self) -> bool {
        *self.0 == *other.0
    }
}

impl Eq for Secret {}

impl Zeroize for Secret {
    fn zeroize(&mut self) {
        // The old memory is wiped as it is dropped.
        *self = Self::default();
    }
}

impl Serialize for Secret {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(self.expose())
    }
}

impl<'de> Deserialize<'de> for Secret {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct Text;
        impl de::Visitor<'_> for Text {
            type Value = Secret;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("text")
            }
            // Straight from the reader's buffer, without a copy in between.
            fn visit_str<E: de::Error>(self, text: &str) -> Result<Secret, E> {
                Ok(Secret::new(text))
            }
        }
        d.deserialize_str(Text)
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret(***)")
    }
}
