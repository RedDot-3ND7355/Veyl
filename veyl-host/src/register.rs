//! Tells browsers where the helper is. Everything here is per user, so it
//! needs no administrator rights.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use crate::{link, EXTENSION_ID, HOST_NAME};

fn file_name() -> String {
    format!("{HOST_NAME}.json")
}

/// The helper, expected beside the running program.
pub fn helper() -> io::Result<PathBuf> {
    let name = if cfg!(windows) { "veyl-host.exe" } else { "veyl-host" };
    let path = std::env::current_exe()?.with_file_name(name);
    if path.is_file() {
        Ok(path)
    } else {
        let text = format!("{name} is missing. Keep it in the same folder as Veyl.");
        Err(io::Error::new(io::ErrorKind::NotFound, text))
    }
}

fn manifest(helper: &Path) -> serde_json::Value {
    serde_json::json!({
        "name": HOST_NAME,
        "description": "Connects your browser to the Veyl app",
        "path": helper,
        "type": "stdio",
        "allowed_origins": [format!("chrome-extension://{EXTENSION_ID}/")],
    })
}

#[cfg(windows)]
const KEYS: [&str; 2] = [
    r"Software\Google\Chrome\NativeMessagingHosts",
    r"Software\Microsoft\Edge\NativeMessagingHosts",
];

/// Registers the helper with Chrome and Edge. Safe to repeat, and worth
/// repeating at each start in case the program was moved.
#[cfg(windows)]
pub fn add() -> io::Result<()> {
    let dir = link::dir()?;
    fs::create_dir_all(&dir)?;
    let file = dir.join(file_name());
    link::write_private(&file, &serde_json::to_vec_pretty(&manifest(&helper()?))?)?;
    let user = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER);
    for key in KEYS {
        let (key, _) = user.create_subkey(format!(r"{key}\{HOST_NAME}"))?;
        key.set_value("", &file.as_os_str())?;
    }
    Ok(())
}

#[cfg(windows)]
pub fn remove() -> io::Result<()> {
    let user = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER);
    for key in KEYS {
        ignore_missing(user.delete_subkey(format!(r"{key}\{HOST_NAME}")))?;
    }
    ignore_missing(fs::remove_file(link::dir()?.join(file_name())))
}

/// Folders of the browsers this user has.
#[cfg(not(windows))]
fn browsers() -> Vec<PathBuf> {
    let names: &[&str] = if cfg!(target_os = "macos") {
        &["Google/Chrome", "Chromium", "Microsoft Edge"]
    } else {
        &["google-chrome", "chromium", "microsoft-edge"]
    };
    let Some(base) = dirs::config_dir() else { return Vec::new() };
    names.iter().map(|n| base.join(n)).filter(|p| p.is_dir()).collect()
}

#[cfg(not(windows))]
pub fn add() -> io::Result<()> {
    let text = serde_json::to_vec_pretty(&manifest(&helper()?))?;
    for browser in browsers() {
        let dir = browser.join("NativeMessagingHosts");
        fs::create_dir_all(&dir)?;
        link::write_private(&dir.join(file_name()), &text)?;
    }
    Ok(())
}

#[cfg(not(windows))]
pub fn remove() -> io::Result<()> {
    for browser in browsers() {
        let file = browser.join("NativeMessagingHosts").join(file_name());
        ignore_missing(fs::remove_file(file))?;
    }
    Ok(())
}

fn ignore_missing(result: io::Result<()>) -> io::Result<()> {
    match result {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}
