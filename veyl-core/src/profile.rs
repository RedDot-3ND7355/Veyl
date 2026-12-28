use std::{
    fs, io,
    path::{Path, PathBuf},
};

use crate::{
    format::{Header, VaultFile},
    pin, Color, Error, Id, KdfParams, RecoveryCode, Result, Secret, Vault,
};

/// What can be known about a profile while it is locked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProfileInfo {
    pub id: Id,
    pub name: String,
    pub color: Color,
    pub created_at: u64,
    pub has_recovery_code: bool,
}

impl From<&Header> for ProfileInfo {
    fn from(h: &Header) -> Self {
        Self {
            id: h.id,
            name: h.name.clone(),
            color: h.color,
            created_at: h.created_at,
            has_recovery_code: h.recovery.is_some(),
        }
    }
}

/// Result of [`VaultDir::list`]. Unreadable files are reported, not hidden,
/// so a damaged vault never just vanishes from the lock screen.
#[derive(Debug)]
pub struct Listing {
    pub profiles: Vec<ProfileInfo>,
    pub damaged: Vec<(PathBuf, Error)>,
}

/// The folder that holds one encrypted file per profile.
#[derive(Clone, Debug)]
pub struct VaultDir {
    root: PathBuf,
    kdf: KdfParams,
}

impl VaultDir {
    /// Opens the folder, creating it if needed.
    pub fn open(root: impl Into<PathBuf>) -> Result<Self> {
        Self::open_with_kdf(root, KdfParams::default())
    }

    /// Like [`VaultDir::open`], with other costs for newly derived keys.
    pub fn open_with_kdf(root: impl Into<PathBuf>, kdf: KdfParams) -> Result<Self> {
        let root = root.into();
        let mut builder = fs::DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        builder.create(&root)?;
        Ok(Self { root, kdf })
    }

    /// Profiles, oldest first.
    pub fn list(&self) -> Result<Listing> {
        let mut out = Listing { profiles: Vec::new(), damaged: Vec::new() };
        for item in fs::read_dir(&self.root)? {
            let path = item?.path();
            if path.extension().is_none_or(|e| e != "veyl") {
                continue;
            }
            match VaultFile::read(&path) {
                // A copied or renamed file would open the wrong profile.
                Ok(f) if self.vault_path(f.header.id) != path => {
                    out.damaged
                        .push((path, Error::Damaged("file name does not match its profile")));
                }
                Ok(f) => out.profiles.push(ProfileInfo::from(&f.header)),
                Err(e) => out.damaged.push((path, e)),
            }
        }
        out.profiles.sort_by_key(|p| (p.created_at, p.name.to_lowercase(), p.id));
        Ok(out)
    }

    /// Makes a new, empty profile and returns it unlocked.
    pub fn create(&self, name: &str, color: Color, password: &Secret) -> Result<Vault> {
        let id = Id::random()?;
        Vault::create(self.vault_path(id), id, name, color, password, self.kdf)
    }

    /// Slow on purpose (up to a second or so). Call it off the UI thread.
    pub fn unlock(&self, id: Id, password: &Secret) -> Result<Vault> {
        Vault::unlock(self.existing(id)?, password, self.kdf)
    }

    /// After this, ask for a new master password and call
    /// [`Vault::change_password`].
    pub fn unlock_with_recovery(&self, id: Id, code: &RecoveryCode) -> Result<Vault> {
        Vault::unlock_with_recovery(self.existing(id)?, code, self.kdf)
    }

    /// Deletes a profile for good, along with its PIN data and its backups in
    /// this folder.
    pub fn delete(&self, id: Id, store: &dyn pin::DeviceStore) -> Result<()> {
        let path = self.existing(id)?;
        fs::remove_file(path)?;
        self.remove_backups(id, &self.backup_folder())?;
        remove_if_present(&self.hello_path(id))?;
        pin::disable(self, id, store)
    }

    pub(crate) fn existing(&self, id: Id) -> Result<PathBuf> {
        let path = self.vault_path(id);
        if path.try_exists()? {
            Ok(path)
        } else {
            Err(Error::ProfileNotFound)
        }
    }

    pub(crate) fn read(&self, id: Id) -> Result<(PathBuf, VaultFile)> {
        let path = self.existing(id)?;
        let file = VaultFile::read(&path)?;
        Ok((path, file))
    }

    pub(crate) fn kdf(&self) -> KdfParams {
        self.kdf
    }

    pub(crate) fn root(&self) -> &Path {
        &self.root
    }

    pub(crate) fn vault_path(&self, id: Id) -> PathBuf {
        self.root.join(format!("{id}.veyl"))
    }

    pub(crate) fn hello_path(&self, id: Id) -> PathBuf {
        self.root.join(format!("{id}.hello"))
    }

    pub(crate) fn pin_path(&self, id: Id) -> PathBuf {
        self.root.join(format!("{id}.pin"))
    }
}

pub(crate) fn remove_if_present(path: &Path) -> Result<()> {
    match fs::remove_file(path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e.into()),
        _ => Ok(()),
    }
}

pub(crate) fn check_name(name: &str) -> Result<String> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 64 || name.chars().any(char::is_control) {
        return Err(Error::BadProfileName);
    }
    Ok(name.to_owned())
}
