use std::collections::HashMap;

use crate::{Entry, Id, Secret};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Strength {
    Weak,
    Fair,
    Strong,
}

/// How hard a password is to guess. Knows common passwords, words, dates and
/// keyboard patterns, so "Password2024!" does not pass for strong.
/// Returns a level and a value from 0 to 1 for a meter.
pub fn strength(password: &Secret) -> (Strength, f32) {
    if password.is_empty() {
        return (Strength::Weak, 0.0);
    }
    let digits = zxcvbn::zxcvbn(password.expose(), &[]).guesses_log10();
    let level = match digits {
        d if d < 8.0 => Strength::Weak,
        d if d < 12.0 => Strength::Fair,
        _ => Strength::Strong,
    };
    (level, (digits / 18.0).clamp(0.03, 1.0) as f32)
}

/// Strength and reuse for a whole vault. Judging strength takes about a
/// millisecond per password, so results are kept until an entry changes.
#[derive(Default)]
pub struct Health {
    strengths: HashMap<Id, (Strength, f32)>,
    reused: Vec<Id>,
    /// Times seen in breaches, for each entry checked since its password
    /// last changed. Filled by the app, which does the network part.
    breached: HashMap<Id, u64>,
}

impl Health {
    pub fn check(entries: &[Entry]) -> Self {
        let mut health = Self::default();
        for entry in entries {
            health.strengths.insert(entry.id, strength(&entry.password));
        }
        health.find_reuse(entries);
        health
    }

    /// Call after adding, editing or removing the entry `changed`.
    pub fn update(&mut self, entries: &[Entry], changed: Id) {
        match entries.iter().find(|e| e.id == changed) {
            Some(entry) => self.strengths.insert(changed, strength(&entry.password)),
            None => self.strengths.remove(&changed),
        };
        // The password may be new: check it again.
        self.breached.remove(&changed);
        self.find_reuse(entries);
    }

    fn find_reuse(&mut self, entries: &[Entry]) {
        let mut by_password: HashMap<&str, Vec<Id>> = HashMap::new();
        for entry in entries.iter().filter(|e| !e.password.is_empty()) {
            by_password.entry(entry.password.expose()).or_default().push(entry.id);
        }
        self.reused = by_password.into_values().filter(|ids| ids.len() > 1).flatten().collect();
        self.reused.sort_unstable();
    }

    pub fn strength(&self, id: Id) -> (Strength, f32) {
        self.strengths.get(&id).copied().unwrap_or((Strength::Weak, 0.0))
    }

    pub fn is_reused(&self, id: Id) -> bool {
        self.reused.binary_search(&id).is_ok()
    }

    pub fn needs_attention(&self, id: Id) -> bool {
        self.strength(id).0 == Strength::Weak || self.is_reused(id) || self.times_breached(id) > 0
    }

    /// Records a breach check of `id`'s current password.
    pub fn set_breached(&mut self, id: Id, times: u64) {
        self.breached.insert(id, times);
    }

    /// Whether `id`'s current password was checked for breaches.
    pub fn breach_checked(&self, id: Id) -> bool {
        self.breached.contains_key(&id)
    }

    /// How often `id`'s password was seen in breaches; 0 if not checked.
    pub fn times_breached(&self, id: Id) -> u64 {
        self.breached.get(&id).copied().unwrap_or(0)
    }

    /// Forgets every breach result, as when the check is turned off.
    pub fn forget_breaches(&mut self) {
        self.breached.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guessable_passwords_are_not_strong() {
        for bad in ["", "sunflower22", "Password2024!", "qwertyuiop", "P@ssw0rd!"] {
            assert_eq!(strength(&Secret::new(bad)).0, Strength::Weak, "{bad}");
        }
        assert_eq!(strength(&Secret::new("tQ7#vLm2!xRz9&Kd4pWs")).0, Strength::Strong);
    }

    #[test]
    fn reuse_follows_edits() {
        let entry = |pw: &str| {
            let mut e = Entry::new("x");
            e.password = Secret::new(pw);
            e
        };
        let mut all = vec![entry("tQ7#vLm2!xRz9"), entry("tQ7#vLm2!xRz9"), entry(""), entry("")];
        let ids: Vec<_> = all.iter().map(Entry::id).collect();
        let mut health = Health::check(&all);
        assert!(health.is_reused(ids[0]) && health.is_reused(ids[1]));
        assert!(!health.is_reused(ids[2]), "blank passwords are not reuse");
        all[0].password = Secret::new("Wc8$hTn5^bJq3*Yv6");
        health.update(&all, ids[0]);
        assert!(!health.is_reused(ids[1]));
        assert!(!health.needs_attention(ids[0]));
    }

    #[test]
    fn breaches_are_forgotten_when_the_password_changes() {
        let mut e = Entry::new("x");
        e.password = Secret::new("Wc8$hTn5^bJq3*Yv6");
        let id = e.id;
        let mut all = vec![e];
        let mut health = Health::check(&all);
        assert!(!health.breach_checked(id) && !health.needs_attention(id));
        health.set_breached(id, 3861);
        assert!(health.needs_attention(id));
        assert_eq!(health.times_breached(id), 3861);
        all[0].password = Secret::new("tQ7#vLm2!xRz9&Kd4pWs");
        health.update(&all, id);
        assert!(!health.breach_checked(id) && !health.needs_attention(id));
        health.set_breached(id, 0);
        assert!(health.breach_checked(id) && !health.needs_attention(id));
        health.forget_breaches();
        assert!(!health.breach_checked(id));
    }
}
