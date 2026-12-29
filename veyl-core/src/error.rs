use std::time::Duration;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// Also returned when the locked key itself was altered: the two cases
    /// cannot be told apart.
    #[error("wrong password")]
    WrongPassword,
    #[error("wrong recovery code")]
    WrongRecoveryCode,
    #[error("that recovery code is not in the right format")]
    MalformedRecoveryCode,
    #[error("this vault has no recovery code")]
    NoRecoveryCode,
    #[error("the vault file is damaged or was altered: {0}")]
    Damaged(&'static str),
    #[error("this vault was made by a newer version of Veyl (format {0})")]
    UnsupportedVersion(u32),
    #[error("the vault changed on disk since it was opened")]
    Conflict,
    #[error("the master password needs at least {0} characters")]
    PasswordTooShort(usize),
    #[error("a profile needs a name of 1 to 64 characters")]
    BadProfileName,
    #[error("no such profile")]
    ProfileNotFound,
    #[error("no such entry")]
    EntryNotFound,
    #[error("an entry with this id already exists")]
    DuplicateEntry,
    #[error("the vault is too large")]
    TooLarge,
    #[error("unsafe key derivation settings")]
    BadKdfParams,

    #[error("a PIN must be 6 to 12 digits")]
    BadPin,
    #[error("wrong PIN, {attempts_left} attempts left")]
    WrongPin { attempts_left: u32 },
    #[error("too many attempts, wait {} seconds", .0.as_secs())]
    PinThrottled(Duration),
    /// PIN unlock is off, was locked out, or no longer matches the vault.
    /// The master password still works.
    #[error("PIN unlock is not available, use the master password")]
    PinUnavailable,
    /// Windows Hello said no, or its answer no longer opens the vault.
    #[error("Windows Hello did not unlock it, use the master password")]
    HelloFailed,
    #[error("that 2FA key cannot be used: {0}")]
    BadTotp(&'static str),
    #[error("this file cannot be imported: {0}")]
    Import(&'static str),
    #[error("this backup belongs to another profile")]
    WrongBackup,
    #[error("the system keychain failed: {0}")]
    Keychain(String),

    #[error("the system random number generator failed")]
    Random,
    #[error(transparent)]
    Io(#[from] std::io::Error),
}
