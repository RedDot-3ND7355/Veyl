/// Closes this program off to others where the system allows it: no crash
/// reports with memory in them, and no reading of its memory by other programs
/// that this person runs. Call it first thing.
///
/// Programs with administrator rights can still do both.
#[cfg(windows)]
pub fn harden() {
    use windows_sys::Win32::{
        Foundation::LocalFree,
        Security::{
            Authorization::{
                ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
            },
            SetKernelObjectSecurity, DACL_SECURITY_INFORMATION,
        },
        System::{
            Diagnostics::Debug::{SetErrorMode, SEM_FAILCRITICALERRORS, SEM_NOGPFAULTERRORBOX},
            LibraryLoader::{SetDefaultDllDirectories, LOAD_LIBRARY_SEARCH_DEFAULT_DIRS},
            SystemServices::PROCESS_MITIGATION_IMAGE_LOAD_POLICY,
            Threading::{GetCurrentProcess, ProcessImageLoadPolicy, SetProcessMitigationPolicy},
        },
    };

    // The system itself keeps full access. Everyone signed in here, the owner
    // included (OW), may only ask whether it runs, wait for it, or end it.
    const RULES: &str = "D:P(A;;0x1fffff;;;SY)(A;;0x101001;;;OW)(A;;0x101000;;;IU)";

    // SAFETY: plain calls about this process, with pointers to locals that
    // outlive them. A refusal leaves things as they were.
    unsafe {
        SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX);
        // Never load a library from the folder a file was opened from.
        SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_DEFAULT_DIRS);
        // Nor from another computer.
        let mut images: PROCESS_MITIGATION_IMAGE_LOAD_POLICY = std::mem::zeroed();
        images.Anonymous.Flags = 0b1;
        SetProcessMitigationPolicy(
            ProcessImageLoadPolicy,
            (&raw const images).cast(),
            size_of_val(&images),
        );

        let text: Vec<u16> = RULES.encode_utf16().chain([0]).collect();
        let mut rules = std::ptr::null_mut();
        let read = ConvertStringSecurityDescriptorToSecurityDescriptorW(
            text.as_ptr(),
            SDDL_REVISION_1,
            &mut rules,
            std::ptr::null_mut(),
        );
        if read != 0 {
            SetKernelObjectSecurity(GetCurrentProcess(), DACL_SECURITY_INFORMATION, rules);
            LocalFree(rules);
        }
    }
}

#[cfg(target_os = "linux")]
pub fn harden() {
    // SAFETY: changes one flag of this process.
    unsafe { libc::prctl(libc::PR_SET_DUMPABLE, 0) };
}

#[cfg(not(any(windows, target_os = "linux")))]
pub fn harden() {
    let none = libc::rlimit { rlim_cur: 0, rlim_max: 0 };
    // SAFETY: reads a local. No core dumps from here on.
    unsafe { libc::setrlimit(libc::RLIMIT_CORE, &none) };
}

#[cfg(all(test, windows))]
mod tests {
    use windows_sys::Win32::{
        Foundation::{CloseHandle, GetLastError, ERROR_ACCESS_DENIED},
        System::Threading::{
            OpenProcess, PROCESS_CREATE_THREAD, PROCESS_DUP_HANDLE,
            PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_VM_READ, PROCESS_VM_WRITE,
        },
    };

    /// Administrators may debug any program, whatever its rules say, if they
    /// have this right switched on. Test machines do. Ordinary programs do not.
    fn act_like_an_ordinary_program() {
        use windows_sys::Win32::{
            Security::{
                AdjustTokenPrivileges, LookupPrivilegeValueW, LUID_AND_ATTRIBUTES, SE_DEBUG_NAME,
                SE_PRIVILEGE_REMOVED, TOKEN_ADJUST_PRIVILEGES, TOKEN_PRIVILEGES,
            },
            System::Threading::{GetCurrentProcess, OpenProcessToken},
        };
        // SAFETY: changes the rights of this process only, through locals.
        unsafe {
            let mut token = std::ptr::null_mut();
            assert_ne!(
                OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES, &mut token),
                0
            );
            let mut right =
                LUID_AND_ATTRIBUTES { Luid: std::mem::zeroed(), Attributes: SE_PRIVILEGE_REMOVED };
            LookupPrivilegeValueW(std::ptr::null(), SE_DEBUG_NAME, &mut right.Luid);
            let change = TOKEN_PRIVILEGES { PrivilegeCount: 1, Privileges: [right] };
            AdjustTokenPrivileges(token, 0, &change, 0, std::ptr::null_mut(), std::ptr::null_mut());
            CloseHandle(token);
        }
    }

    /// Runs in a program of its own, because hardening cannot be undone.
    #[test]
    fn others_cannot_read_its_memory() {
        if std::env::var_os("VEYL_TEST_HARDENED").is_some() {
            super::harden();
            println!("ready");
            std::thread::sleep(std::time::Duration::from_secs(20));
            return;
        }
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["others_cannot_read_its_memory", "--nocapture"])
            .env("VEYL_TEST_HARDENED", "1")
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        act_like_an_ordinary_program();
        let open = |rights, pid| {
            // SAFETY: opens and closes a handle.
            unsafe {
                let handle = OpenProcess(rights, 0, pid);
                if handle.is_null() {
                    return Err(GetLastError());
                }
                CloseHandle(handle);
                Ok(())
            }
        };
        assert_eq!(open(PROCESS_VM_READ, std::process::id()), Ok(()), "the test itself works");
        let mut said = String::new();
        let mut out = std::io::BufReader::new(child.stdout.take().unwrap());
        while !said.contains("ready") {
            assert!(std::io::BufRead::read_line(&mut out, &mut said).unwrap() > 0);
        }
        let pid = child.id();
        let results =
            [PROCESS_VM_READ, PROCESS_VM_WRITE, PROCESS_CREATE_THREAD, PROCESS_DUP_HANDLE]
                .map(|rights| open(rights, pid));
        let visible = open(PROCESS_QUERY_LIMITED_INFORMATION, pid);
        let _ = child.kill();
        let _ = child.wait();
        assert_eq!(visible, Ok(()));
        assert_eq!(results, [Err(ERROR_ACCESS_DENIED); 4]);
    }
}
