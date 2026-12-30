//! Starting with Windows, through the user's own `Run` key. Windows keeps the
//! answer, so that Veyl and Task Manager can never disagree about it.

use std::io;

/// Given to a Veyl that Windows started: stay out of the way.
pub const FLAG: &str = "--background";

#[cfg(windows)]
mod keys {
    use winreg::{enums::HKEY_CURRENT_USER, RegKey};

    pub const NAME: &str = "Veyl";
    const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    /// Where Task Manager notes what the user switched off there.
    const APPROVED: &str =
        r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";

    pub fn run() -> std::io::Result<RegKey> {
        Ok(RegKey::predef(HKEY_CURRENT_USER).create_subkey(RUN)?.0)
    }

    pub fn approved() -> std::io::Result<RegKey> {
        Ok(RegKey::predef(HKEY_CURRENT_USER).create_subkey(APPROVED)?.0)
    }
}

#[cfg(windows)]
fn command() -> io::Result<String> {
    Ok(format!("\"{}\" {FLAG}", std::env::current_exe()?.display()))
}

#[cfg(windows)]
pub fn is_on() -> bool {
    let set = keys::run().and_then(|k| k.get_value::<String, _>(keys::NAME)).is_ok();
    let off_in_task_manager = keys::approved()
        .and_then(|k| k.get_raw_value(keys::NAME))
        .is_ok_and(|v| v.bytes.first().is_some_and(|b| b % 2 == 1));
    set && !off_in_task_manager
}

#[cfg(windows)]
pub fn set(on: bool) -> io::Result<()> {
    // Only ever called from Veyl's own switch, so it may undo Task Manager's.
    for result in [
        keys::approved()?.delete_value(keys::NAME),
        if on {
            keys::run()?.set_value(keys::NAME, &command()?)
        } else {
            keys::run()?.delete_value(keys::NAME)
        },
    ] {
        match result {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
    }
    Ok(())
}

/// Points Windows here if the Veyl it used to start has been moved or removed.
#[cfg(windows)]
pub fn refresh() -> io::Result<()> {
    let run = keys::run()?;
    let Ok(old) = run.get_value::<String, _>(keys::NAME) else { return Ok(()) };
    let gone = old.split('"').nth(1).is_none_or(|exe| !std::path::Path::new(exe).is_file());
    if gone {
        run.set_value(keys::NAME, &command()?)?;
    }
    Ok(())
}

#[cfg(not(windows))]
pub fn is_on() -> bool {
    false
}

#[cfg(not(windows))]
pub fn set(_on: bool) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}

#[cfg(not(windows))]
pub fn refresh() -> io::Result<()> {
    Ok(())
}

/// Shows the window as minimized straight away. Asking egui for it would draw
/// one full frame on screen first, and take the focus.
#[cfg(windows)]
pub fn minimize(cc: &eframe::CreationContext<'_>) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::UI::WindowsAndMessaging::{ShowWindow, SW_SHOWMINNOACTIVE};

    if let Ok(RawWindowHandle::Win32(handle)) = cc.window_handle().map(|h| h.as_raw()) {
        // SAFETY: the window exists, as eframe has just made it on this thread.
        unsafe { ShowWindow(handle.hwnd.get() as _, SW_SHOWMINNOACTIVE) };
    }
}

#[cfg(not(windows))]
pub fn minimize(cc: &eframe::CreationContext<'_>) {
    cc.egui_ctx.send_viewport_cmd(eframe::egui::ViewportCommand::Minimized(true));
}

/// Keeps the window hidden from the start, for a Veyl that lives in the tray.
#[cfg(windows)]
pub fn hide(cc: &eframe::CreationContext<'_>) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    if let Ok(RawWindowHandle::Win32(handle)) = cc.window_handle().map(|h| h.as_raw()) {
        veyl_guard::tray::keep_hidden(handle.hwnd.get());
    }
}

#[cfg(not(windows))]
pub fn hide(cc: &eframe::CreationContext<'_>) {
    minimize(cc);
}
