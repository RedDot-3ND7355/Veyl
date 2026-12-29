//! Hears from Windows when the screen locks, the person signs out or switches
//! user, or the computer goes to sleep.

/// Calls `gone` each time. Before sleep Windows waits a moment for it, so it
/// should return only once the vault is locked. Does nothing on other systems.
#[cfg(not(windows))]
pub fn watch(_gone: impl Fn() + Send + 'static) {}

#[cfg(windows)]
pub fn watch(gone: impl Fn() + Send + 'static) {
    std::thread::spawn(move || windows::listen(Box::new(gone)));
}

#[cfg(windows)]
mod windows {
    use std::cell::RefCell;
    use windows_sys::{
        w,
        Win32::{
            Foundation::{HWND, LPARAM, LRESULT, WPARAM},
            System::{
                LibraryLoader::GetModuleHandleW,
                RemoteDesktop::{WTSRegisterSessionNotification, NOTIFY_FOR_THIS_SESSION},
            },
            UI::WindowsAndMessaging::{
                CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, RegisterClassW,
                MSG, PBT_APMSUSPEND, WM_ENDSESSION, WM_POWERBROADCAST, WM_WTSSESSION_CHANGE,
                WNDCLASSW, WS_OVERLAPPED, WTS_CONSOLE_DISCONNECT, WTS_REMOTE_DISCONNECT,
                WTS_SESSION_LOCK, WTS_SESSION_LOGOFF,
            },
        },
    };

    thread_local! {
        static GONE: RefCell<Option<Box<dyn Fn()>>> = const { RefCell::new(None) };
    }

    pub fn listen(gone: Box<dyn Fn()>) {
        GONE.set(Some(gone));
        // A window that is never shown. Not a "message-only" one, because
        // those do not hear about sleep.
        let class = w!("VeylSession");
        // SAFETY: the strings are constants, the class outlives the window, and
        // the window is used on this thread only.
        unsafe {
            let program = GetModuleHandleW(std::ptr::null());
            let kind = WNDCLASSW {
                lpfnWndProc: Some(heard),
                hInstance: program,
                lpszClassName: class,
                ..std::mem::zeroed()
            };
            RegisterClassW(&kind);
            let window = CreateWindowExW(
                0,
                class,
                class,
                WS_OVERLAPPED,
                0,
                0,
                0,
                0,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                program,
                std::ptr::null(),
            );
            if window.is_null() {
                return;
            }
            WTSRegisterSessionNotification(window, NOTIFY_FOR_THIS_SESSION);
            let mut message: MSG = std::mem::zeroed();
            while GetMessageW(&mut message, std::ptr::null_mut(), 0, 0) > 0 {
                DispatchMessageW(&message);
            }
        }
    }

    unsafe extern "system" fn heard(
        window: HWND,
        message: u32,
        what: WPARAM,
        more: LPARAM,
    ) -> LRESULT {
        let gone = match message {
            WM_WTSSESSION_CHANGE => [
                WTS_SESSION_LOCK,
                WTS_SESSION_LOGOFF,
                WTS_CONSOLE_DISCONNECT,
                WTS_REMOTE_DISCONNECT,
            ]
            .contains(&(what as u32)),
            WM_POWERBROADCAST => what as u32 == PBT_APMSUSPEND,
            WM_ENDSESSION => what != 0,
            _ => false,
        };
        if gone {
            GONE.with_borrow(|gone| {
                if let Some(gone) = gone {
                    gone();
                }
            });
        }
        // SAFETY: passes on what Windows gave us.
        unsafe { DefWindowProcW(window, message, what, more) }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use std::{sync::mpsc, time::Duration};
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            FindWindowExW, GetWindowThreadProcessId, SendMessageW,
        };

        /// This test's own window. A Veyl that is open has one by the same name,
        /// and must not be sent a lock.
        fn ours() -> HWND {
            let mut after = std::ptr::null_mut();
            loop {
                // SAFETY: looks windows up by a constant name, and reads the
                // process of each into a local.
                let (found, pid) = unsafe {
                    let found = FindWindowExW(
                        std::ptr::null_mut(),
                        after,
                        w!("VeylSession"),
                        std::ptr::null(),
                    );
                    let mut pid = 0;
                    if !found.is_null() {
                        GetWindowThreadProcessId(found, &mut pid);
                    }
                    (found, pid)
                };
                if found.is_null() || pid == std::process::id() {
                    return found;
                }
                after = found;
            }
        }

        #[test]
        fn hears_locking_and_sleep_only() {
            let (tx, rx) = mpsc::channel();
            super::super::watch(move || tx.send(()).unwrap());
            let window = loop {
                let found = ours();
                if !found.is_null() {
                    break found;
                }
                std::thread::sleep(Duration::from_millis(20));
            };
            // SAFETY: messages without pointers in them.
            let send = |message, what: u32| unsafe {
                SendMessageW(window, message, what as WPARAM, 0);
            };
            const UNLOCK: u32 = 8;
            send(WM_WTSSESSION_CHANGE, UNLOCK);
            assert!(rx.try_recv().is_err());
            send(WM_WTSSESSION_CHANGE, WTS_SESSION_LOCK);
            assert!(rx.try_recv().is_ok());
            send(WM_POWERBROADCAST, PBT_APMSUSPEND);
            assert!(rx.try_recv().is_ok());
        }
    }
}
