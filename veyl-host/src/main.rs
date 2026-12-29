//! Started by the browser, never by hand. Passes each message from the
//! extension to the running app, and the answer back.

use std::{
    io,
    process::{Command, ExitCode, Stdio},
};

use veyl_host::{
    link,
    protocol::{self, Reply, Request},
    EXTENSION_ID,
};

/// Logins pass through here too.
#[global_allocator]
static HEAP: veyl_guard::WipingHeap = veyl_guard::WipingHeap;

fn main() -> ExitCode {
    // Not on Linux, where it would also keep Veyl from seeing who is calling.
    #[cfg(windows)]
    veyl_guard::harden();
    // Browsers pass the caller's origin first, and check it themselves too.
    let ours = format!("chrome-extension://{EXTENSION_ID}/");
    if std::env::args().nth(1) != Some(ours) {
        eprintln!(
            "veyl-host is started by the Veyl browser extension. There is nothing to run here."
        );
        return ExitCode::FAILURE;
    }
    let (mut from, mut to) = (io::stdin().lock(), io::stdout().lock());
    loop {
        let reply = match protocol::read(&mut from) {
            Ok(Some(request)) => answer(request),
            Ok(None) => return ExitCode::SUCCESS,
            // After a bad message the stream cannot be trusted to line up.
            Err(_) => {
                let _ = protocol::write(&mut to, &Reply::error("Veyl did not understand that"));
                return ExitCode::FAILURE;
            }
        };
        if protocol::write(&mut to, &reply).is_err() {
            return ExitCode::FAILURE;
        }
    }
}

fn answer(request: Request) -> Reply {
    let open = matches!(request, Request::Open);
    match link::dir().and_then(|dir| link::ask(&dir, request)) {
        Ok(Some(reply)) => reply,
        Ok(None) if open => match start_app() {
            Ok(()) => Reply::Done,
            Err(e) => Reply::error(format!("Veyl could not be started: {e}")),
        },
        Ok(None) => Reply::NotRunning,
        Err(e) if e.kind() == io::ErrorKind::PermissionDenied => Reply::error(ELEVATED),
        Err(_) => Reply::error("Veyl did not answer. Try again."),
    }
}

/// The browser runs as you, and Windows keeps it from talking to anything run
/// as administrator.
const ELEVATED: &str = "Veyl is running as administrator, so the browser cannot reach it. \
                        Close Veyl and start it normally.";

fn start_app() -> io::Result<()> {
    let name = if cfg!(windows) { "veyl.exe" } else { "veyl" };
    let mut app = Command::new(std::env::current_exe()?.with_file_name(name));
    // The app must not hold on to the pipes that lead to the browser.
    app.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        keep_pipes_private();
        // Browsers close everything a helper started along with it, unless it
        // breaks away. Some setups forbid that, so fall back to a plain start.
        const BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;
        if app.creation_flags(BREAKAWAY_FROM_JOB).spawn().is_ok() {
            return Ok(());
        }
        app.creation_flags(0);
    }
    app.spawn().map(drop)
}

/// Windows hands every inheritable handle to a new program, not only the ones
/// chosen for it. Without this the app would keep the browser's pipes open.
#[cfg(windows)]
fn keep_pipes_private() {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Foundation::{SetHandleInformation, HANDLE_FLAG_INHERIT};
    let handles =
        [io::stdin().as_raw_handle(), io::stdout().as_raw_handle(), io::stderr().as_raw_handle()];
    for handle in handles {
        // SAFETY: only clears a flag on a handle this process owns. A null or
        // closed handle makes the call fail, which is fine.
        unsafe { SetHandleInformation(handle, HANDLE_FLAG_INHERIT, 0) };
    }
}
