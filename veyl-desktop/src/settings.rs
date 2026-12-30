use std::{
    fs,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};
use veyl_core::Id;

/// Preferences that are not secret. Kept in plain JSON beside the vaults.
#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub lock_minutes: u32,
    pub clipboard_seconds: u32,
    pub rows: bool,
    pub sort: Sort,
    pub panel_width: f32,
    pub last_profile: Option<Id>,
    /// Whether the browser extension may connect.
    pub browser: bool,
    /// Size of everything, 1 being normal.
    pub zoom: f32,
    pub motion: Motion,
    /// Keeps the window out of screenshots and screen sharing.
    pub private_window: bool,
    /// Lock when Windows locks or sleeps.
    pub lock_with_system: bool,
    /// Where a second copy of each backup goes.
    pub backup_folder: Option<PathBuf>,
    /// Look for passwords in known breaches. The one thing that goes online.
    pub breach_check: bool,
    /// The window's X hides Veyl in the tray instead of quitting.
    pub close_to_tray: bool,
    /// Windows has said once that Veyl keeps running in the tray.
    pub told_tray: bool,
    /// The group Settings opens on: the one looked at last.
    #[serde(deserialize_with = "or_default")]
    pub settings_group: Group,
}

/// A value this Veyl does not know, from a newer one, is no reason to drop
/// every other preference.
fn or_default<'de, D: serde::Deserializer<'de>, T: serde::de::DeserializeOwned + Default>(
    d: D,
) -> Result<T, D::Error> {
    let value = serde_json::Value::deserialize(d)?;
    Ok(serde_json::from_value(value).unwrap_or_default())
}

/// The groups that Settings is split into.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Group {
    #[default]
    Locking,
    Unlock,
    Online,
    Data,
    App,
    Profile,
}

impl Group {
    pub const ALL: [Self; 6] =
        [Self::Locking, Self::Unlock, Self::Online, Self::Data, Self::App, Self::Profile];

    pub fn name(self) -> &'static str {
        match self {
            Self::Locking => "Locking & privacy",
            Self::Unlock => "Unlock & recovery",
            Self::Online => "Browser & online",
            Self::Data => "Your data",
            Self::App => "App & look",
            Self::Profile => "This profile",
        }
    }

    pub fn about(self) -> &'static str {
        match self {
            Self::Locking => "When Veyl locks, what it hides",
            Self::Unlock => "Password, PIN, Windows Hello",
            Self::Online => "Extension, breach check",
            Self::Data => "Backups, import, export",
            Self::App => "Startup, tray, text size",
            Self::Profile => "Name, colour, delete",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Sort {
    Recent,
    Name,
    Weakest,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Motion {
    System,
    Full,
    Reduced,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            lock_minutes: 5,
            clipboard_seconds: 20,
            rows: false,
            sort: Sort::Recent,
            panel_width: 380.0,
            last_profile: None,
            browser: false,
            zoom: 1.0,
            motion: Motion::System,
            private_window: false,
            lock_with_system: true,
            backup_folder: None,
            breach_check: false,
            close_to_tray: true,
            told_tray: false,
            settings_group: Group::Locking,
        }
    }
}

const FILE: &str = "settings.json";

impl Settings {
    /// Falls back to defaults if the file is missing or damaged, and pulls
    /// hand-edited values back into a safe range.
    pub fn load(dir: &Path) -> Self {
        let mut s: Self = fs::read(dir.join(FILE))
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        s.lock_minutes = s.lock_minutes.clamp(1, 60);
        s.clipboard_seconds = s.clipboard_seconds.clamp(5, 120);
        s.zoom = if s.zoom.is_finite() { s.zoom.clamp(0.8, 2.0) } else { 1.0 };
        if !s.panel_width.is_finite() {
            s.panel_width = Self::default().panel_width;
        }
        s
    }

    pub fn save(&self, dir: &Path) {
        // Losing a preference is not worth interrupting anyone for.
        if let Ok(json) = serde_json::to_vec_pretty(self) {
            let _ = fs::write(dir.join(FILE), json);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_from_before_the_tray_still_load() {
        let dir = tempfile::tempdir().unwrap();
        let old = r#"{"lock_minutes": 15, "browser": true, "breach_check": true}"#;
        fs::write(dir.path().join(FILE), old).unwrap();
        let s = Settings::load(dir.path());
        assert_eq!(s.lock_minutes, 15);
        assert!(s.browser && s.breach_check);
        assert!(s.close_to_tray && !s.told_tray);
        assert_eq!(s.settings_group, Group::Locking);
    }

    #[test]
    fn an_unknown_group_keeps_the_rest() {
        let dir = tempfile::tempdir().unwrap();
        let newer = r#"{"lock_minutes": 1, "settings_group": "Sharing", "close_to_tray": false}"#;
        fs::write(dir.path().join(FILE), newer).unwrap();
        let s = Settings::load(dir.path());
        assert_eq!((s.lock_minutes, s.close_to_tray), (1, false));
        assert_eq!(s.settings_group, Group::Locking);

        s.save(dir.path());
        let back = Settings::load(dir.path());
        assert_eq!(back.settings_group, Group::Locking);
    }
}
