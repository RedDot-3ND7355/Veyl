use zeroize::Zeroizing;

use crate::{crypto, Result, Secret};

/// No characters that are easily mistaken for each other (0/O, 1/l/I).
const UPPER: &str = "ABCDEFGHJKLMNPQRSTUVWXYZ";
const LOWER: &str = "abcdefghijkmnopqrstuvwxyz";
const DIGITS: &str = "23456789";
const SYMBOLS: &str = "!@#$%^&*-_=+?";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PasswordRules {
    pub length: usize,
    pub upper: bool,
    pub lower: bool,
    pub digits: bool,
    pub symbols: bool,
}

impl Default for PasswordRules {
    fn default() -> Self {
        Self { length: 20, upper: true, lower: true, digits: true, symbols: true }
    }
}

impl PasswordRules {
    pub const LENGTHS: std::ops::RangeInclusive<usize> = 8..=64;

    /// A random password with at least one character of each chosen kind.
    /// Uses lowercase if no kind is chosen, and keeps the length in bounds.
    pub fn generate(&self) -> Result<Secret> {
        let mut kinds: Vec<&[u8]> = [
            (self.upper, UPPER),
            (self.lower, LOWER),
            (self.digits, DIGITS),
            (self.symbols, SYMBOLS),
        ]
        .into_iter()
        .filter(|(on, _)| *on)
        .map(|(_, set)| set.as_bytes())
        .collect();
        if kinds.is_empty() {
            kinds.push(LOWER.as_bytes());
        }
        let any = kinds.concat();
        let length = self.length.clamp(*Self::LENGTHS.start(), *Self::LENGTHS.end());

        // Drawing whole passwords until one fits keeps every allowed password
        // equally likely, which placing one of each kind first would not.
        loop {
            let mut out = Zeroizing::new(String::with_capacity(length));
            for _ in 0..length {
                out.push(any[below(any.len())?] as char);
            }
            if kinds.iter().all(|set| out.bytes().any(|c| set.contains(&c))) {
                return Ok(Secret::new(std::mem::take(&mut *out)));
            }
        }
    }
}

/// Words for passphrases: the EFF Large Wordlist, see `words/README.md`.
const WORDS: &str = include_str!("words/eff_large.txt");

/// Passphrases of words, for passwords that have to be typed or remembered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PassphraseRules {
    pub words: usize,
    pub separator: char,
    /// Each word starts with a capital letter.
    pub capitals: bool,
    /// A digit is added to one word, for sites that insist on one.
    pub digit: bool,
}

impl Default for PassphraseRules {
    /// Six words: about 77 bits, as strong as 13 random characters.
    fn default() -> Self {
        Self { words: 6, separator: '-', capitals: false, digit: false }
    }
}

impl PassphraseRules {
    pub const WORDS: std::ops::RangeInclusive<usize> = 4..=12;
    pub const SEPARATORS: [char; 5] = ['-', ' ', '.', '_', ','];

    /// How many bits of randomness a passphrase has: 12.9 for each word.
    pub fn bits(&self) -> f64 {
        let words = self.words.clamp(*Self::WORDS.start(), *Self::WORDS.end());
        let mut bits = words as f64 * (word_list().len() as f64).log2();
        if self.digit {
            bits += (10.0 * words as f64).log2();
        }
        bits
    }

    pub fn generate(&self) -> Result<Secret> {
        let list = word_list();
        let words = self.words.clamp(*Self::WORDS.start(), *Self::WORDS.end());
        let with_digit = if self.digit { Some(below_u32(words as u32)? as usize) } else { None };
        let mut out = Zeroizing::new(String::new());
        for i in 0..words {
            if i > 0 {
                out.push(self.separator);
            }
            let word = list[below_u32(list.len() as u32)? as usize];
            let mut chars = word.chars();
            if let (true, Some(first)) = (self.capitals, chars.next()) {
                out.push(first.to_ascii_uppercase());
                out.push_str(chars.as_str());
            } else {
                out.push_str(word);
            }
            if with_digit == Some(i) {
                out.push(char::from(b'0' + below_u32(10)? as u8));
            }
        }
        Ok(Secret::new(std::mem::take(&mut *out)))
    }
}

fn word_list() -> Vec<&'static str> {
    WORDS.lines().filter(|w| !w.is_empty()).collect()
}

/// A uniform number under `n`, without modulo bias.
fn below_u32(n: u32) -> Result<u32> {
    let limit = u32::MAX - u32::MAX % n;
    loop {
        let value = u32::from_le_bytes(crypto::random::<4>()?);
        if value < limit {
            return Ok(value % n);
        }
    }
}

/// A uniform number under `n` (at most 256), without modulo bias.
fn below(n: usize) -> Result<usize> {
    let limit = 256 / n * n;
    loop {
        let byte = usize::from(crypto::random::<1>()?[0]);
        if byte < limit {
            return Ok(byte % n);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_the_rules() {
        for length in [8, 20, 64] {
            for bits in 1..16u8 {
                let on = |b: u8| bits & b != 0;
                let rules = PasswordRules {
                    length,
                    upper: on(1),
                    lower: on(2),
                    digits: on(4),
                    symbols: on(8),
                };
                let pw = rules.generate().unwrap();
                let has = |set: &str| pw.expose().chars().any(|c| set.contains(c));
                assert_eq!(pw.expose().len(), length);
                assert_eq!(
                    (has(UPPER), has(LOWER), has(DIGITS), has(SYMBOLS)),
                    (rules.upper, rules.lower, rules.digits, rules.symbols)
                );
            }
        }
    }

    #[test]
    fn passphrases_follow_the_rules() {
        assert_eq!(word_list().len(), 7776);
        for (words, separator, capitals, digit) in [
            (4, '-', false, false),
            (6, ' ', true, false),
            (12, '.', true, true),
            (2, '_', false, true),
        ] {
            let rules = PassphraseRules { words, separator, capitals, digit };
            let phrase = rules.generate().unwrap();
            let parts: Vec<&str> = phrase.expose().split(separator).collect();
            // Four words have a dash of their own, such as "t-shirt".
            if separator != '-' {
                assert_eq!(parts.len(), words.clamp(4, 12));
            }
            let digits = phrase.expose().chars().filter(char::is_ascii_digit).count();
            assert_eq!(digits, usize::from(digit));
            if capitals && separator != '-' {
                assert!(parts.iter().all(|w| w.starts_with(|c: char| c.is_ascii_uppercase())));
            }
        }
        let bits = PassphraseRules::default().bits();
        assert!((77.0..78.0).contains(&bits), "{bits}");
    }

    #[test]
    fn large_numbers_are_about_equally_likely() {
        let mut seen = [0u32; 7];
        for _ in 0..7_000 {
            seen[below_u32(7).unwrap() as usize] += 1;
        }
        assert!(seen.iter().all(|c| (850..1150).contains(c)), "{seen:?}");
    }

    #[test]
    fn every_character_is_about_equally_likely() {
        let n = 24;
        let mut seen = vec![0u32; n];
        for _ in 0..24_000 {
            seen[below(n).unwrap()] += 1;
        }
        // Expected 1000 each; 6 standard deviations is about 186.
        assert!(seen.iter().all(|c| (800..1200).contains(c)), "{seen:?}");
    }
}
