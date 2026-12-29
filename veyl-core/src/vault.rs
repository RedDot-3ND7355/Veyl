use std::{fmt, path::PathBuf};

use crate::{
    crypto::{self, KdfParams, SecretKey, WrappedKey},
    entry::Deleted,
    format::{self, Body, Header, VaultFile},
    profile::check_name,
    unix_now, Color, Entry, Error, Id, ProfileInfo, RecoveryCode, Result, Secret,
};

pub const MIN_PASSWORD_CHARS: usize = 10;

/// Deleted entries are kept this long.
pub const TRASH_DAYS: u64 = 30;

pub(crate) const PASSWORD_CONTEXT: &[u8] = b"veyl v1 password";
const RECOVERY_CONTEXT: &[u8] = b"veyl v1 recovery";

/// An unlocked vault. Changes stay in memory until [`Vault::save`]. Drop it
/// to lock: the key and every entry are wiped.
pub struct Vault {
    path: PathBuf,
    header: Header,
    key: SecretKey,
    kdf: KdfParams,
    body: Body,
    dirty: bool,
}

impl Vault {
    pub(crate) fn create(
        path: PathBuf,
        id: Id,
        name: &str,
        color: Color,
        password: &Secret,
        kdf: KdfParams,
    ) -> Result<Self> {
        let name = check_name(name)?;
        check_password(password)?;
        let key = crypto::random_key()?;
        let key_id = Id::random()?;
        let header = Header {
            id,
            name,
            color,
            created_at: unix_now(),
            revision: 1,
            key_id,
            password: wrap_password(&key, password, kdf, id, key_id)?,
            recovery: None,
        };
        let vault = Self { path, header, key, kdf, body: Body::default(), dirty: false };
        vault.write(&vault.header, &vault.key)?;
        Ok(vault)
    }

    pub(crate) fn unlock(path: PathBuf, password: &Secret, kdf: KdfParams) -> Result<Self> {
        let file = VaultFile::read(&path)?;
        let key = file
            .header
            .password
            .unwrap(password.expose(), b"", PASSWORD_CONTEXT, &file.header.slot_aad())?
            .ok_or(Error::WrongPassword)?;
        Self::from_file(path, file, key, kdf)
    }

    pub(crate) fn unlock_with_recovery(
        path: PathBuf,
        code: &RecoveryCode,
        kdf: KdfParams,
    ) -> Result<Self> {
        let file = VaultFile::read(&path)?;
        let slot = file.header.recovery.as_ref().ok_or(Error::NoRecoveryCode)?;
        let key = slot
            .unwrap(code.as_str(), b"", RECOVERY_CONTEXT, &file.header.slot_aad())?
            .ok_or(Error::WrongRecoveryCode)?;
        Self::from_file(path, file, key, kdf)
    }

    pub(crate) fn from_file(
        path: PathBuf,
        file: VaultFile,
        key: SecretKey,
        kdf: KdfParams,
    ) -> Result<Self> {
        let mut body = file.decrypt(&key)?;
        let kept = body.trash.len();
        let now = unix_now();
        body.trash.retain(|d| now.saturating_sub(d.deleted_at) < TRASH_DAYS * 24 * 60 * 60);
        // Written along with the next change.
        let dirty = body.trash.len() != kept;
        Ok(Self { path, header: file.header, key, kdf, body, dirty })
    }

    pub fn info(&self) -> ProfileInfo {
        ProfileInfo::from(&self.header)
    }

    pub fn entries(&self) -> &[Entry] {
        &self.body.entries
    }

    pub fn get(&self, id: Id) -> Option<&Entry> {
        self.body.entries.iter().find(|e| e.id == id)
    }

    /// Entries whose name, username, site or tags contain `query`.
    pub fn search<'a>(&'a self, query: &str) -> impl Iterator<Item = &'a Entry> {
        let query = query.trim().to_lowercase();
        self.body.entries.iter().filter(move |e| e.matches(&query))
    }

    pub fn add(&mut self, entry: Entry) -> Result<Id> {
        if self.get(entry.id).is_some() {
            return Err(Error::DuplicateEntry);
        }
        let id = entry.id;
        // Growing a Vec moves entries and leaves the old block unwiped, but
        // that block holds only pointers and ids: the text lives elsewhere.
        self.body.entries.push(entry);
        self.dirty = true;
        Ok(id)
    }

    /// Edits an entry and stamps its "updated" time. A password that this
    /// replaces is kept in [`Entry::previous_passwords`].
    pub fn update(&mut self, id: Id, edit: impl FnOnce(&mut Entry)) -> Result<()> {
        let entry = self.entry_mut(id)?;
        let (old, now) = (entry.password.clone(), unix_now());
        edit(entry);
        entry.id = id;
        entry.updated_at = now;
        entry.remember(old, now);
        self.dirty = true;
        Ok(())
    }

    /// Records a copy or autofill, for sorting by recent use.
    pub fn mark_used(&mut self, id: Id) -> Result<()> {
        self.entry_mut(id)?.last_used_at = Some(unix_now());
        self.dirty = true;
        Ok(())
    }

    /// Moves an entry to the trash, where it stays for [`TRASH_DAYS`].
    pub fn remove(&mut self, id: Id) -> Result<()> {
        let at = self.body.entries.iter().position(|e| e.id == id).ok_or(Error::EntryNotFound)?;
        let entry = self.body.entries.remove(at);
        self.body.trash.insert(0, Deleted { entry, deleted_at: unix_now() });
        self.dirty = true;
        Ok(())
    }

    /// Deleted entries, latest first.
    pub fn trash(&self) -> &[Deleted] {
        &self.body.trash
    }

    /// Takes an entry out of the trash.
    pub fn restore_entry(&mut self, id: Id) -> Result<()> {
        let at =
            self.body.trash.iter().position(|d| d.entry.id == id).ok_or(Error::EntryNotFound)?;
        let entry = self.body.trash.remove(at).entry;
        self.body.entries.push(entry);
        self.dirty = true;
        Ok(())
    }

    pub fn empty_trash(&mut self) {
        self.dirty |= !self.body.trash.is_empty();
        self.body.trash.clear();
    }

    /// Programs that this vault's owner has let in: see [`Vault::allow_browser`].
    pub fn browsers(&self) -> &[String] {
        &self.body.browsers
    }

    /// Lets a program ask for logins while this vault is open.
    pub fn allow_browser(&mut self, program: &str) {
        if !self.body.browsers.iter().any(|b| b == program) {
            self.body.browsers.push(program.to_owned());
            self.dirty = true;
        }
    }

    pub fn forget_browsers(&mut self) {
        self.dirty |= !self.body.browsers.is_empty();
        self.body.browsers.clear();
    }

    fn entry_mut(&mut self, id: Id) -> Result<&mut Entry> {
        self.body.entries.iter_mut().find(|e| e.id == id).ok_or(Error::EntryNotFound)
    }

    pub fn rename(&mut self, name: &str) -> Result<()> {
        self.header.name = check_name(name)?;
        self.dirty = true;
        Ok(())
    }

    pub fn set_color(&mut self, color: Color) {
        self.header.color = color;
        self.dirty = true;
    }

    /// True while there are changes that [`Vault::save`] has not written.
    pub fn is_dirty(&self) -> bool {
        self.dirty
    }

    /// Writes pending changes. On any error the file on disk is untouched and
    /// the changes stay in memory.
    ///
    /// Returns [`Error::Conflict`] if something else saved this vault since it
    /// was opened. This catches mistakes; it is not a lock between processes.
    pub fn save(&mut self) -> Result<()> {
        if !self.dirty {
            return Ok(());
        }
        let mut header = self.header.clone();
        header.revision += 1;
        self.check_unchanged()?;
        self.write(&header, &self.key)?;
        self.header = header;
        self.dirty = false;
        Ok(())
    }

    /// Sets a new master password and saves.
    ///
    /// The vault gets a fresh key, so an old copy of the file plus the old
    /// password cannot open anything saved from now on. That also turns off
    /// PIN unlock until it is set up again. If the vault had a recovery code,
    /// the old one stops working and its replacement is returned.
    #[must_use = "a returned recovery code replaces the old one and must be shown"]
    pub fn change_password(&mut self, new: &Secret) -> Result<Option<RecoveryCode>> {
        check_password(new)?;
        let key = crypto::random_key()?;
        let mut header = self.header.clone();
        header.key_id = Id::random()?;
        header.revision += 1;
        header.password = wrap_password(&key, new, self.kdf, header.id, header.key_id)?;
        let code = match header.recovery {
            Some(_) => {
                let code = RecoveryCode::generate()?;
                header.recovery = Some(self.wrap_recovery(&key, &code, &header)?);
                Some(code)
            }
            None => None,
        };
        self.check_unchanged()?;
        self.write(&header, &key)?;
        self.header = header;
        self.key = key;
        self.dirty = false;
        Ok(code)
    }

    /// Makes a recovery code, replacing any earlier one, and saves.
    #[must_use = "the code is shown once and never stored"]
    pub fn create_recovery_code(&mut self) -> Result<RecoveryCode> {
        let code = RecoveryCode::generate()?;
        let slot = self.wrap_recovery(&self.key, &code, &self.header)?;
        let before = self.header.recovery.replace(slot);
        self.commit_recovery(before)?;
        Ok(code)
    }

    pub fn has_recovery_code(&self) -> bool {
        self.header.recovery.is_some()
    }

    pub fn remove_recovery_code(&mut self) -> Result<()> {
        let before = self.header.recovery.take();
        self.commit_recovery(before)
    }

    fn commit_recovery(&mut self, before: Option<WrappedKey>) -> Result<()> {
        let was_dirty = std::mem::replace(&mut self.dirty, true);
        self.save().inspect_err(|_| {
            self.header.recovery = before;
            self.dirty = was_dirty;
        })
    }

    fn wrap_recovery(
        &self,
        key: &SecretKey,
        code: &RecoveryCode,
        h: &Header,
    ) -> Result<WrappedKey> {
        WrappedKey::wrap(key, code.as_str(), b"", self.kdf, RECOVERY_CONTEXT, &h.slot_aad())
    }

    fn check_unchanged(&self) -> Result<()> {
        let disk = VaultFile::read(&self.path)?.header;
        if disk.id != self.header.id
            || disk.revision != self.header.revision
            || disk.key_id != self.header.key_id
        {
            return Err(Error::Conflict);
        }
        Ok(())
    }

    fn write(&self, header: &Header, key: &SecretKey) -> Result<()> {
        format::write_atomic(&self.path, &format::encode(header, &self.body, key)?)
    }

    pub(crate) fn header(&self) -> &Header {
        &self.header
    }

    pub(crate) fn key(&self) -> &SecretKey {
        &self.key
    }

    pub(crate) fn kdf(&self) -> KdfParams {
        self.kdf
    }
}

impl fmt::Debug for Vault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Vault").field("id", &self.header.id).finish_non_exhaustive()
    }
}

fn check_password(password: &Secret) -> Result<()> {
    if password.expose().chars().count() < MIN_PASSWORD_CHARS {
        return Err(Error::PasswordTooShort(MIN_PASSWORD_CHARS));
    }
    Ok(())
}

fn wrap_password(
    key: &SecretKey,
    password: &Secret,
    kdf: KdfParams,
    id: Id,
    key_id: Id,
) -> Result<WrappedKey> {
    let mut aad = [0; 32];
    aad[..16].copy_from_slice(id.as_bytes());
    aad[16..].copy_from_slice(key_id.as_bytes());
    WrappedKey::wrap(key, password.expose(), b"", kdf, PASSWORD_CONTEXT, &aad)
}
