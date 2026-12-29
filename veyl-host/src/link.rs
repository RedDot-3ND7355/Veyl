//! The local connection between the helper and the app: a named pipe on
//! Windows, a socket file elsewhere.
//!
//! The app picks a random pipe name and token each time it starts, and leaves
//! them in a file only this user can read. The name cannot be guessed and
//! taken first by another user, and the token shows that a caller could read
//! the file.

use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        Arc,
    },
    thread,
};

use interprocess::local_socket::{prelude::*, ListenerOptions, Name, Stream};
use serde::{Deserialize, Serialize};

use crate::protocol::{self, Reply, Request};

#[derive(Serialize, Deserialize)]
struct Session {
    name: String,
    token: String,
}

#[derive(Serialize, Deserialize)]
struct Call {
    token: String,
    request: Request,
}

/// Where the app and helper meet. The same for every vault folder, because a
/// browser cannot tell the helper which one is in use.
pub fn dir() -> io::Result<PathBuf> {
    if let Some(dir) = std::env::var_os("VEYL_BROWSER_DIR") {
        return Ok(dir.into());
    }
    let base = dirs::data_local_dir().ok_or(io::ErrorKind::NotFound)?;
    Ok(base.join("Veyl").join("browser"))
}

fn session_file(dir: &Path) -> PathBuf {
    dir.join("session.json")
}

#[cfg(windows)]
fn socket_name(name: &str) -> io::Result<Name<'static>> {
    name.to_owned().to_ns_name::<interprocess::local_socket::GenericNamespaced>()
}

#[cfg(not(windows))]
fn socket_name(name: &str) -> io::Result<Name<'static>> {
    PathBuf::from(name).to_fs_name::<interprocess::local_socket::GenericFilePath>()
}

fn random_hex<const N: usize>() -> io::Result<String> {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).map_err(|_| io::Error::other("no random numbers"))?;
    Ok(hex::encode(bytes))
}

/// The app's end. Stops listening when dropped.
pub struct Server {
    dir: PathBuf,
    session: Session,
    stop: Arc<AtomicBool>,
}

/// More callers than this at once is not a browser.
const MAX_CALLERS: usize = 8;

impl Server {
    /// Calls `answer` for each request, from background threads. It also gets
    /// the caller's process id, where the system tells.
    pub fn start(
        dir: PathBuf,
        answer: impl Fn(Request, Option<u32>) -> Reply + Send + Sync + 'static,
    ) -> io::Result<Self> {
        let mut builder = fs::DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        builder.create(&dir)?;

        let id = random_hex::<8>()?;
        let name = if cfg!(windows) {
            format!("veyl-{id}")
        } else {
            clear_old_sockets(&dir);
            dir.join(format!("{id}.sock")).display().to_string()
        };
        let session = Session { name, token: random_hex::<32>()? };
        let listener = ListenerOptions::new().name(socket_name(&session.name)?).create_sync()?;
        // Written once we are listening, so a reader never finds nobody home.
        write_private(&session_file(&dir), &serde_json::to_vec(&session)?)?;

        let stop = Arc::new(AtomicBool::new(false));
        let (stopped, token) = (stop.clone(), session.token.clone());
        let answer = Arc::new(answer);
        let callers = Arc::new(AtomicUsize::new(0));
        thread::spawn(move || {
            for caller in listener.incoming() {
                if stopped.load(Ordering::Relaxed) {
                    return;
                }
                let Ok(mut caller) = caller else {
                    // Do not spin if the system keeps refusing.
                    thread::sleep(std::time::Duration::from_millis(50));
                    continue;
                };
                if callers.fetch_add(1, Ordering::Relaxed) >= MAX_CALLERS {
                    callers.fetch_sub(1, Ordering::Relaxed);
                    continue;
                }
                #[allow(clippy::unnecessary_cast)] // Not a u32 on every system.
                let pid = caller.peer_creds().ok().and_then(|c| c.pid()).map(|p| p as u32);
                let (token, answer, callers) = (token.clone(), answer.clone(), callers.clone());
                thread::spawn(move || {
                    // Without the token, hang up and say nothing.
                    if let Ok(Some(call)) = protocol::read::<Call>(&mut caller) {
                        if same(call.token.as_bytes(), token.as_bytes()) {
                            let _ = protocol::write(&mut caller, &answer(call.request, pid));
                            // Wait for the caller to hang up: on Windows,
                            // closing first can discard what it has not read.
                            let _ = io::Read::read(&mut caller, &mut [0]);
                        }
                    }
                    callers.fetch_sub(1, Ordering::Relaxed);
                });
            }
        });
        Ok(Self { dir, session, stop })
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        // Wakes the listener so that it sees the flag.
        let _ = socket_name(&self.session.name).and_then(Stream::connect);
        // A second Veyl may have replaced the file: leave that one alone.
        let file = session_file(&self.dir);
        let ours = fs::read(&file)
            .ok()
            .and_then(|b| serde_json::from_slice::<Session>(&b).ok())
            .is_some_and(|s| s.token == self.session.token);
        if ours {
            let _ = fs::remove_file(file);
        }
    }
}

/// Left behind if Veyl was killed. One in use by another Veyl is kept.
#[cfg_attr(windows, allow(dead_code))]
fn clear_old_sockets(dir: &Path) {
    for path in fs::read_dir(dir).into_iter().flatten().flatten().map(|f| f.path()) {
        let dead = path.extension().is_some_and(|e| e == "sock")
            && socket_name(&path.display().to_string()).and_then(Stream::connect).is_err();
        if dead {
            let _ = fs::remove_file(path);
        }
    }
}

fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0, |d, (x, y)| d | (x ^ y)) == 0
}

pub(crate) fn write_private(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    io::Write::write_all(&mut options.open(path)?, bytes)
}

/// Asks the running app. `None` if there is none.
pub fn ask(dir: &Path, request: Request) -> io::Result<Option<Reply>> {
    let Ok(bytes) = fs::read(session_file(dir)) else { return Ok(None) };
    let session: Session = serde_json::from_slice(&bytes)?;
    // The file outlives a crash, so nobody answering also means "not running".
    // Refused is different: an app run as administrator lets others read its
    // pipe but not write to it.
    let mut app = match socket_name(&session.name).and_then(Stream::connect) {
        Ok(app) => app,
        Err(e) if e.kind() == io::ErrorKind::PermissionDenied => return Err(e),
        Err(_) => return Ok(None),
    };
    protocol::write(&mut app, &Call { token: session.token, request })?;
    protocol::read(&mut app)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_only_callers_with_the_token() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("browser");
        assert!(ask(&dir, Request::Open).unwrap().is_none(), "nothing is running yet");

        let server = Server::start(dir.clone(), |r, pid| match r {
            _ if pid != Some(std::process::id()) => Reply::error("wrong caller"),
            Request::Open => Reply::Done,
            _ => Reply::Locked,
        })
        .unwrap();
        assert!(matches!(ask(&dir, Request::Open).unwrap(), Some(Reply::Done)));

        let file = session_file(&dir);
        let good = fs::read(&file).unwrap();
        let mut bad: Session = serde_json::from_slice(&good).unwrap();
        bad.token = "0".repeat(64);
        fs::write(&file, serde_json::to_vec(&bad).unwrap()).unwrap();
        assert!(!matches!(ask(&dir, Request::Open), Ok(Some(_))), "answered a wrong token");

        fs::write(&file, good).unwrap();
        for _ in 0..30 {
            assert!(matches!(ask(&dir, Request::Open).unwrap(), Some(Reply::Done)));
        }
        drop(server);
        assert!(!file.exists());
    }

    #[test]
    fn a_second_app_keeps_its_session_when_the_first_closes() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().to_path_buf();
        let first = Server::start(dir.clone(), |_, _| Reply::Locked).unwrap();
        let second = Server::start(dir.clone(), |_, _| Reply::Done).unwrap();
        drop(first);
        assert!(matches!(ask(&dir, Request::Open).unwrap(), Some(Reply::Done)));
        drop(second);
    }

    #[cfg(unix)]
    #[test]
    fn the_session_file_is_private() {
        use std::os::unix::fs::PermissionsExt;
        let tmp = tempfile::tempdir().unwrap();
        let _server = Server::start(tmp.path().into(), |_, _| Reply::Done).unwrap();
        let mode = fs::metadata(session_file(tmp.path())).unwrap().permissions().mode();
        assert_eq!(mode & 0o077, 0);
    }
}
