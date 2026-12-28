//! Which program is on the other end of a local connection.

use std::path::PathBuf;

/// Programs that only pass things along. Browsers may start helpers with one.
const SHELLS: [&str; 6] = ["cmd.exe", "conhost.exe", "sh", "bash", "dash", "env"];

/// The program that started the helper with this process id.
pub fn browser_of(helper: u32) -> Option<PathBuf> {
    let mut pid = helper;
    for _ in 0..4 {
        pid = parent_of(pid)?;
        let program = program_of(pid)?;
        let name = program.file_name()?.to_string_lossy().to_lowercase();
        if !SHELLS.contains(&name.as_str()) {
            return Some(program);
        }
    }
    None
}

#[cfg(target_os = "linux")]
pub fn program_of(pid: u32) -> Option<PathBuf> {
    std::fs::read_link(format!("/proc/{pid}/exe")).ok()
}

#[cfg(target_os = "linux")]
pub fn parent_of(pid: u32) -> Option<u32> {
    let status = std::fs::read_to_string(format!("/proc/{pid}/status")).ok()?;
    let line = status.lines().find_map(|l| l.strip_prefix("PPid:"))?;
    line.trim().parse().ok().filter(|p| *p != 0)
}

#[cfg(not(any(windows, target_os = "linux")))]
pub fn program_of(_pid: u32) -> Option<PathBuf> {
    None
}

#[cfg(not(any(windows, target_os = "linux")))]
pub fn parent_of(_pid: u32) -> Option<u32> {
    None
}

#[cfg(windows)]
pub use windows::{parent_of, program_of};

#[cfg(windows)]
mod windows {
    use std::{ffi::OsString, os::windows::ffi::OsStringExt, path::PathBuf};
    use windows_sys::Win32::{
        Foundation::{CloseHandle, FILETIME, HANDLE, INVALID_HANDLE_VALUE},
        System::{
            Diagnostics::ToolHelp::{
                CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
                TH32CS_SNAPPROCESS,
            },
            Threading::{
                GetProcessTimes, OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
                PROCESS_QUERY_LIMITED_INFORMATION,
            },
        },
    };

    struct Handle(HANDLE);

    impl Drop for Handle {
        fn drop(&mut self) {
            // SAFETY: a handle that we opened and nobody else closes.
            unsafe { CloseHandle(self.0) };
        }
    }

    fn open(pid: u32) -> Option<Handle> {
        // SAFETY: returns a handle or null.
        let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
        (!handle.is_null()).then_some(Handle(handle))
    }

    pub fn program_of(pid: u32) -> Option<PathBuf> {
        let process = open(pid)?;
        let mut path = vec![0u16; 32 * 1024];
        let mut len = path.len() as u32;
        // SAFETY: writes at most `len` characters into `path`.
        let ok = unsafe {
            QueryFullProcessImageNameW(process.0, PROCESS_NAME_WIN32, path.as_mut_ptr(), &mut len)
        };
        (ok != 0).then(|| OsString::from_wide(&path[..len as usize]).into())
    }

    fn started(pid: u32) -> Option<u64> {
        let process = open(pid)?;
        let mut times = [FILETIME::default(); 4];
        let [made, ended, kernel, user] = &mut times;
        // SAFETY: fills four locals.
        let ok = unsafe { GetProcessTimes(process.0, made, ended, kernel, user) };
        (ok != 0).then(|| u64::from(made.dwHighDateTime) << 32 | u64::from(made.dwLowDateTime))
    }

    pub fn parent_of(pid: u32) -> Option<u32> {
        // SAFETY: a snapshot handle, or an invalid one.
        let list = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
        if list == INVALID_HANDLE_VALUE {
            return None;
        }
        let list = Handle(list);
        // SAFETY: plain data, for which zero is valid.
        let mut item: PROCESSENTRY32W = unsafe { std::mem::zeroed() };
        item.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        // SAFETY: `item` says how large it is.
        let mut more = unsafe { Process32FirstW(list.0, &mut item) };
        while more != 0 {
            if item.th32ProcessID == pid {
                let parent = item.th32ParentProcessID;
                // Numbers are used again. A later program is not its parent.
                return (started(parent)? <= started(pid)?).then_some(parent);
            }
            // SAFETY: as above.
            more = unsafe { Process32NextW(list.0, &mut item) };
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg(any(windows, target_os = "linux"))]
    fn finds_who_started_a_program() {
        let me = std::env::current_exe().unwrap();
        assert_eq!(program_of(std::process::id()).unwrap(), me);
        let sleep: &[&str] =
            if cfg!(windows) { &["ping", "-n", "5", "127.0.0.1"] } else { &["sleep", "4"] };
        let mut child = std::process::Command::new(sleep[0])
            .args(&sleep[1..])
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let (parent, browser) = (parent_of(child.id()), browser_of(child.id()));
        let _ = child.kill();
        let _ = child.wait();
        assert_eq!(parent, Some(std::process::id()));
        assert_eq!(browser.unwrap(), me);
    }
}
