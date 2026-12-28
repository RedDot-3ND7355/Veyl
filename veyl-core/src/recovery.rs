use zeroize::Zeroizing;

use crate::{crypto, Error, Result, Secret};

/// No 0/O or 1/I/L/U mix-ups (Crockford base32).
const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
const CHARS: usize = 32;

/// A 160-bit code that opens a vault when the master password is lost. Shown
/// once, for the person to print or write down. Veyl never stores it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecoveryCode(Secret);

impl RecoveryCode {
    pub(crate) fn generate() -> Result<Self> {
        let bytes = Zeroizing::new(crypto::random::<CHARS>()?);
        // 256 is a multiple of 32, so masking keeps every character equally likely.
        let mut code = String::with_capacity(CHARS);
        code.extend(bytes.iter().map(|b| ALPHABET[usize::from(b & 31)] as char));
        Ok(Self(Secret::new(code)))
    }

    /// Reads a typed code. Ignores case, spaces and dashes, and forgives
    /// O for 0 and I or L for 1.
    pub fn parse(text: &str) -> Result<Self> {
        // Never regrows: at most one byte is pushed per input byte.
        let mut code = Zeroizing::new(String::with_capacity(text.len()));
        for c in text.chars().filter(|c| !c.is_whitespace() && *c != '-') {
            let c = match c.to_ascii_uppercase() {
                'O' => '0',
                'I' | 'L' => '1',
                c => c,
            };
            if !c.is_ascii() || !ALPHABET.contains(&(c as u8)) {
                return Err(Error::MalformedRecoveryCode);
            }
            code.push(c);
        }
        if code.len() != CHARS {
            return Err(Error::MalformedRecoveryCode);
        }
        Ok(Self(Secret::new(std::mem::take(&mut *code))))
    }

    /// The code in groups of four, ready to show or print.
    pub fn display(&self) -> Secret {
        let code = self.0.expose();
        let mut out = String::with_capacity(CHARS + CHARS / 4);
        for (i, c) in code.chars().enumerate() {
            if i > 0 && i % 4 == 0 {
                out.push('-');
            }
            out.push(c);
        }
        Secret::new(out)
    }

    pub(crate) fn as_str(&self) -> &str {
        self.0.expose()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_code_survives_sloppy_typing() {
        let code = RecoveryCode::generate().unwrap();
        let shown = code.display();
        assert_eq!(shown.expose().len(), 39);
        let sloppy =
            shown.expose().to_lowercase().replace('-', " ").replace('0', "o").replace('1', "l");
        assert_eq!(RecoveryCode::parse(&sloppy).unwrap(), code);
    }

    #[test]
    fn nonsense_is_refused() {
        for bad in ["", "ABCD", &"U".repeat(32), &"é".repeat(32), &"A".repeat(33)] {
            assert!(matches!(RecoveryCode::parse(bad), Err(Error::MalformedRecoveryCode)));
        }
    }
}
