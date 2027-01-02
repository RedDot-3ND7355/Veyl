//! Veyl's icon by the clock: a tooltip, Windows' own menu, and one kind of
//! notification. It lives on a thread of its own, so it answers even while the
//! app is busy, and tells the app what was picked through `heard`.

/// What someone picked from the icon.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pick {
    /// A click on the icon, Open or Unlock in the menu, or the notification.
    Open,
    Lock,
    /// The toggle at this place in [`Look::toggles`].
    Toggle(usize),
    Quit,
}

/// How the icon and its menu look right now.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Look {
    pub tip: String,
    /// Shows the second picture, of an open vault.
    pub open: bool,
    /// The first line of the menu, in bold.
    pub first: String,
    pub can_lock: bool,
    pub toggles: Vec<(String, bool)>,
}

/// A square picture, in rows of red, green, blue and alpha.
pub struct Picture {
    pub size: u32,
    pub rgba: Vec<u8>,
}

/// How many pixels wide a tray icon is on this screen.
pub fn icon_size() -> u32 {
    imp::icon_size()
}

pub use imp::Tray;

/// Asks each running Veyl started from `program` to lock and quit, as Quit Veyl
/// in its menu does. Setup uses this before it replaces the program. Says how
/// many were asked; one older than 1.0 does not answer.
pub fn ask_to_quit(program: &std::path::Path) -> usize {
    imp::ask_to_quit(program)
}

/// Hides a window that was made hidden, so that it stays so after the program
/// draws it the first time. For starting in the tray.
pub fn keep_hidden(window: isize) {
    imp::keep_hidden(window);
}

/// Puts `text` in `out` as UTF-16, cut short to fit with its ending zero.
#[cfg_attr(not(windows), allow(dead_code))]
fn put(out: &mut [u16], text: &str) {
    let mut n = 0;
    for unit in text.encode_utf16() {
        // Never leave half of a surrogate pair.
        let room = out.len() - 1 - n;
        if room == 0 || (room == 1 && (0xD800..0xDC00).contains(&unit)) {
            break;
        }
        out[n] = unit;
        n += 1;
    }
    out[n..].fill(0);
}

/// A menu line as Windows reads it: `&` alone marks a shortcut letter.
#[cfg_attr(not(windows), allow(dead_code))]
fn menu_text(label: &str) -> Vec<u16> {
    label.replace('&', "&&").encode_utf16().chain([0]).collect()
}

#[cfg(not(windows))]
mod imp {
    use super::{Look, Pick, Picture};

    pub struct Tray;

    impl Tray {
        pub fn new(
            _locked: Picture,
            _open: Picture,
            _look: Look,
            _heard: impl Fn(Pick) + Send + 'static,
        ) -> Option<Self> {
            None
        }
        pub fn show(&self, _look: &Look) {}
        pub fn tell(&self, _title: &str, _text: &str) {}
    }

    pub fn icon_size() -> u32 {
        16
    }

    pub fn keep_hidden(_window: isize) {}

    pub fn ask_to_quit(_program: &std::path::Path) -> usize {
        0
    }
}

#[cfg(windows)]
mod imp {
    use super::{menu_text, put, Look, Pick, Picture};
    use std::{
        cell::RefCell,
        sync::{mpsc, Arc, Mutex},
    };
    use windows_sys::{
        w,
        Win32::{
            Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM},
            System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW},
            UI::{
                Shell::{
                    Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP,
                    NIIF_RESPECT_QUIET_TIME, NIIF_USER, NIM_ADD, NIM_DELETE, NIM_MODIFY,
                    NIM_SETVERSION, NIN_BALLOONUSERCLICK, NIN_SELECT, NOTIFYICONDATAW,
                    NOTIFYICON_VERSION_4,
                },
                WindowsAndMessaging::{
                    AppendMenuW, CreateIcon, CreatePopupMenu, CreateWindowExW, DefWindowProcW,
                    DestroyIcon, DestroyMenu, DestroyWindow, DispatchMessageW, FindWindowExW,
                    GetCursorPos, GetMessageW, GetSystemMetrics, GetWindowThreadProcessId,
                    PostMessageW, PostQuitMessage, RegisterClassW, RegisterWindowMessageW,
                    SetForegroundWindow, SetMenuDefaultItem, ShowWindow, TrackPopupMenuEx, HICON,
                    MF_CHECKED, MF_GRAYED, MF_SEPARATOR, MF_STRING, MSG, SM_CXSMICON,
                    SM_MENUDROPALIGNMENT, SW_HIDE, SW_SHOWMINNOACTIVE, TPM_LEFTALIGN, TPM_NONOTIFY,
                    TPM_RETURNCMD, TPM_RIGHTALIGN, TPM_RIGHTBUTTON, WM_APP, WM_CLOSE,
                    WM_CONTEXTMENU, WM_DESTROY, WM_NULL, WNDCLASSW, WS_EX_TOOLWINDOW, WS_POPUP,
                },
            },
        },
    };

    /// What the shell sends about the icon.
    const FROM_ICON: u32 = WM_APP + 1;
    /// From the app: the look or a notification changed.
    const CHANGED: u32 = WM_APP + 2;
    const NIN_KEYSELECT: u32 = NIN_SELECT + 1;
    /// From setup: lock and quit.
    const ASKED_TO_QUIT: u32 = WM_APP + 3;

    pub fn ask_to_quit(program: &std::path::Path) -> usize {
        let wanted = program.to_string_lossy().to_lowercase();
        let mut asked = 0;
        let mut window: HWND = std::ptr::null_mut();
        // A few at most; the limit only guards against a list that changes.
        for _ in 0..64 {
            // SAFETY: looks for top-level windows of a class, after `window`.
            window = unsafe {
                FindWindowExW(std::ptr::null_mut(), window, w!("VeylTray"), std::ptr::null())
            };
            if window.is_null() {
                break;
            }
            let mut pid = 0;
            // SAFETY: writes one number.
            unsafe { GetWindowThreadProcessId(window, &mut pid) };
            let same = crate::program_of(pid)
                .is_some_and(|p| p.to_string_lossy().to_lowercase() == wanted);
            // SAFETY: a message with no pointers in it.
            if same && unsafe { PostMessageW(window, ASKED_TO_QUIT, 0, 0) } != 0 {
                asked += 1;
            }
        }
        asked
    }

    const OPEN: usize = 1;
    const LOCK: usize = 2;
    const QUIT: usize = 3;
    const FIRST_TOGGLE: usize = 100;

    #[derive(Default)]
    struct Shared {
        look: Look,
        note: Option<(String, String)>,
    }

    pub struct Tray {
        window: usize,
        shared: Arc<Mutex<Shared>>,
    }

    struct State {
        window: HWND,
        shared: Arc<Mutex<Shared>>,
        icons: [HICON; 2],
        heard: Box<dyn Fn(Pick)>,
        /// Explorer says this after it starts again, with an empty tray.
        restarted: u32,
        shown: Option<Look>,
    }

    thread_local! {
        static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
    }

    /// Runs `f` on the state, unless there is none or Windows called back
    /// into us while it is in use, which then waits for the next message.
    fn with_state<R>(f: impl FnOnce(&mut State) -> R) -> Option<R> {
        STATE.with(|s| s.try_borrow_mut().ok()?.as_mut().map(f))
    }

    impl Tray {
        /// None if Windows would not give Veyl an icon.
        pub fn new(
            locked: Picture,
            open: Picture,
            look: Look,
            heard: impl Fn(Pick) + Send + 'static,
        ) -> Option<Self> {
            let shared = Arc::new(Mutex::new(Shared { look, note: None }));
            let (tx, rx) = mpsc::channel();
            let mine = shared.clone();
            std::thread::spawn(move || run(locked, open, mine, Box::new(heard), tx));
            let window = rx.recv().ok().flatten()?;
            Some(Self { window, shared })
        }

        /// Changes the icon, its tooltip and the menu to `look`.
        pub fn show(&self, look: &Look) {
            let mut shared = self.shared.lock().unwrap_or_else(|e| e.into_inner());
            if shared.look != *look {
                shared.look = look.clone();
                drop(shared);
                self.poke();
            }
        }

        /// A Windows notification from the icon. A click on it counts as Open.
        pub fn tell(&self, title: &str, text: &str) {
            let mut shared = self.shared.lock().unwrap_or_else(|e| e.into_inner());
            shared.note = Some((title.into(), text.into()));
            drop(shared);
            self.poke();
        }

        fn poke(&self) {
            // SAFETY: posting to a window is allowed from any thread; if it is
            // already gone the message is dropped.
            unsafe { PostMessageW(self.window as HWND, CHANGED, 0, 0) };
        }
    }

    impl Drop for Tray {
        fn drop(&mut self) {
            // SAFETY: as in `poke`. The window's thread removes the icon.
            unsafe { PostMessageW(self.window as HWND, WM_CLOSE, 0, 0) };
        }
    }

    pub fn icon_size() -> u32 {
        // SAFETY: no arguments to get wrong.
        let n = unsafe { GetSystemMetrics(SM_CXSMICON) };
        u32::try_from(n).unwrap_or(16).clamp(16, 64)
    }

    pub fn keep_hidden(window: isize) {
        // Minimized as well, so that the program does not show it after
        // drawing it the first time; and hidden, so it is not on the taskbar.
        // SAFETY: Windows checks the handle, and these only change how it shows.
        unsafe {
            ShowWindow(window as HWND, SW_SHOWMINNOACTIVE);
            ShowWindow(window as HWND, SW_HIDE);
        }
    }

    fn picture_icon(p: &Picture) -> HICON {
        let size = p.size as i32;
        if p.rgba.len() != (p.size * p.size * 4) as usize {
            return std::ptr::null_mut();
        }
        // Windows wants blue, green, red, alpha.
        let bgra: Vec<u8> =
            p.rgba.as_chunks::<4>().0.iter().flat_map(|[r, g, b, a]| [*b, *g, *r, *a]).collect();
        // The mask is unused with alpha, but must be there: rows of whole words.
        let mask = vec![0u8; (p.size.div_ceil(16) * 2 * p.size) as usize];
        // SAFETY: both buffers are the sizes Windows reads for these numbers.
        unsafe {
            CreateIcon(
                GetModuleHandleW(std::ptr::null()),
                size,
                size,
                1,
                32,
                mask.as_ptr(),
                bgra.as_ptr(),
            )
        }
    }

    /// Asks Windows for dark menus when the system uses dark mode. Windows
    /// has no documented way for a tray menu, so every step may be missing.
    fn follow_dark_mode() {
        // SAFETY: uxtheme is a system library. Its exports 135 and 136 are
        // SetPreferredAppMode(int) and FlushMenuThemes(), unchanged since
        // Windows 10 1903; they are only called if they exist.
        unsafe {
            let theme = LoadLibraryW(w!("uxtheme.dll"));
            if theme.is_null() {
                return;
            }
            if let Some(set) = GetProcAddress(theme, 135 as _) {
                let set: unsafe extern "system" fn(i32) -> i32 = std::mem::transmute(set);
                // 1: follow the system.
                set(1);
            }
            if let Some(flush) = GetProcAddress(theme, 136 as _) {
                let flush: unsafe extern "system" fn() = std::mem::transmute(flush);
                flush();
            }
        }
    }

    fn run(
        locked: Picture,
        open: Picture,
        shared: Arc<Mutex<Shared>>,
        heard: Box<dyn Fn(Pick)>,
        made: mpsc::Sender<Option<usize>>,
    ) {
        follow_dark_mode();
        let class = w!("VeylTray");
        // SAFETY: the strings are constants, the class outlives the window, and
        // the window is used on this thread only.
        let window = unsafe {
            let program = GetModuleHandleW(std::ptr::null());
            let kind = WNDCLASSW {
                lpfnWndProc: Some(heard_from_windows),
                hInstance: program,
                lpszClassName: class,
                ..std::mem::zeroed()
            };
            RegisterClassW(&kind);
            CreateWindowExW(
                WS_EX_TOOLWINDOW,
                class,
                w!("Veyl"),
                WS_POPUP,
                0,
                0,
                0,
                0,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                program,
                std::ptr::null(),
            )
        };
        if window.is_null() {
            let _ = made.send(None);
            return;
        }
        // SAFETY: a constant string.
        let restarted = unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) };
        let icons = [picture_icon(&locked), picture_icon(&open)];
        STATE.set(Some(State { window, shared, icons, heard, restarted, shown: None }));
        if with_state(add) != Some(true) {
            // SAFETY: our own window, on its own thread.
            unsafe { DestroyWindow(window) };
            let _ = made.send(None);
            STATE.take();
            return;
        }
        let _ = made.send(Some(window as usize));
        // SAFETY: an ordinary message loop for this thread's window.
        unsafe {
            let mut message: MSG = std::mem::zeroed();
            while GetMessageW(&mut message, std::ptr::null_mut(), 0, 0) > 0 {
                DispatchMessageW(&message);
            }
        }
        if let Some(state) = STATE.take() {
            for icon in state.icons {
                if !icon.is_null() {
                    // SAFETY: icons we made, no longer used by the shell.
                    unsafe { DestroyIcon(icon) };
                }
            }
        }
    }

    fn base(state: &State) -> NOTIFYICONDATAW {
        NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: state.window,
            uID: 1,
            ..Default::default()
        }
    }

    /// Puts the icon in the tray. False if the shell said no.
    fn add(state: &mut State) -> bool {
        let look = state.shared.lock().unwrap_or_else(|e| e.into_inner()).look.clone();
        let mut data = base(state);
        data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP;
        data.uCallbackMessage = FROM_ICON;
        data.hIcon = state.icons[usize::from(look.open)];
        put(&mut data.szTip, &look.tip);
        // SAFETY: the struct is filled in and sized as the shell expects.
        let added = unsafe { Shell_NotifyIconW(NIM_ADD, &data) } != 0;
        if added {
            data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
            // SAFETY: as above.
            unsafe { Shell_NotifyIconW(NIM_SETVERSION, &data) };
            state.shown = Some(look);
        }
        added
    }

    fn update(state: &mut State) {
        let (look, note) = {
            let mut shared = state.shared.lock().unwrap_or_else(|e| e.into_inner());
            (shared.look.clone(), shared.note.take())
        };
        let mut data = base(state);
        let shown = state.shown.as_ref();
        if shown.is_none_or(|s| s.tip != look.tip || s.open != look.open) {
            data.uFlags = NIF_ICON | NIF_TIP | NIF_SHOWTIP;
            data.hIcon = state.icons[usize::from(look.open)];
            put(&mut data.szTip, &look.tip);
        }
        if let Some((title, text)) = note {
            data.uFlags |= NIF_INFO;
            put(&mut data.szInfoTitle, &title);
            put(&mut data.szInfo, &text);
            data.dwInfoFlags = NIIF_USER | NIIF_RESPECT_QUIET_TIME;
            data.hBalloonIcon = state.icons[0];
        }
        if data.uFlags != 0 {
            // SAFETY: as in `add`.
            unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) };
        }
        state.shown = Some(look);
    }

    /// Shows the menu at `at` and waits for a pick. Windows runs its own
    /// message loop meanwhile, which calls back into `heard_from_windows`, so
    /// no borrow of the state may be held here.
    fn menu(window: HWND, look: &Look, at: POINT) -> Option<Pick> {
        // SAFETY: the menu is ours, used on this thread and destroyed before
        // returning; the strings live until each call ends.
        unsafe {
            let menu = CreatePopupMenu();
            if menu.is_null() {
                return None;
            }
            let item = |flags, id: usize, label: &str| {
                AppendMenuW(menu, flags, id, menu_text(label).as_ptr());
            };
            item(MF_STRING, OPEN, &look.first);
            let lock = if look.can_lock { MF_STRING } else { MF_STRING | MF_GRAYED };
            item(lock, LOCK, "Lock now");
            AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
            for (i, (label, on)) in look.toggles.iter().enumerate() {
                let flags = if *on { MF_STRING | MF_CHECKED } else { MF_STRING };
                item(flags, FIRST_TOGGLE + i, label);
            }
            AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
            item(MF_STRING, QUIT, "Quit Veyl");
            SetMenuDefaultItem(menu, OPEN as u32, 0);

            // Without this the menu does not close when clicking elsewhere.
            SetForegroundWindow(window);
            let side = if GetSystemMetrics(SM_MENUDROPALIGNMENT) != 0 {
                TPM_RIGHTALIGN
            } else {
                TPM_LEFTALIGN
            };
            let flags = side | TPM_RIGHTBUTTON | TPM_RETURNCMD | TPM_NONOTIFY;
            let picked =
                TrackPopupMenuEx(menu, flags, at.x, at.y, window, std::ptr::null()) as usize;
            PostMessageW(window, WM_NULL, 0, 0);
            DestroyMenu(menu);
            match picked {
                OPEN => Some(Pick::Open),
                LOCK => Some(Pick::Lock),
                QUIT => Some(Pick::Quit),
                n if n >= FIRST_TOGGLE && n - FIRST_TOGGLE < look.toggles.len() => {
                    Some(Pick::Toggle(n - FIRST_TOGGLE))
                }
                _ => None,
            }
        }
    }

    /// Where a menu opened by version 4 of the tray goes: the anchor Windows
    /// gives in `what`, else the pointer.
    fn menu_spot(what: WPARAM) -> POINT {
        let at = POINT {
            x: (what & 0xFFFF) as u16 as i16 as i32,
            y: ((what >> 16) & 0xFFFF) as u16 as i16 as i32,
        };
        let mut cursor = at;
        // SAFETY: writes one point.
        if at.x == 0 && at.y == 0 && unsafe { GetCursorPos(&mut cursor) } != 0 {
            return cursor;
        }
        at
    }

    unsafe extern "system" fn heard_from_windows(
        window: HWND,
        message: u32,
        what: WPARAM,
        more: LPARAM,
    ) -> LRESULT {
        if message == WM_DESTROY {
            // SAFETY: ends this thread's loop.
            unsafe { PostQuitMessage(0) };
            return 0;
        }
        let event = (more & 0xFFFF) as u32;
        let pick = match message {
            FROM_ICON => match event {
                NIN_SELECT | NIN_KEYSELECT | NIN_BALLOONUSERCLICK => Some(Pick::Open),
                WM_CONTEXTMENU => {
                    let look = with_state(|s| {
                        s.shared.lock().unwrap_or_else(|e| e.into_inner()).look.clone()
                    });
                    look.and_then(|look| menu(window, &look, menu_spot(what)))
                }
                _ => None,
            },
            CHANGED => {
                with_state(update);
                None
            }
            ASKED_TO_QUIT => Some(Pick::Quit),
            WM_CLOSE => {
                let data = with_state(|s| base(s));
                // SAFETY: removes our own icon, then our own window.
                unsafe {
                    if let Some(data) = data {
                        Shell_NotifyIconW(NIM_DELETE, &data);
                    }
                    DestroyWindow(window);
                }
                return 0;
            }
            m if m != 0 && with_state(|s| s.restarted == m) == Some(true) => {
                with_state(|s| {
                    s.shown = None;
                    add(s)
                });
                return 0;
            }
            // SAFETY: passes on what Windows gave us.
            _ => return unsafe { DefWindowProcW(window, message, what, more) },
        };
        if let Some(pick) = pick {
            with_state(|s| (s.heard)(pick));
        }
        0
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use std::time::Duration;

        fn picture(size: u32) -> Picture {
            Picture { size, rgba: vec![200; (size * size * 4) as usize] }
        }

        /// Puts a real icon in the tray for a moment, so it is left out of
        /// ordinary runs: `cargo test -p veyl-guard -- --ignored tray`.
        #[test]
        #[ignore]
        fn tray_icon_answers() {
            let (tx, rx) = mpsc::channel();
            let look = Look { tip: "Veyl test".into(), first: "Open".into(), ..Default::default() };
            let tray =
                Tray::new(picture(icon_size()), picture(icon_size()), look.clone(), move |p| {
                    let _ = tx.send(p);
                })
                .expect("an icon");
            // As the shell sends a click on it.
            unsafe { PostMessageW(tray.window as HWND, FROM_ICON, 0, NIN_SELECT as isize) };
            assert_eq!(rx.recv_timeout(Duration::from_secs(5)), Ok(Pick::Open));
            tray.show(&Look { open: true, tip: "Veyl test, open".into(), ..look });
            std::thread::sleep(Duration::from_millis(300));
            drop(tray);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_is_cut_to_fit() {
        let mut out = [7u16; 5];
        put(&mut out, "Veyl is open");
        assert_eq!(String::from_utf16_lossy(&out[..4]), "Veyl");
        assert_eq!(out[4], 0);
        // An emoji is two units; half of one is never kept.
        let mut out = [7u16; 4];
        put(&mut out, "ab😀");
        assert_eq!(&out, &[b'a' as u16, b'b' as u16, 0, 0]);
    }

    #[test]
    fn ampersands_stay_in_menus() {
        let text = menu_text("Browser & online");
        assert_eq!(String::from_utf16_lossy(&text[..text.len() - 1]), "Browser && online");
    }
}
