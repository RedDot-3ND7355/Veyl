//! Copies of the vault files, as encrypted as the vaults themselves.

use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};

use crate::{
    format::{write_atomic, VaultFile},
    profile::remove_if_present,
    unix_now, Error, Id, ProfileInfo, Result, Secret, Vault, VaultDir,
};

const DAY: u64 = 24 * 60 * 60;
/// A new copy once the last one is this old. Less than a day, so that opening
/// Veyl each morning is enough even if it is a little earlier than yesterday.
const DUE: u64 = 20 * 60 * 60;
/// Of each profile: the newest ones, then one for each of the months before.
const NEWEST: usize = 10;
const MONTHS: usize = 12;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Backup {
    pub path: PathBuf,
    /// Unix seconds.
    pub made_at: u64,
}

impl VaultDir {
    /// The folder inside this one where backups always go.
    pub fn backup_folder(&self) -> PathBuf {
        self.root().join("backups")
    }

    /// Backups of a profile in `folder`, newest first. None if the folder
    /// cannot be read, as when a USB drive is not plugged in.
    pub fn backups(&self, id: Id, folder: &Path) -> Vec<Backup> {
        let start = format!("{id}-");
        let mut found: Vec<Backup> = fs::read_dir(folder)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|file| {
                let path = file.path();
                let name = path.file_name()?.to_str()?;
                let made_at = name.strip_prefix(&start)?.strip_suffix(".veyl")?.parse().ok()?;
                Some(Backup { path, made_at })
            })
            .collect();
        found.sort_by_key(|b| std::cmp::Reverse(b.made_at));
        found
    }

    /// Every backup in `folder`, of any profile, newest first.
    pub fn all_backups(&self, folder: &Path) -> Vec<(ProfileInfo, Backup)> {
        let mut found: Vec<_> = fs::read_dir(folder)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|file| self.look_at_backup(&file.path()).ok())
            .collect();
        found.sort_by_key(|(_, b)| std::cmp::Reverse(b.made_at));
        found
    }

    /// What can be told about a vault file without opening it.
    pub fn look_at_backup(&self, path: &Path) -> Result<(ProfileInfo, Backup)> {
        let info = ProfileInfo::from(&VaultFile::read(path)?.header);
        let named = path.file_stem().and_then(|n| n.to_str()?.rsplit_once('-')?.1.parse().ok());
        let made_at = match named {
            Some(at) => at,
            None => {
                let changed = fs::metadata(path)?.modified()?;
                changed.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
            }
        };
        Ok((info, Backup { path: path.to_owned(), made_at }))
    }

    /// Makes today's backup in `folder` if there is none yet.
    pub fn back_up_if_due(&self, id: Id, folder: &Path) -> Result<()> {
        let now = unix_now();
        let newest = self.backups(id, folder).first().map_or(0, |b| b.made_at);
        // One from the future means that the clock was wrong: do not wait for it.
        if newest <= now && now - newest < DUE {
            return Ok(());
        }
        self.back_up(id, folder)
    }

    /// Copies the vault as it is on disk now, and thins out old copies.
    pub fn back_up(&self, id: Id, folder: &Path) -> Result<()> {
        let bytes = fs::read(self.existing(id)?)?;
        // Never push out good backups with a copy of a damaged file.
        if VaultFile::parse(&bytes)?.header.id != id {
            return Err(Error::WrongBackup);
        }
        fs::create_dir_all(folder)?;
        write_atomic(&folder.join(format!("{id}-{}.veyl", unix_now())), &bytes)?;
        for old in spare(&self.backups(id, folder)) {
            remove_if_present(&old.path)?;
        }
        Ok(())
    }

    /// Removes every backup of a profile from `folder`.
    pub fn remove_backups(&self, id: Id, folder: &Path) -> Result<()> {
        self.backups(id, folder).iter().try_for_each(|b| remove_if_present(&b.path))
    }

    /// Puts a backup in place of the profile it was made of, or brings back a
    /// profile that is gone. `password` is the master password it had then.
    ///
    /// The vault being replaced is backed up first.
    pub fn restore(&self, backup: &Path, password: &Secret) -> Result<Vault> {
        let id = VaultFile::read(backup)?.header.id;
        // Opens it where it lies, so nothing is replaced unless it is good.
        drop(Vault::unlock(backup.to_owned(), password, self.kdf())?);
        let bytes = fs::read(backup)?;
        if self.vault_path(id).try_exists()? {
            self.back_up(id, &self.backup_folder())?;
        }
        write_atomic(&self.vault_path(id), &bytes)?;
        self.unlock(id, password)
    }
}

/// Which of these, newest first, are no longer worth keeping.
fn spare(backups: &[Backup]) -> Vec<&Backup> {
    let mut months = BTreeSet::new();
    backups
        .iter()
        .skip(NEWEST)
        .filter(|b| !(months.insert(b.made_at / (30 * DAY)) && months.len() <= MONTHS))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_backups_thin_out() {
        // Two years of daily backups, newest first.
        let all: Vec<Backup> = (0..730)
            .map(|i| Backup { path: PathBuf::new(), made_at: (20_000 - i) * DAY })
            .collect();
        let spare: BTreeSet<u64> = spare(&all).iter().map(|b| b.made_at).collect();
        let kept: Vec<u64> =
            all.iter().map(|b| b.made_at).filter(|at| !spare.contains(at)).collect();
        assert_eq!(kept.len(), NEWEST + MONTHS);
        assert_eq!(kept[..NEWEST], all[..NEWEST].iter().map(|b| b.made_at).collect::<Vec<_>>());
        // The month that the newest ones end in is cut short.
        assert!(kept[NEWEST + 1..]
            .windows(2)
            .all(|w| (20 * DAY..40 * DAY).contains(&(w[0] - w[1]))));
    }
}
