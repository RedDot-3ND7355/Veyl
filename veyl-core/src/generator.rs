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
