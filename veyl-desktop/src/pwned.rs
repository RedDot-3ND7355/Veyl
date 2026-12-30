//! The breach check's network part: the only code in Veyl that goes online,
//! and only once the person has turned it on in Settings.
//!
//! Each password becomes a [`Lookup`]; only its five-character prefix is sent
//! to the Pwned Passwords range API, with padding asked for so the size of the
//! answer says nothing either. The match is looked for here.

use std::{
    collections::{HashMap, HashSet},
    sync::{mpsc, Arc},
    time::{Duration, Instant},
};

use eframe::egui::Context;
use veyl_core::{breach::Lookup, Health, Id, Vault};

const RANGE: &str = "https://api.pwnedpasswords.com/range/";
/// After a failure, wait this long before trying again.
const RETRY: Duration = Duration::from_secs(10 * 60);

enum Answer {
    Seen(Id, Lookup, u64),
    Failed(String),
}

/// Checks running in the background for one open vault.
#[derive(Default)]
pub struct Checks {
    answers: Option<mpsc::Receiver<Answer>>,
    /// Entries sent off and not answered yet.
    waiting: HashSet<Id>,
    failed_at: Option<Instant>,
    /// When the last check that went through ended, in Unix seconds.
    done_at: Option<u64>,
    /// How many were found when that was last said.
    said: Option<usize>,
}

/// Something to tell the person, once.
#[derive(Debug, PartialEq, Eq)]
pub enum News {
    Failed(String),
    /// After the first check, and whenever the number found changes.
    Done {
        checked: usize,
        found: usize,
    },
}

/// How the check stands, for its line in Settings.
#[derive(Debug, PartialEq, Eq)]
pub enum Standing {
    Checking(usize),
    Failed,
    Done { checked: usize, found: usize, at: u64 },
}

impl Checks {
    /// Starts checking every password not checked yet, unless a check is
    /// running or failed a short while ago. Returns news of the last one.
    pub fn poll(&mut self, ctx: &Context, vault: &Vault, health: &mut Health) -> Option<News> {
        let mut news = None;
        if let Some(answers) = &self.answers {
            loop {
                match answers.try_recv() {
                    Ok(Answer::Seen(id, lookup, times)) => {
                        self.waiting.remove(&id);
                        // Only if the password is still the one checked.
                        let current = vault.get(id).map(|e| Lookup::new(&e.password));
                        if current.is_some_and(|c| c == lookup) {
                            health.set_breached(id, times);
                        }
                    }
                    Ok(Answer::Failed(why)) => {
                        self.failed_at = Some(Instant::now());
                        news = Some(News::Failed(why));
                    }
                    Err(mpsc::TryRecvError::Empty) => return news,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        self.answers = None;
                        self.waiting.clear();
                        if news.is_none() && self.failed_at.is_none() {
                            news = self.finished(vault, health);
                        }
                        break;
                    }
                }
            }
        }
        if self.failed_at.is_some_and(|at| at.elapsed() < RETRY) {
            return news;
        }
        let todo: Vec<(Id, Lookup)> = vault
            .entries()
            .iter()
            .filter(|e| !e.password.is_empty() && !health.breach_checked(e.id()))
            .map(|e| (e.id(), Lookup::new(&e.password)))
            .collect();
        if todo.is_empty() {
            return news;
        }
        self.failed_at = None;
        let (send, answers) = mpsc::channel();
        self.waiting = todo.iter().map(|(id, _)| *id).collect();
        self.answers = Some(answers);
        let ctx = ctx.clone();
        let spawned = std::thread::Builder::new()
            .name("breach check".into())
            .spawn(move || check(todo, &send, &ctx));
        if spawned.is_err() {
            self.answers = None;
            self.waiting.clear();
            self.failed_at = Some(Instant::now());
        }
        news
    }

    fn finished(&mut self, vault: &Vault, health: &Health) -> Option<News> {
        self.done_at = Some(now());
        let (checked, found) = counts(vault, health);
        if self.said == Some(found) {
            return None;
        }
        self.said = Some(found);
        Some(News::Done { checked, found })
    }

    /// Nothing before the first check has started.
    pub fn standing(&self, vault: &Vault, health: &Health) -> Option<Standing> {
        if !self.waiting.is_empty() {
            return Some(Standing::Checking(self.waiting.len()));
        }
        if self.failed_at.is_some() {
            return Some(Standing::Failed);
        }
        let (checked, found) = counts(vault, health);
        self.done_at.map(|at| Standing::Done { checked, found, at })
    }
}

/// Passwords checked, and of those, found in breaches.
fn counts(vault: &Vault, health: &Health) -> (usize, usize) {
    let checked = vault.entries().iter().filter(|e| !e.password.is_empty());
    let checked: Vec<Id> =
        checked.map(|e| e.id()).filter(|&id| health.breach_checked(id)).collect();
    let found = checked.iter().filter(|&&id| health.times_breached(id) > 0).count();
    (checked.len(), found)
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn check(todo: Vec<(Id, Lookup)>, send: &mpsc::Sender<Answer>, ctx: &Context) {
    let agent = agent();
    // Passwords sharing a prefix need one request.
    let mut by_prefix: HashMap<String, Vec<(Id, Lookup)>> = HashMap::new();
    for (id, lookup) in todo {
        by_prefix.entry(lookup.prefix().to_owned()).or_default().push((id, lookup));
    }
    for (prefix, lookups) in by_prefix {
        let answer = agent
            .get(format!("{RANGE}{prefix}"))
            .header("Add-Padding", "true")
            .call()
            .and_then(|mut r| r.body_mut().with_config().limit(4 << 20).read_to_string());
        let answer = match answer {
            Ok(answer) => answer,
            Err(e) => {
                let _ =
                    send.send(Answer::Failed(format!("The breach check could not connect: {e}")));
                ctx.request_repaint();
                return;
            }
        };
        for (id, lookup) in lookups {
            let times = lookup.times_seen(&answer);
            if send.send(Answer::Seen(id, lookup, times)).is_err() {
                // The vault was locked.
                return;
            }
        }
        ctx.request_repaint();
    }
}

// ring is deprecated in rustls only for lacking post-quantum key exchange,
// which five characters of a hash do not need. The other provider, aws-lc,
// would need CMake and a C compiler for every build.
#[allow(deprecated)]
fn agent() -> ureq::Agent {
    let tls = ureq::tls::TlsConfig::builder()
        .provider(ureq::tls::TlsProvider::Rustls)
        .unversioned_rustls_crypto_provider(Arc::new(rustls::crypto::ring::default_provider()))
        .build();
    ureq::Agent::config_builder()
        .tls_config(tls)
        .timeout_global(Some(Duration::from_secs(20)))
        // A plain name, nothing about the person or the computer.
        .user_agent("Veyl password manager")
        .build()
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Said after the first check, then only when the number found changes.
    #[test]
    fn news_comes_once_for_each_change() {
        use veyl_core::{Color, Entry, KdfParams, Secret, VaultDir};
        let files = tempfile::tempdir().unwrap();
        let dir = VaultDir::open_with_kdf(files.path(), KdfParams::MINIMUM).unwrap();
        let mut vault =
            dir.create("Sample", Color::new(1, 2, 3), &Secret::new("sample password")).unwrap();
        let mut ids = Vec::new();
        for name in ["One", "Two"] {
            let mut e = Entry::try_new(name).unwrap();
            e.password = Secret::new(format!("sample-{name}-pw"));
            ids.push(vault.add(e).unwrap());
        }
        let mut health = Health::check(vault.entries());
        let mut checks = Checks::default();
        assert_eq!(checks.standing(&vault, &health), None);

        ids.iter().for_each(|&id| health.set_breached(id, 0));
        let first = checks.finished(&vault, &health);
        assert_eq!(first, Some(News::Done { checked: 2, found: 0 }));
        assert_eq!(checks.finished(&vault, &health), None, "nothing changed");
        assert!(matches!(
            checks.standing(&vault, &health),
            Some(Standing::Done { checked: 2, found: 0, .. })
        ));

        health.set_breached(ids[1], 12);
        assert_eq!(checks.finished(&vault, &health), Some(News::Done { checked: 2, found: 1 }));
    }

    /// Goes online, so only when asked: cargo test -- --ignored
    #[test]
    #[ignore]
    fn a_famous_password_is_found() {
        let lookup = Lookup::new(&veyl_core::Secret::new("password"));
        let answer = agent()
            .get(format!("{RANGE}{}", lookup.prefix()))
            .header("Add-Padding", "true")
            .call()
            .unwrap()
            .body_mut()
            .read_to_string()
            .unwrap();
        assert!(lookup.times_seen(&answer) > 1_000_000);
    }
}
