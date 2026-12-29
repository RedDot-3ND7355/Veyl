//! Checking a password against known breaches without revealing it, as the
//! "Pwned Passwords" range API works (k-anonymity).
//!
//! Only the first five characters of the password's SHA-1 hash leave the
//! computer. The answer lists every hash starting with them, about a thousand,
//! and the match is looked for here. No network code lives in this crate: the
//! app sends [`Lookup::prefix`] and hands the answer to [`Lookup::times_seen`].

use sha1::{Digest, Sha1};
use zeroize::Zeroizing;

use crate::Secret;

/// One password's hash, split into what is sent and what stays here.
#[derive(PartialEq, Eq)]
pub struct Lookup {
    prefix: String,
    suffix: Zeroizing<String>,
}

impl Lookup {
    pub fn new(password: &Secret) -> Self {
        let hash = Sha1::digest(password.expose().as_bytes());
        let hex = Zeroizing::new(hex::encode_upper(hash));
        Self { prefix: hex[..5].to_owned(), suffix: Zeroizing::new(hex[5..].to_owned()) }
    }

    /// The only part sent: five hex digits, shared with about a million
    /// other passwords.
    pub fn prefix(&self) -> &str {
        &self.prefix
    }

    /// How many times the password was seen in breaches, from the answer to
    /// [`Lookup::prefix`]: lines of `SUFFIX:COUNT`. Padding lines count 0.
    pub fn times_seen(&self, answer: &str) -> u64 {
        answer
            .lines()
            .filter_map(|line| line.trim().split_once(':'))
            .find(|(suffix, _)| suffix.eq_ignore_ascii_case(&self.suffix))
            .and_then(|(_, count)| count.trim().parse().ok())
            .unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_five_characters_are_sent() {
        // SHA-1("password") = 5BAA61E4C9B93F3F0682250B6CF8331B7EE68FD8
        let lookup = Lookup::new(&Secret::new("password"));
        assert_eq!(lookup.prefix(), "5BAA6");
        let answer = "003D68EB55068C33ACE09247EE4C639306B:3\r\n\
                      1E4C9B93F3F0682250B6CF8331B7EE68FD8:52256179\r\n\
                      1E4C9B93F3F0682250B6CF8331B7EE68FD9:0\r\n";
        assert_eq!(lookup.times_seen(answer), 52_256_179);
        assert_eq!(lookup.times_seen("1e4c9b93f3f0682250b6cf8331b7ee68fd8:7"), 7);
        assert_eq!(Lookup::new(&Secret::new("tQ7#vLm2!xRz9&Kd4pWs")).times_seen(answer), 0);
        assert_eq!(lookup.times_seen("garbage\nmore garbage"), 0);
    }
}
