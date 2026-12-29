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
}

impl Checks {
    /// Starts checking every password not checked yet, unless a check is
    /// running or failed a short while ago. Returns why the last one failed,
    /// once, so it can be said.
    pub fn poll(&mut self, ctx: &Context, vault: &Vault, health: &mut Health) -> Option<String> {
        let mut problem = None;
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
                        problem = Some(why);
                    }
                    Err(mpsc::TryRecvError::Empty) => return problem,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        self.answers = None;
                        self.waiting.clear();
                        break;
                    }
                }
            }
        }
        if self.failed_at.is_some_and(|at| at.elapsed() < RETRY) {
            return problem;
        }
        let todo: Vec<(Id, Lookup)> = vault
            .entries()
            .iter()
            .filter(|e| !e.password.is_empty() && !health.breach_checked(e.id()))
            .map(|e| (e.id(), Lookup::new(&e.password)))
            .collect();
        if todo.is_empty() {
            return problem;
        }
        let (send, answers) = mpsc::channel();
        self.waiting = todo.iter().map(|(id, _)| *id).collect();
        self.answers = Some(answers);
        let ctx = ctx.clone();
        let spawned = std::thread::Builder::new()
            .name("breach check".into())
            .spawn(move || check(todo, &send, &ctx));
        if spawned.is_err() {
            self.answers = None;
            self.failed_at = Some(Instant::now());
        }
        problem
    }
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
