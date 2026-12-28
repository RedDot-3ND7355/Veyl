//! What the browser helper (`veyl-host`) and the desktop app share.
//!
//! ```text
//! extension <-- native messaging --> veyl-host <-- local socket --> veyl
//! ```
//!
//! The helper only passes messages on. It never holds a key, and the app
//! answers only while a vault is open.

pub mod link;
pub mod protocol;
pub mod register;

/// Fixed by the public key in `extension/manifest.json`. Browsers let only
/// this extension start the helper.
pub const EXTENSION_ID: &str = "lbfodepbpolinglgkhmepplkjjncnolh";

/// The name the extension asks for.
pub const HOST_NAME: &str = "app.veyl.host";
