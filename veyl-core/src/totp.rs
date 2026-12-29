//! 2FA codes that change every 30 seconds (TOTP, RFC 6238), from a setup key
//! or an `otpauth://totp/` link.
//!
//! Keeping these beside the password is handy, but anyone who opens the vault
//! then has both factors. The app has to say so.

use hmac::{Hmac, Mac};
use zeroize::Zeroizing;

use crate::{Error, Result, Secret};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Algorithm {
    Sha1,
    Sha256,
    Sha512,
}

/// A parsed 2FA key. Made from the text kept in [`crate::Entry::totp`] when a
/// code is needed, and dropped after.
pub struct Totp {
    key: Zeroizing<Vec<u8>>,
    pub algorithm: Algorithm,
    pub digits: u32,
    /// Seconds each code lasts.
    pub period: u64,
    /// The service, if the link named it.
    pub issuer: Option<String>,
    /// Usually the account's username, if the link named it.
    pub account: Option<String>,
}

/// A code and how long it stays valid.
#[derive(Debug, PartialEq, Eq)]
pub struct Code {
    pub digits: Secret,
    pub seconds_left: u64,
    pub period: u64,
}

impl Totp {
    /// Reads a setup key (base32, spaces and case ignored) or an
    /// `otpauth://totp/...` link.
    pub fn parse(text: &str) -> Result<Self> {
        let text = text.trim();
        if text.get(..10).is_some_and(|s| s.eq_ignore_ascii_case("otpauth://")) {
            return Self::from_link(text);
        }
        Ok(Self {
            key: base32(text)?,
            algorithm: Algorithm::Sha1,
            digits: 6,
            period: 30,
            issuer: None,
            account: None,
        })
    }

    fn from_link(link: &str) -> Result<Self> {
        let url = url::Url::parse(link).map_err(|_| Error::BadTotp("the link is not valid"))?;
        if !url.host_str().is_some_and(|h| h.eq_ignore_ascii_case("totp")) {
            return Err(Error::BadTotp("only time-based codes (totp) are supported"));
        }
        let mut totp = None;
        let (mut algorithm, mut digits, mut period, mut issuer) = (Algorithm::Sha1, 6, 30, None);
        for (name, value) in url.query_pairs() {
            match name.to_ascii_lowercase().as_str() {
                "secret" => totp = Some(base32(&value)?),
                "algorithm" => {
                    algorithm = match value.to_ascii_uppercase().as_str() {
                        "SHA1" => Algorithm::Sha1,
                        "SHA256" => Algorithm::Sha256,
                        "SHA512" => Algorithm::Sha512,
                        _ => return Err(Error::BadTotp("its algorithm is not supported")),
                    }
                }
                "digits" => {
                    digits = value
                        .parse()
                        .ok()
                        .filter(|d| (6..=8).contains(d))
                        .ok_or(Error::BadTotp("codes must have 6 to 8 digits"))?;
                }
                "period" => {
                    period = value
                        .parse()
                        .ok()
                        .filter(|p| (1..=300).contains(p))
                        .ok_or(Error::BadTotp("its period must be 1 to 300 seconds"))?;
                }
                "issuer" if !value.trim().is_empty() => issuer = Some(value.trim().to_owned()),
                _ => {}
            }
        }
        // The label is "Issuer:account" or just "account".
        let label = url.path().trim_start_matches('/');
        let label = percent_decode(label);
        let (from_label, account) = match label.split_once(':') {
            Some((i, a)) => (Some(i.trim().to_owned()), a.trim().to_owned()),
            None => (None, label.trim().to_owned()),
        };
        Ok(Self {
            key: totp.ok_or(Error::BadTotp("the link has no secret"))?,
            algorithm,
            digits,
            period,
            issuer: issuer.or(from_label.filter(|i| !i.is_empty())),
            account: Some(account).filter(|a| !a.is_empty()),
        })
    }

    /// The code for the time `unix` (seconds).
    pub fn code_at(&self, unix: u64) -> Code {
        let counter = (unix / self.period).to_be_bytes();
        let hash: Zeroizing<Vec<u8>> = Zeroizing::new(match self.algorithm {
            Algorithm::Sha1 => mac::<Hmac<sha1::Sha1>>(&self.key, &counter),
            Algorithm::Sha256 => mac::<Hmac<sha2::Sha256>>(&self.key, &counter),
            Algorithm::Sha512 => mac::<Hmac<sha2::Sha512>>(&self.key, &counter),
        });
        // RFC 4226, dynamic truncation.
        let at = usize::from(hash[hash.len() - 1] & 0x0f);
        let value = u32::from_be_bytes([hash[at] & 0x7f, hash[at + 1], hash[at + 2], hash[at + 3]]);
        let code = value % 10u32.pow(self.digits);
        let digits = Zeroizing::new(format!("{code:0width$}", width = self.digits as usize));
        Code {
            digits: Secret::new(digits.as_str()),
            seconds_left: self.period - unix % self.period,
            period: self.period,
        }
    }

    /// The code for now.
    pub fn now(&self) -> Code {
        self.code_at(crate::unix_now())
    }
}

fn mac<M: Mac + hmac::digest::KeyInit>(key: &[u8], data: &[u8]) -> Vec<u8> {
    let mut m = <M as Mac>::new_from_slice(key).expect("HMAC takes keys of any length");
    m.update(data);
    m.finalize().into_bytes().to_vec()
}

/// RFC 4648 base32, as setup keys are written: case, spaces, dashes and `=`
/// padding are ignored.
fn base32(text: &str) -> Result<Zeroizing<Vec<u8>>> {
    let mut out = Zeroizing::new(Vec::with_capacity(text.len() * 5 / 8));
    let (mut buffer, mut bits) = (0u64, 0u32);
    for c in text.chars().filter(|c| !matches!(c, ' ' | '-' | '=' | '\t')) {
        let v = match c.to_ascii_uppercase() {
            c @ 'A'..='Z' => c as u64 - 'A' as u64,
            c @ '2'..='7' => c as u64 - '2' as u64 + 26,
            _ => return Err(Error::BadTotp("a setup key has only letters and digits 2 to 7")),
        };
        buffer = (buffer << 5) | v;
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            out.push((buffer >> bits) as u8);
            buffer &= (1 << bits) - 1;
        }
    }
    if out.len() < 10 {
        return Err(Error::BadTotp("the setup key is too short"));
    }
    Ok(out)
}

fn percent_decode(text: &str) -> String {
    url::form_urlencoded::parse(format!("x={}", text.replace('+', "%2B")).as_bytes())
        .next()
        .map(|(_, v)| v.into_owned())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RFC 6238, appendix B: the same 8-digit codes for each hash.
    #[test]
    fn rfc_6238_test_vectors() {
        let keys = [
            (Algorithm::Sha1, &b"12345678901234567890"[..]),
            (Algorithm::Sha256, b"12345678901234567890123456789012"),
            (
                Algorithm::Sha512,
                b"1234567890123456789012345678901234567890123456789012345678901234",
            ),
        ];
        let expected = [
            (59, ["94287082", "46119246", "90693936"]),
            (1111111109, ["07081804", "68084774", "25091201"]),
            (1111111111, ["14050471", "67062674", "99943326"]),
            (1234567890, ["89005924", "91819424", "93441116"]),
            (2000000000, ["69279037", "90698825", "38618901"]),
            (20000000000, ["65353130", "77737706", "47863826"]),
        ];
        for (time, codes) in expected {
            for ((algorithm, key), code) in keys.iter().zip(codes) {
                let totp = Totp {
                    key: Zeroizing::new(key.to_vec()),
                    algorithm: *algorithm,
                    digits: 8,
                    period: 30,
                    issuer: None,
                    account: None,
                };
                assert_eq!(totp.code_at(time).digits.expose(), code, "{algorithm:?} at {time}");
            }
        }
    }

    #[test]
    fn setup_keys_and_links() {
        // "12345678901234567890" in base32, as apps show it.
        let key = "GEZD GNBV GY3T QOJQ gezd gnbv gy3t qojq";
        let totp = Totp::parse(key).unwrap();
        assert_eq!(totp.code_at(59).digits.expose(), "287082");
        assert_eq!(totp.code_at(59).seconds_left, 1);
        assert_eq!(totp.code_at(60).seconds_left, 30);

        let link = "otpauth://totp/Fernmail:sam%40fernmail.example?secret=GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ&digits=8&period=60&algorithm=SHA1";
        let totp = Totp::parse(link).unwrap();
        assert_eq!(totp.issuer.as_deref(), Some("Fernmail"));
        assert_eq!(totp.account.as_deref(), Some("sam@fernmail.example"));
        assert_eq!((totp.digits, totp.period), (8, 60));

        let link = "otpauth://totp/sam?secret=GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ&issuer=Harborline";
        assert_eq!(Totp::parse(link).unwrap().issuer.as_deref(), Some("Harborline"));
    }

    #[test]
    fn bad_keys_are_refused() {
        for bad in [
            "",
            "GEZD",
            "not base32 at all!",
            "otpauth://hotp/x?secret=GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ",
            "otpauth://totp/x",
            "otpauth://totp/x?secret=GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ&digits=4",
            "otpauth://totp/x?secret=GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ&algorithm=MD5",
            "otpauth://totp/x?secret=GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ&period=0",
        ] {
            assert!(matches!(Totp::parse(bad), Err(Error::BadTotp(_))), "{bad}");
        }
    }
}
