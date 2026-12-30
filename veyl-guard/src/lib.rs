//! What Veyl asks of the operating system to protect an open vault. All of
//! Veyl's own unsafe code for that lives here, so that it can be reviewed in
//! one place and the vault code can forbid it.
//!
//! None of this can stop malware that runs as the same person for good. It
//! makes stealing from an open vault harder, and accidents less likely.

mod caller;
mod heap;
mod locked;
mod process;
mod session;
pub mod tray;

pub use caller::{browser_of, parent_of, program_of};
pub use heap::WipingHeap;
pub use locked::Locked;
pub use process::harden;
pub use session::watch;
