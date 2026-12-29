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
