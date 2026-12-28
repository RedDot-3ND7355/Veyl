//! Copies secrets and wipes them again after a while, or when Veyl closes.
//! Runs on its own thread, so wiping happens even if the window is hidden.

use std::{
    sync::mpsc::{self, RecvTimeoutError, Sender},
    thread::JoinHandle,
    time::{Duration, Instant},
};

use veyl_core::Secret;

pub struct Clipboard {
    jobs: Option<Sender<Job>>,
    thread: Option<JoinHandle<()>>,
}

struct Job {
    text: Secret,
    keep: Duration,
    reply: Sender<bool>,
}

impl Clipboard {
    pub fn new() -> Self {
        let (jobs, inbox) = mpsc::channel::<Job>();
        let thread = std::thread::spawn(move || {
            // On Linux the text lives only as long as this handle.
            let mut board: Option<arboard::Clipboard> = None;
            let mut pending: Option<(Secret, Instant)> = None;
            loop {
                let next = match &pending {
                    Some((_, at)) => {
                        inbox.recv_timeout(at.saturating_duration_since(Instant::now()))
                    }
                    None => inbox.recv().map_err(|_| RecvTimeoutError::Disconnected),
                };
                match next {
                    Ok(job) => {
                        if board.is_none() {
                            board = arboard::Clipboard::new().ok();
                        }
                        let ok = board.as_mut().is_some_and(|b| put(b, &job.text).is_ok());
                        if ok {
                            pending = Some((job.text, Instant::now() + job.keep));
                        }
                        let _ = job.reply.send(ok);
                    }
                    Err(stop) => {
                        if let (Some((text, _)), Some(b)) = (pending.take(), board.as_mut()) {
                            // Leave it alone if something else was copied since.
                            if b.get_text().is_ok_and(|now| Secret::new(now) == text) {
                                let _ = b.clear();
                            }
                        }
                        if stop == RecvTimeoutError::Disconnected {
                            return;
                        }
                    }
                }
            }
        });
        Self { jobs: Some(jobs), thread: Some(thread) }
    }

    /// False if the system clipboard could not be used.
    pub fn copy(&self, text: Secret, keep: Duration) -> bool {
        let (reply, answer) = mpsc::channel();
        let Some(jobs) = &self.jobs else { return false };
        jobs.send(Job { text, keep, reply }).is_ok()
            && answer.recv_timeout(Duration::from_secs(2)).unwrap_or(false)
    }
}

impl Drop for Clipboard {
    fn drop(&mut self) {
        self.jobs = None;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Asks the system to leave the text out of clipboard history and cloud sync.
fn put(board: &mut arboard::Clipboard, text: &Secret) -> Result<(), arboard::Error> {
    let set = board.set();
    #[cfg(windows)]
    let set = {
        use arboard::SetExtWindows;
        set.exclude_from_cloud().exclude_from_history().exclude_from_monitoring()
    };
    #[cfg(target_os = "macos")]
    let set = arboard::SetExtApple::exclude_from_history(set);
    #[cfg(target_os = "linux")]
    let set = arboard::SetExtLinux::exclude_from_history(set);
    set.text(text.expose())
}
