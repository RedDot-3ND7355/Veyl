//! Moving logins in and out of Veyl as CSV files.
//!
//! [`Import::read`] reads an export from Chrome, Edge, Firefox, Bitwarden,
//! 1Password, KeePassXC, Veyl itself, or any CSV file whose first row names its
//! columns. Nothing is saved then: each login is compared with the vault, and
//! the caller shows the list before [`Import::apply`].
//!
//! [`Vault::export_csv`] writes the opposite. Both files hold passwords in plain
//! text: the app must say so, and ask for the master password before exporting.

use zeroize::Zeroizing;

use crate::{site_of, CustomField, Entry, Error, Id, Result, Secret, Vault};

/// Larger files are refused: a password list this size is not a password list.
pub const MAX_IMPORT_BYTES: usize = 64 << 20;

/// Label of the custom field that holds a 2FA key Veyl can't use, kept as it was.
pub const TWO_FACTOR_LABEL: &str = "2FA key";

/// The app a file seems to come from, judged by its column names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// Chrome and Edge write the same file.
    ChromeOrEdge,
    Firefox,
    Bitwarden,
    OnePassword,
    KeePassXc,
    Veyl,
    Other,
}

impl Source {
    pub fn name(self) -> &'static str {
        match self {
            Self::ChromeOrEdge => "Chrome or Edge",
            Self::Firefox => "Firefox",
            Self::Bitwarden => "Bitwarden",
            Self::OnePassword => "1Password",
            Self::KeePassXc => "KeePassXC",
            Self::Veyl => "Veyl",
            Self::Other => "a CSV file",
        }
    }
}

/// How a login from the file compares with what is already saved.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    New,
    /// Same site, username and password as this entry.
    AlreadySaved(Id),
    /// Same site and username as this entry, another password.
    NewPassword(Id),
    /// The same login appears earlier in the file, at this line.
    Repeated(usize),
}

/// What to do with one login of the file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Add,
    /// Give this entry the file's password; the old one is kept in its history.
    UpdatePassword(Id),
    Skip,
}

/// One login found in the file.
#[derive(Debug)]
pub struct Incoming {
    pub entry: Entry,
    /// Line of the file where it starts, from 1.
    pub line: usize,
    pub status: Status,
}

impl Incoming {
    /// New logins are added and changed passwords updated; copies are skipped.
    pub fn suggested(&self) -> Action {
        match self.status {
            Status::New => Action::Add,
            Status::NewPassword(id) => Action::UpdatePassword(id),
            Status::AlreadySaved(_) | Status::Repeated(_) => Action::Skip,
        }
    }
}

/// A row of the file that is not a login.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Skipped {
    pub line: usize,
    pub reason: &'static str,
}

/// A read file, not yet saved anywhere.
#[derive(Debug)]
pub struct Import {
    pub source: Source,
    pub logins: Vec<Incoming>,
    pub skipped: Vec<Skipped>,
}

/// What [`Import::apply`] did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Applied {
    pub added: usize,
    pub updated: usize,
}

impl Import {
    /// Reads a CSV export and compares each login with `vault`. The vault is
    /// not changed.
    pub fn read(file: &[u8], vault: &Vault) -> Result<Self> {
        if file.len() > MAX_IMPORT_BYTES {
            return Err(Error::Import("the file is too large"));
        }
        let text = std::str::from_utf8(file)
            .map_err(|_| Error::Import("the file is not text in UTF-8, as password exports are"))?;
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        let mut rows = parse_csv(text)?.into_iter();
        let (_, header) = rows.next().ok_or(Error::Import("the file is empty"))?;
        let columns = Columns::find(&header)?;

        let mut import = Self { source: columns.source, logins: Vec::new(), skipped: Vec::new() };
        // Site and username of the file's logins so far, for repeats.
        let mut seen: Vec<(Key, usize)> = Vec::new();
        for (line, row) in rows {
            if row.iter().all(|f| f.trim().is_empty()) {
                continue;
            }
            let entry = match columns.entry(&row) {
                Ok(entry) => entry,
                Err(reason) => {
                    import.skipped.push(Skipped { line, reason });
                    continue;
                }
            };
            let key = Key::of(&entry);
            let status = match seen.iter().find(|(k, _)| k.same_login(&key)) {
                Some((_, first)) => Status::Repeated(*first),
                None => compare(&entry, &key, vault),
            };
            seen.push((key, line));
            import.logins.push(Incoming { entry, line, status });
        }
        Ok(import)
    }

    /// Saves what `choose` picks for each login into `vault`, then saves the
    /// vault. Nothing is saved if that fails.
    pub fn apply(self, vault: &mut Vault, choose: impl Fn(&Incoming) -> Action) -> Result<Applied> {
        let mut done = Applied::default();
        for item in self.logins {
            match choose(&item) {
                Action::Add => {
                    vault.add(item.entry)?;
                    done.added += 1;
                }
                Action::UpdatePassword(id) => {
                    let password = item.entry.password.clone();
                    vault.update(id, |e| e.password = password)?;
                    done.updated += 1;
                }
                Action::Skip => {}
            }
        }
        vault.save()?;
        Ok(done)
    }
}

fn compare(entry: &Entry, key: &Key, vault: &Vault) -> Status {
    let mut changed = None;
    for saved in vault.entries() {
        if Key::of(saved).same_login(key) {
            if saved.password == entry.password {
                return Status::AlreadySaved(saved.id());
            }
            changed.get_or_insert(saved.id());
        }
    }
    changed.map_or(Status::New, Status::NewPassword)
}

/// What makes two logins the same: the site's host and the username, ignoring
/// case, `https://`, `www.` and the page.
struct Key {
    site: String,
    username: String,
}

impl Key {
    fn of(entry: &Entry) -> Self {
        let url = entry.url.trim();
        let full = if url.contains("://") { url.to_owned() } else { format!("https://{url}") };
        let site = match site_of(&full) {
            Some((site, _)) => site.trim_start_matches("http://").to_owned(),
            None => url.to_owned(),
        };
        Self { site: site.to_lowercase(), username: entry.username.trim().to_lowercase() }
    }

    fn same_login(&self, other: &Self) -> bool {
        // Without a site or a username there is nothing to tell logins apart.
        !(self.site.is_empty() && self.username.is_empty())
            && self.site == other.site
            && self.username == other.username
    }
}

/// Where each field is, in one file's columns.
struct Columns {
    source: Source,
    title: Option<usize>,
    url: Option<usize>,
    username: Option<usize>,
    password: Option<usize>,
    notes: Option<usize>,
    tags: Option<usize>,
    /// KeePassXC groups and Bitwarden folders, kept as tags.
    group: Option<usize>,
    favorite: Option<usize>,
    totp: Option<usize>,
    /// Bitwarden and Veyl: `label: value`, one per line.
    fields: Option<usize>,
    /// Bitwarden: `login`, `note`, `card` or `identity`.
    kind: Option<usize>,
}

impl Columns {
    fn find(header: &[Zeroizing<String>]) -> Result<Self> {
        let names: Vec<String> =
            header.iter().map(|h| h.trim().to_lowercase().replace(['_', '-'], " ")).collect();
        let col = |options: &[&str]| options.iter().find_map(|o| names.iter().position(|n| n == o));
        let has = |name: &str| names.iter().any(|n| n == name);

        let source = if has("login uri") || has("login password") {
            Source::Bitwarden
        } else if has("httprealm") || has("formactionorigin") {
            Source::Firefox
        } else if has("group") && has("last modified") {
            Source::KeePassXc
        } else if has("otpauth") || (has("archived") && has("title")) {
            Source::OnePassword
        } else if has("fields") && has("name") && has("note") {
            Source::Veyl
        } else if names == ["name", "url", "username", "password", "note"]
            || names == ["name", "url", "username", "password"]
        {
            Source::ChromeOrEdge
        } else {
            Source::Other
        };

        let columns = Self {
            source,
            title: col(&["name", "title", "account", "item", "service", "site name"]),
            url: col(&[
                "login uri",
                "url",
                "website",
                "web site",
                "uri",
                "address",
                "login url",
                "site",
                "web address",
            ]),
            username: col(&[
                "login username",
                "username",
                "user name",
                "login",
                "user",
                "email",
                "e mail",
                "email address",
                "login name",
            ]),
            password: col(&["login password", "password", "pass", "passwd"]),
            notes: col(&["notes", "note", "comments", "comment", "extra", "description"]),
            tags: col(&["tags", "tag", "labels"]),
            group: col(&["group", "folder", "category"]),
            favorite: col(&["favorite", "favourite", "starred"]),
            totp: col(&["login totp", "totp", "otpauth", "otp", "one time password", "2fa"]),
            fields: col(&["fields"]),
            kind: (source == Source::Bitwarden).then(|| col(&["type"])).flatten(),
        };
        if columns.password.is_none() {
            return Err(Error::Import("its first row does not name a password column"));
        }
        if columns.url.is_none() && columns.title.is_none() && columns.username.is_none() {
            return Err(Error::Import("its first row names no site, title or username column"));
        }
        Ok(columns)
    }

    fn entry(&self, row: &[Zeroizing<String>]) -> std::result::Result<Entry, &'static str> {
        let get = |at: Option<usize>| at.and_then(|i| row.get(i)).map_or("", |f| f.trim());
        let kind = get(self.kind);
        if !kind.is_empty() && kind != "login" && kind != "note" {
            return Err("not a login (a card or identity)");
        }
        let group = get(self.group);
        if self.source == Source::KeePassXc && is_recycle_bin(group) {
            return Err("in KeePassXC's recycle bin");
        }

        let (url, username) = (get(self.url), get(self.username));
        let password = at_raw(row, self.password);
        let notes = at_raw(row, self.notes);
        if url.is_empty() && username.is_empty() && password.is_empty() && notes.trim().is_empty() {
            return Err("no site, username, password or notes");
        }

        let mut title = get(self.title).to_owned();
        let site =
            site_of(&if url.contains("://") { url.into() } else { format!("https://{url}") });
        if title.is_empty() {
            title = match (&site, username) {
                (Some((_, name)), _) if !url.is_empty() => name.clone(),
                (_, user) if !user.is_empty() => user.to_owned(),
                _ => "Imported login".to_owned(),
            };
        }

        let mut entry = Entry::try_new(title).map_err(|_| "the system could not make an id")?;
        entry.username = username.to_owned();
        entry.password = Secret::new(password);
        // A page address becomes the site Veyl fills on; anything else, such
        // as an app's `android://` link, is kept as it was.
        entry.url = match &site {
            Some((saved, _)) if url.starts_with("http") || !url.contains("://") => saved.clone(),
            _ => url.to_owned(),
        };
        if url.is_empty() {
            entry.url.clear();
        }
        entry.notes = Secret::new(notes.trim_end());
        entry.favorite = matches!(
            get(self.favorite).to_lowercase().as_str(),
            "1" | "true" | "yes" | "y" | "x" | "*"
        );
        entry.tags = tags(get(self.tags));
        if let Some(tag) = group_tag(group) {
            if !entry.tags.contains(&tag) {
                entry.tags.push(tag);
            }
        }
        for line in at_raw(row, self.fields).lines() {
            let (label, value) = line.split_once(": ").unwrap_or((line, ""));
            if !label.trim().is_empty() {
                entry.custom_fields.push(CustomField {
                    label: label.trim().to_owned(),
                    value: Secret::new(value),
                    hidden: true,
                });
            }
        }
        let totp = get(self.totp);
        if crate::totp::Totp::parse(totp).is_ok() {
            entry.totp = Secret::new(totp);
        } else if !totp.is_empty()
            && !entry.custom_fields.iter().any(|f| f.label == TWO_FACTOR_LABEL)
        {
            // Such as Steam's codes: kept, though Veyl shows no code for it.
            entry.custom_fields.push(CustomField {
                label: TWO_FACTOR_LABEL.to_owned(),
                value: Secret::new(totp),
                hidden: true,
            });
        }
        Ok(entry)
    }
}

/// A field as it was written, spaces included: they can be part of a password.
fn at_raw(row: &[Zeroizing<String>], at: Option<usize>) -> &str {
    at.and_then(|i| row.get(i)).map_or("", |f| f.as_str())
}

fn tags(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for tag in text.split([',', ';']).map(str::trim).filter(|t| !t.is_empty()) {
        if !out.iter().any(|t| t == tag) {
            out.push(tag.to_owned());
        }
    }
    out
}

/// The innermost group or folder, without KeePass's "Root".
fn group_tag(group: &str) -> Option<String> {
    let last = group.rsplit(['/', '\\']).map(str::trim).find(|p| !p.is_empty())?;
    (!last.eq_ignore_ascii_case("root")).then(|| last.to_owned())
}

fn is_recycle_bin(group: &str) -> bool {
    group.split(['/', '\\']).any(|p| p.trim().eq_ignore_ascii_case("recycle bin"))
}

/// Rows of a CSV file (RFC 4180, with `,` or `;` between fields), each with the
/// line it starts on. Every field is wiped from memory when dropped.
fn parse_csv(text: &str) -> Result<Vec<(usize, Vec<Zeroizing<String>>)>> {
    let first_line = text.lines().next().unwrap_or("");
    // Some apps and spreadsheets in Europe use `;`.
    let comma =
        if first_line.matches(';').count() > first_line.matches(',').count() { ';' } else { ',' };

    let mut rows = Vec::new();
    let mut row: Vec<Zeroizing<String>> = Vec::new();
    let mut field = Zeroizing::new(String::new());
    let (mut line, mut row_line) = (1, 1);
    let (mut quoted, mut was_quoted) = (false, false);
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if quoted {
            match c {
                '"' if chars.peek() == Some(&'"') => {
                    chars.next();
                    field.push('"');
                }
                '"' => quoted = false,
                '\n' => {
                    line += 1;
                    field.push('\n');
                }
                // Line breaks inside a field are kept as `\n`.
                '\r' if chars.peek() == Some(&'\n') => {}
                c => field.push(c),
            }
            continue;
        }
        match c {
            '"' if field.trim().is_empty() && !was_quoted => {
                field.clear();
                quoted = true;
                was_quoted = true;
            }
            c if c == comma => {
                row.push(std::mem::take(&mut field));
                was_quoted = false;
            }
            '\r' if chars.peek() == Some(&'\n') => {}
            '\n' | '\r' => {
                row.push(std::mem::take(&mut field));
                rows.push((row_line, std::mem::take(&mut row)));
                was_quoted = false;
                line += 1;
                row_line = line;
            }
            // Text after a closing quote, such as `"a"b`: kept, as spreadsheets do.
            c => field.push(c),
        }
    }
    if quoted {
        return Err(Error::Import("a quoted field is never closed"));
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        rows.push((row_line, row));
    }
    Ok(rows)
}

/// Reads any bytes as an import file, without a vault to compare with.
#[cfg(feature = "fuzzing")]
pub(crate) fn fuzz(file: &[u8]) {
    let Ok(text) = std::str::from_utf8(file) else { return };
    let Ok(rows) = parse_csv(text) else { return };
    let mut rows = rows.into_iter();
    let Some((_, header)) = rows.next() else { return };
    let Ok(columns) = Columns::find(&header) else { return };
    for (_, row) in rows {
        let _ = columns.entry(&row);
    }
}

/// Columns of [`Vault::export_csv`]. Chrome and Edge read the first five.
const EXPORT_COLUMNS: [&str; 9] =
    ["name", "url", "username", "password", "note", "tags", "favorite", "fields", "totp"];

impl Vault {
    /// Every entry as CSV, passwords in plain text, in a form Veyl, Chrome,
    /// Edge and most password managers can import. Custom fields are kept as
    /// `label: value` lines; old passwords and the trash are left out.
    pub fn export_csv(&self) -> Zeroizing<String> {
        let mut out = Zeroizing::new(EXPORT_COLUMNS.join(","));
        out.push_str("\r\n");
        for e in self.entries() {
            let fields: Zeroizing<String> = Zeroizing::new(
                e.custom_fields
                    .iter()
                    .map(|f| format!("{}: {}", f.label, f.value.expose()))
                    .collect::<Vec<_>>()
                    .join("\n"),
            );
            let favorite = if e.favorite { "1" } else { "" };
            let tags = e.tags.join(", ");
            let cells: [&str; 9] = [
                &e.title,
                &e.url,
                &e.username,
                e.password.expose(),
                e.notes.expose(),
                &tags,
                favorite,
                &fields,
                e.totp.expose(),
            ];
            for (i, cell) in cells.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write_cell(&mut out, cell);
            }
            out.push_str("\r\n");
        }
        out
    }

    /// Whether `password` is this vault's master password, for asking again
    /// before something sensitive such as an export. Takes as long as unlocking.
    pub fn confirm_password(&self, password: &Secret) -> Result<()> {
        let header = self.header();
        header
            .password
            .unwrap(password.expose(), b"", crate::vault::PASSWORD_CONTEXT, &header.slot_aad())?
            .map(|_| ())
            .ok_or(Error::WrongPassword)
    }
}

fn write_cell(out: &mut String, cell: &str) {
    if cell.contains([',', ';', '"', '\n', '\r']) || cell.starts_with(' ') || cell.ends_with(' ') {
        out.push('"');
        out.push_str(&cell.replace('"', "\"\""));
        out.push('"');
    } else {
        out.push_str(cell);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(text: &str) -> Vec<Vec<String>> {
        parse_csv(text)
            .unwrap()
            .into_iter()
            .map(|(_, r)| r.iter().map(|f| f.as_str().to_owned()).collect())
            .collect()
    }

    #[test]
    fn csv_quotes_breaks_and_separators() {
        assert_eq!(
            rows("a,b,c\r\n\"x, y\",\"say \"\"hi\"\"\",\"two\r\nlines\"\nlast,,\n"),
            [vec!["a", "b", "c"], vec!["x, y", "say \"hi\"", "two\nlines"], vec!["last", "", ""],]
        );
        assert_eq!(rows("a;b\n1;\"2;3\""), [vec!["a", "b"], vec!["1", "2;3"]]);
        assert_eq!(rows("no newline at the end"), [vec!["no newline at the end"]]);
        assert!(parse_csv("a,\"never closed\n").is_err());
    }

    #[test]
    fn line_numbers_count_breaks_inside_fields() {
        let lines: Vec<usize> =
            parse_csv("h\n\"a\nb\nc\"\nnext\n").unwrap().iter().map(|(l, _)| *l).collect();
        assert_eq!(lines, [1, 2, 5]);
    }

    #[test]
    fn groups_become_tags() {
        assert_eq!(group_tag("Root/Email/Work"), Some("Work".into()));
        assert_eq!(group_tag("Root"), None);
        assert_eq!(group_tag(""), None);
        assert!(is_recycle_bin("Root/Recycle Bin"));
        assert_eq!(tags("a, b;a ,, c"), ["a", "b", "c"]);
    }

    #[test]
    fn cells_are_quoted_only_when_needed() {
        let mut out = String::new();
        for cell in ["plain", "a,b", "say \"hi\"", " padded", "two\nlines"] {
            write_cell(&mut out, cell);
            out.push('|');
        }
        assert_eq!(out, "plain|\"a,b\"|\"say \"\"hi\"\"\"|\" padded\"|\"two\nlines\"|");
    }
}
