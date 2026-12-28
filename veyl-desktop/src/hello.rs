//! The real Windows Hello behind [`veyl_core::hello`].

pub use imp::{available, Hello};

#[cfg(windows)]
mod imp {
    use std::{
        sync::{
            atomic::{AtomicBool, Ordering},
            Arc, OnceLock,
        },
        time::Duration,
    };

    use veyl_core::{hello::Signer, Error, Result};
    use windows::{
        core::{Array, HSTRING},
        Security::{
            Credentials::{
                KeyCredential, KeyCredentialCreationOption, KeyCredentialManager,
                KeyCredentialRetrievalResult, KeyCredentialStatus,
            },
            Cryptography::CryptographicBuffer,
        },
    };
    use zeroize::Zeroizing;

    /// Whether this person has set Windows Hello up. Asked once.
    pub fn available() -> bool {
        static KNOWN: OnceLock<bool> = OnceLock::new();
        *KNOWN.get_or_init(|| {
            // Away from the UI thread, which must not wait on such calls.
            let ask = || KeyCredentialManager::IsSupportedAsync()?.join();
            std::thread::spawn(move || ask().unwrap_or(false)).join().unwrap_or(false)
        })
    }

    pub struct Hello;

    impl Signer for Hello {
        fn create(&self, name: &str) -> Result<()> {
            let _front = KeepInFront::start();
            let ask = || {
                let how = KeyCredentialCreationOption::ReplaceExisting;
                KeyCredentialManager::RequestCreateAsync(&HSTRING::from(name), how)?.join()
            };
            credential(ask()).map(drop)
        }

        fn sign(&self, name: &str, challenge: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
            let _front = KeepInFront::start();
            let find = || KeyCredentialManager::OpenAsync(&HSTRING::from(name))?.join();
            let key = credential(find())?;
            let sign = || {
                let input = CryptographicBuffer::CreateFromByteArray(challenge)?;
                let answer = key.RequestSignAsync(&input)?.join()?;
                if answer.Status()? != KeyCredentialStatus::Success {
                    return Ok(None);
                }
                let mut bytes = Array::new();
                CryptographicBuffer::CopyToByteArray(&answer.Result()?, &mut bytes)?;
                Ok(Some(Zeroizing::new(bytes.to_vec())))
            };
            let signed: windows::core::Result<_> = sign();
            signed.ok().flatten().filter(|s| !s.is_empty()).ok_or(Error::HelloFailed)
        }

        fn delete(&self, name: &str) -> Result<()> {
            let ask = || KeyCredentialManager::DeleteAsync(&HSTRING::from(name))?.join();
            // One that is already gone is an error to Windows, but not to us.
            let _: windows::core::Result<()> = ask();
            Ok(())
        }
    }

    fn credential(
        found: windows::core::Result<KeyCredentialRetrievalResult>,
    ) -> Result<KeyCredential> {
        let ok = |r: KeyCredentialRetrievalResult| {
            (r.Status().ok()? == KeyCredentialStatus::Success).then(|| r.Credential().ok())?
        };
        found.ok().and_then(ok).ok_or(Error::HelloFailed)
    }

    /// Windows tends to open this prompt behind the app that asked. Looks for
    /// it and brings it forward, once.
    struct KeepInFront(Arc<AtomicBool>);

    impl KeepInFront {
        fn start() -> Self {
            use windows_sys::{
                w,
                Win32::UI::WindowsAndMessaging::{FindWindowW, SetForegroundWindow},
            };
            let done = Arc::new(AtomicBool::new(false));
            let stop = done.clone();
            std::thread::spawn(move || {
                for _ in 0..50 {
                    if stop.load(Ordering::Relaxed) {
                        return;
                    }
                    // SAFETY: looks a window up by a constant name.
                    let prompt =
                        unsafe { FindWindowW(w!("Credential Dialog Xaml Host"), std::ptr::null()) };
                    if !prompt.is_null() {
                        // SAFETY: a stale handle is refused, nothing more.
                        unsafe { SetForegroundWindow(prompt) };
                        return;
                    }
                    std::thread::sleep(Duration::from_millis(100));
                }
            });
            Self(done)
        }
    }

    impl Drop for KeepInFront {
        fn drop(&mut self) {
            self.0.store(true, Ordering::Relaxed);
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use veyl_core::{hello::Signer, Error, Result};
    use zeroize::Zeroizing;

    pub fn available() -> bool {
        false
    }

    pub struct Hello;

    impl Signer for Hello {
        fn create(&self, _name: &str) -> Result<()> {
            Err(Error::HelloFailed)
        }
        fn sign(&self, _name: &str, _challenge: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
            Err(Error::HelloFailed)
        }
        fn delete(&self, _name: &str) -> Result<()> {
            Ok(())
        }
    }
}
