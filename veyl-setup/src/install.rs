//! What setup does, and undoes. Everything is for the current Windows account
//! only, so nothing needs administrator rights, and vaults are never touched:
//! they live in %LOCALAPPDATA%\Veyl, away from the program.
//!
//! Every place setup writes to comes from [`Places`], so that tests can use a
//! sandbox instead of the real Start menu and registry.

use std::{
    io::{self, Read},
    path::{Path, PathBuf},
    process::Command,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use crate::pack::{safe_name, Unpack};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// Veyl's files, packed by build.rs. Empty in a setup built without them.
pub static PAYLOAD: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/payload.deflate"));
pub const PAYLOAD_SIZE: &str = env!("VEYL_PAYLOAD_SIZE");

/// The copy of setup left in the install folder, for Installed apps.
pub const UNINSTALLER: &str = "Uninstall Veyl.exe";
/// What the setup before 1.0 left there instead.
const OLD_UNINSTALLER: &str = "uninstall.exe";
/// The names this setup wrote, so that uninstalling and updating remove only
/// Veyl's own files.
const LIST: &str = "files.txt";
/// Always Veyl's, even from a setup that kept no list.
const OURS: [&str; 3] = ["veyl.exe", "veyl-host.exe", "START-HERE.txt"];
const LINK: &str = "Veyl.lnk";
const HOST_FILE: &str = "app.veyl.host.json";

const UNINSTALL_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Veyl";
const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const APPROVED_KEY: &str =
    r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
const HOST_KEYS: [&str; 2] = [
    r"Software\Google\Chrome\NativeMessagingHosts\app.veyl.host",
    r"Software\Microsoft\Edge\NativeMessagingHosts\app.veyl.host",
];
/// The name of Veyl's value under the Run key.
const RUN_NAME: &str = "Veyl";

/// Where setup puts things.
#[derive(Clone, Debug)]
pub struct Places {
    /// The install folder.
    pub dir: PathBuf,
    pub start_menu: Option<PathBuf>,
    pub desktop: Option<PathBuf>,
    /// %LOCALAPPDATA%\Veyl, where vaults and the browser link live.
    pub data: PathBuf,
    /// Put before every registry key, under HKEY_CURRENT_USER. Empty for the
    /// real ones.
    pub keys: String,
    /// Nothing real is touched, and Veyl is never started.
    pub sandbox: bool,
}

fn local_app_data() -> PathBuf {
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(r"C:\"))
}

pub fn default_dir() -> PathBuf {
    local_app_data().join("Programs").join("Veyl")
}

impl Places {
    pub fn real(dir: PathBuf) -> Self {
        let home = std::env::var_os("USERPROFILE").map(PathBuf::from);
        Self {
            dir,
            start_menu: std::env::var_os("APPDATA")
                .map(|a| PathBuf::from(a).join(r"Microsoft\Windows\Start Menu\Programs")),
            desktop: home.map(|h| h.join("Desktop")),
            data: local_app_data().join("Veyl"),
            keys: String::new(),
            sandbox: false,
        }
    }

    /// Everything inside `root`, and registry keys under one test key.
    pub fn sandbox(root: &Path) -> Self {
        let name = root.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        Self {
            dir: root.join("Programs").join("Veyl"),
            start_menu: Some(root.join("Start menu")),
            desktop: Some(root.join("Desktop")),
            data: root.join("Veyl data"),
            keys: format!(r"Software\VeylSetupSandbox\{name}"),
            sandbox: true,
        }
    }

    fn key(&self, key: &str) -> String {
        if self.keys.is_empty() {
            key.to_string()
        } else {
            format!(r"{}\{key}", self.keys)
        }
    }

    pub fn exe(&self) -> PathBuf {
        self.dir.join("veyl.exe")
    }

    fn run_command(&self) -> String {
        format!("\"{}\" --background", self.exe().display())
    }

    fn host_file(&self) -> PathBuf {
        self.data.join("browser").join(HOST_FILE)
    }
}

/// The registry, under HKEY_CURRENT_USER. Does nothing off Windows.
mod reg {
    #[cfg(windows)]
    use winreg::{enums::HKEY_CURRENT_USER, RegKey};

    #[cfg(windows)]
    fn user() -> RegKey {
        RegKey::predef(HKEY_CURRENT_USER)
    }

    #[cfg(windows)]
    pub fn get(key: &str, name: &str) -> Option<String> {
        user().open_subkey(key).ok()?.get_value(name).ok()
    }

    #[cfg(windows)]
    pub fn get_raw(key: &str, name: &str) -> Option<Vec<u8>> {
        Some(user().open_subkey(key).ok()?.get_raw_value(name).ok()?.bytes.to_vec())
    }

    #[cfg(windows)]
    pub fn set(key: &str, name: &str, value: &str) -> std::io::Result<()> {
        user().create_subkey(key)?.0.set_value(name, &value)
    }

    #[cfg(windows)]
    pub fn set_number(key: &str, name: &str, value: u32) -> std::io::Result<()> {
        user().create_subkey(key)?.0.set_value(name, &value)
    }

    #[cfg(windows)]
    pub fn delete_value(key: &str, name: &str) {
        if let Ok(k) = user().open_subkey_with_flags(key, winreg::enums::KEY_SET_VALUE) {
            let _ = k.delete_value(name);
        }
    }

    #[cfg(windows)]
    pub fn delete_key(key: &str) {
        let _ = user().delete_subkey_all(key);
    }

    /// Only if nothing is left in it.
    #[cfg(all(windows, test))]
    pub fn delete_empty(key: &str) {
        let _ = user().delete_subkey(key);
    }

    #[cfg(all(not(windows), test))]
    pub fn delete_empty(_key: &str) {}

    #[cfg(not(windows))]
    pub fn get(_key: &str, _name: &str) -> Option<String> {
        None
    }

    #[cfg(not(windows))]
    pub fn get_raw(_key: &str, _name: &str) -> Option<Vec<u8>> {
        None
    }

    #[cfg(not(windows))]
    pub fn set(_key: &str, _name: &str, _value: &str) -> std::io::Result<()> {
        Ok(())
    }

    #[cfg(not(windows))]
    pub fn set_number(_key: &str, _name: &str, _value: u32) -> std::io::Result<()> {
        Ok(())
    }

    #[cfg(not(windows))]
    pub fn delete_value(_key: &str, _name: &str) {}

    #[cfg(not(windows))]
    pub fn delete_key(_key: &str) {}
}

/// A copy of Veyl that setup put somewhere before.
#[derive(Clone, Debug)]
pub struct Existing {
    pub dir: PathBuf,
    pub version: String,
}

/// From its entry in Installed apps, if the program is still there.
pub fn existing(places: &Places) -> Option<Existing> {
    let key = places.key(UNINSTALL_KEY);
    let dir = PathBuf::from(reg::get(&key, "InstallLocation")?.trim_matches('"'));
    let version = reg::get(&key, "DisplayVersion").unwrap_or_default();
    dir.join("veyl.exe").is_file().then_some(Existing { dir, version })
}

fn same_text(a: &str, b: &str) -> bool {
    a.trim().eq_ignore_ascii_case(b.trim())
}

/// Whether Windows starts this copy when the user signs in.
pub fn starts_with_windows(places: &Places) -> bool {
    let set = reg::get(&places.key(RUN_KEY), RUN_NAME)
        .is_some_and(|c| same_text(&c, &places.run_command()));
    // Task Manager marks what the user switched off there with an odd byte.
    let off = reg::get_raw(&places.key(APPROVED_KEY), RUN_NAME)
        .is_some_and(|v| v.first().is_some_and(|b| b % 2 == 1));
    set && !off
}

pub fn has_desktop_link(places: &Places) -> bool {
    places.desktop.as_ref().is_some_and(|d| d.join(LINK).is_file())
}

/// A program that is running cannot be opened for writing.
pub fn in_use(path: &Path) -> bool {
    match std::fs::OpenOptions::new().write(true).open(path) {
        Ok(_) => false,
        // ERROR_SHARING_VIOLATION
        Err(e) => cfg!(windows) && e.raw_os_error() == Some(32),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Helper {
    /// Pointed at the new copy.
    Updated,
    /// Veyl sets it up when the extension is turned on.
    NotSetUp,
    /// Another copy of Veyl has it; left as it is.
    Elsewhere,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Problem {
    /// Veyl did not quit when asked, or is older than 1.0 and cannot be asked.
    StillOpen,
    /// This setup was built without Veyl inside.
    Empty,
    Failed(String),
}

#[derive(Clone, Debug, Default)]
pub struct Progress {
    /// 0 to 100.
    pub pct: f32,
    /// The step running, of four.
    pub step: usize,
    pub done: bool,
    pub problem: Option<Problem>,
    /// Veyl was running and was asked to quit.
    pub was_open: bool,
    pub helper: Option<Helper>,
    /// Worth saying, but it did not stop setup.
    pub note: Option<String>,
}

pub type Shared = Arc<Mutex<Progress>>;

fn with(p: &Shared, f: impl FnOnce(&mut Progress)) {
    f(&mut p.lock().unwrap_or_else(|e| e.into_inner()));
}

fn at(p: &Shared, pct: f32, step: usize) {
    with(p, |g| {
        g.pct = pct;
        g.step = step;
    });
}

#[derive(Clone, Debug)]
pub struct Options {
    pub desktop: bool,
    pub start_with_windows: bool,
    pub launch: bool,
}

/// Runs a program without a console window flashing up.
fn quiet(program: &str) -> Command {
    #[allow(unused_mut)]
    let mut c = Command::new(program);
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut c, 0x0800_0000);
    c
}

fn ps_quote(s: &Path) -> String {
    format!("'{}'", s.display().to_string().replace('\'', "''"))
}

fn shortcut(link: &Path, target: &Path) -> bool {
    if let Some(folder) = link.parent() {
        let _ = std::fs::create_dir_all(folder);
    }
    let dir = target.parent().unwrap_or(target);
    let script = format!(
        "$s=(New-Object -ComObject WScript.Shell).CreateShortcut({}); $s.TargetPath={}; \
         $s.WorkingDirectory={}; $s.Description='Veyl password manager'; $s.Save()",
        ps_quote(link),
        ps_quote(target),
        ps_quote(dir),
    );
    quiet("powershell")
        .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command"])
        .arg(script)
        .status()
        .is_ok_and(|s| s.success())
}

/// Asks a running Veyl in the install folder to lock and quit, and waits
/// for it. Says whether one was running.
fn close_veyl(places: &Places) -> Result<bool, Problem> {
    let exe = places.exe();
    if !in_use(&exe) {
        return Ok(false);
    }
    if veyl_guard::tray::ask_to_quit(&exe) > 0 {
        let until = Instant::now() + Duration::from_secs(10);
        while Instant::now() < until {
            std::thread::sleep(Duration::from_millis(200));
            if !in_use(&exe) {
                // Let it finish letting go of the rest.
                std::thread::sleep(Duration::from_millis(300));
                return Ok(true);
            }
        }
    }
    Err(Problem::StillOpen)
}

/// Files that could not be replaced while in use are moved aside, and
/// removed the next time.
fn aside(path: &Path) -> io::Result<()> {
    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    for n in 1..100 {
        let spare = path.with_file_name(format!("{name}.old-{n}"));
        if !spare.exists() {
            return std::fs::rename(path, spare);
        }
    }
    Err(io::Error::other("too many old copies"))
}

fn remove_old_copies(dir: &Path) {
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        let ours =
            OURS.iter().chain([&UNINSTALLER]).any(|o| name.starts_with(&format!("{o}.old-")));
        if ours {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

fn create(path: &Path) -> io::Result<std::fs::File> {
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    match std::fs::File::create(path) {
        Ok(f) => Ok(f),
        // A browser may be running the helper. Windows lets a running program
        // be renamed, though not replaced.
        Err(_) if path.is_file() => {
            aside(path)?;
            std::fs::File::create(path)
        }
        Err(e) => Err(e),
    }
}

fn read_list(dir: &Path) -> Vec<String> {
    std::fs::read_to_string(dir.join(LIST))
        .map(|t| t.lines().map(str::trim).filter(|n| safe_name(n)).map(String::from).collect())
        .unwrap_or_default()
}

fn under(dir: &Path, name: &str) -> PathBuf {
    name.split('/').fold(dir.to_path_buf(), |p, part| p.join(part))
}

/// Removes files by name, then the folders they leave empty.
fn remove_files(dir: &Path, names: &[String]) {
    let mut folders = Vec::new();
    for name in names {
        let path = under(dir, name);
        let _ = std::fs::remove_file(&path);
        let mut parent = path.parent();
        while let Some(p) = parent.filter(|p| *p != dir) {
            folders.push(p.to_path_buf());
            parent = p.parent();
        }
    }
    folders.sort_by_key(|f| std::cmp::Reverse(f.components().count()));
    folders.dedup();
    for folder in folders {
        let _ = std::fs::remove_dir(folder);
    }
}

fn unpack(payload: &[u8], size: u64, dir: &Path, p: &Shared) -> Result<Vec<String>, Problem> {
    let damaged = || Problem::Failed("This setup is damaged. Download it again.".into());
    let mut from = Unpack::new(payload);
    let mut names = Vec::new();
    let mut written = 0u64;
    let mut buf = vec![0; 1 << 20];
    while let Some((name, _)) = from.next_entry().map_err(|_| damaged())? {
        let target = under(dir, &name);
        let mut out = create(&target)
            .map_err(|e| Problem::Failed(format!("Veyl could not write {name}: {e}")))?;
        loop {
            let n = from.read(&mut buf).map_err(|_| damaged())?;
            if n == 0 {
                break;
            }
            io::Write::write_all(&mut out, &buf[..n])
                .map_err(|e| Problem::Failed(format!("Veyl could not write {name}: {e}")))?;
            written += n as u64;
            at(p, 10.0 + 60.0 * written as f32 / size.max(1) as f32, 1);
        }
        names.push(name);
    }
    Ok(names)
}

/// Points the browser helper's manifest at the new copy, if it pointed at
/// this folder before.
fn update_helper(places: &Places) -> Helper {
    let file = places.host_file();
    let Ok(text) = std::fs::read(&file) else { return Helper::NotSetUp };
    let Ok(mut manifest) = serde_json::from_slice::<serde_json::Value>(&text) else {
        return Helper::NotSetUp;
    };
    let helper = places.dir.join("veyl-host.exe");
    let now = manifest["path"].as_str().map(PathBuf::from);
    let ours = now.as_ref().is_none_or(|p| {
        !p.is_file()
            || p.parent()
                .is_some_and(|d| same_text(&d.to_string_lossy(), &places.dir.to_string_lossy()))
    });
    if !ours {
        return Helper::Elsewhere;
    }
    manifest["path"] = serde_json::Value::String(helper.display().to_string());
    // Written over, so the file keeps who may read it.
    match serde_json::to_vec_pretty(&manifest).map(|b| std::fs::write(&file, b)) {
        Ok(Ok(())) => Helper::Updated,
        _ => Helper::NotSetUp,
    }
}

fn register(places: &Places, size: u64) -> io::Result<()> {
    let key = places.key(UNINSTALL_KEY);
    let exe = places.exe().display().to_string();
    let uninstaller = places.dir.join(UNINSTALLER).display().to_string();
    reg::set(&key, "DisplayName", "Veyl")?;
    reg::set(&key, "DisplayVersion", VERSION)?;
    reg::set(&key, "Publisher", "Veyl")?;
    reg::set(&key, "DisplayIcon", &format!("{exe},0"))?;
    reg::set(&key, "InstallLocation", &places.dir.display().to_string())?;
    reg::set(&key, "UninstallString", &format!("\"{uninstaller}\" --uninstall"))?;
    reg::set(&key, "QuietUninstallString", &format!("\"{uninstaller}\" --uninstall --quiet"))?;
    reg::set(&key, "URLInfoAbout", "https://github.com/RedDot-3ND7355/Veyl")?;
    reg::set_number(&key, "NoModify", 1)?;
    reg::set_number(&key, "NoRepair", 1)?;
    reg::set_number(&key, "EstimatedSize", (size / 1024) as u32)?;
    Ok(())
}

fn set_start_with_windows(places: &Places, on: bool) -> io::Result<()> {
    if on {
        reg::set(&places.key(RUN_KEY), RUN_NAME, &places.run_command())?;
        // Undoes a switch-off in Task Manager, as Veyl's own switch does.
        reg::delete_value(&places.key(APPROVED_KEY), RUN_NAME);
    } else if starts_with_windows(places)
        || reg::get(&places.key(RUN_KEY), RUN_NAME)
            .is_some_and(|c| same_text(&c, &places.run_command()))
    {
        // Only this copy's entry, never one for a Veyl kept elsewhere.
        reg::delete_value(&places.key(RUN_KEY), RUN_NAME);
        reg::delete_value(&places.key(APPROVED_KEY), RUN_NAME);
    }
    Ok(())
}

pub fn install(places: &Places, opts: &Options, p: &Shared) {
    let size = PAYLOAD_SIZE.parse().unwrap_or(0);
    let result = install_from(places, opts, PAYLOAD, size, p);
    with(p, |g| match result {
        Ok(()) => {
            g.pct = 100.0;
            g.done = true;
        }
        Err(e) => g.problem = Some(e),
    });
}

pub fn install_from(
    places: &Places,
    opts: &Options,
    payload: &[u8],
    size: u64,
    p: &Shared,
) -> Result<(), Problem> {
    if payload.is_empty() {
        return Err(Problem::Empty);
    }
    let fail = |what: &str, e: io::Error| Problem::Failed(format!("{what}: {e}"));

    // 1. Closing Veyl.
    at(p, 2.0, 0);
    let was_open = close_veyl(places)?;
    with(p, |g| g.was_open = was_open);

    // 2. Copying Veyl.
    at(p, 10.0, 1);
    let dir = &places.dir;
    std::fs::create_dir_all(dir).map_err(|e| fail("Veyl could not make its folder", e))?;
    remove_old_copies(dir);
    let before = read_list(dir);
    // Files a newer extension no longer has must not stay behind.
    if before.is_empty() {
        let _ = std::fs::remove_dir_all(dir.join("extension"));
    }
    let names = unpack(payload, size, dir, p)?;
    let gone: Vec<String> = before.into_iter().filter(|n| !names.contains(n)).collect();
    remove_files(dir, &gone);
    let _ = std::fs::remove_file(dir.join(OLD_UNINSTALLER));
    std::fs::write(dir.join(LIST), names.join("\r\n"))
        .map_err(|e| fail("Veyl could not write its list of files", e))?;
    if let Ok(me) = std::env::current_exe() {
        let uninstaller = dir.join(UNINSTALLER);
        if !same_text(&me.to_string_lossy(), &uninstaller.to_string_lossy()) {
            let copied = create(&uninstaller)
                .and_then(|mut out| io::copy(&mut std::fs::File::open(&me)?, &mut out).map(|_| ()));
            copied.map_err(|e| fail("Veyl could not add its uninstaller", e))?;
        }
    }

    // 3. The browser helper.
    at(p, 75.0, 2);
    let helper = update_helper(places);
    with(p, |g| g.helper = Some(helper));

    // 4. Registering with Windows.
    at(p, 85.0, 3);
    let exe = places.exe();
    let mut missed = Vec::new();
    if let Some(menu) = &places.start_menu {
        if !shortcut(&menu.join(LINK), &exe) {
            missed.push("Start menu");
        }
    }
    if let Some(desktop) = &places.desktop {
        let link = desktop.join(LINK);
        if opts.desktop {
            if !shortcut(&link, &exe) {
                missed.push("desktop");
            }
        } else {
            let _ = std::fs::remove_file(link);
        }
    }
    if !missed.is_empty() {
        let note = format!("The {} shortcut could not be made.", missed.join(" and "));
        with(p, |g| g.note = Some(note));
    }
    set_start_with_windows(places, opts.start_with_windows)
        .map_err(|e| fail("Veyl could not set Start with Windows", e))?;
    let setup_size = std::env::current_exe().and_then(std::fs::metadata).map_or(0, |m| m.len());
    register(places, size + setup_size)
        .map_err(|e| fail("Veyl could not add itself to Installed apps", e))?;
    at(p, 100.0, 3);
    Ok(())
}

pub fn uninstall(places: &Places, p: &Shared) {
    let result = uninstall_here(places, p);
    with(p, |g| match result {
        Ok(()) => {
            g.pct = 100.0;
            g.done = true;
        }
        Err(e) => g.problem = Some(e),
    });
}

fn uninstall_here(places: &Places, p: &Shared) -> Result<(), Problem> {
    at(p, 5.0, 0);
    let was_open = close_veyl(places)?;
    with(p, |g| g.was_open = was_open);

    at(p, 30.0, 1);
    for folder in [&places.start_menu, &places.desktop].into_iter().flatten() {
        let _ = std::fs::remove_file(folder.join(LINK));
    }
    // The browser helper, if it is this copy's.
    if update_helper_owner(places) {
        for key in HOST_KEYS {
            reg::delete_key(&places.key(key));
        }
        let _ = std::fs::remove_file(places.host_file());
    }
    set_start_with_windows(places, false).ok();

    at(p, 60.0, 2);
    let dir = &places.dir;
    let mut names = read_list(dir);
    names.extend(OURS.iter().map(|n| n.to_string()));
    names.extend([LIST.to_string(), OLD_UNINSTALLER.to_string()]);
    remove_files(dir, &names);
    let _ = std::fs::remove_dir_all(dir.join("extension"));
    remove_old_copies(dir);
    reg::delete_key(&places.key(UNINSTALL_KEY));
    at(p, 100.0, 3);
    Ok(())
}

/// Whether the browser helper's manifest is missing or points here.
fn update_helper_owner(places: &Places) -> bool {
    let Ok(text) = std::fs::read(places.host_file()) else { return true };
    let path = serde_json::from_slice::<serde_json::Value>(&text)
        .ok()
        .and_then(|m| m["path"].as_str().map(PathBuf::from));
    path.is_none_or(|p| {
        p.parent().is_some_and(|d| same_text(&d.to_string_lossy(), &places.dir.to_string_lossy()))
    })
}

/// The uninstaller cannot delete itself while it runs: it is removed, with
/// the folder if that is then empty, a moment after setup closes.
pub fn remove_self_later(places: &Places) {
    let me = std::env::current_exe().unwrap_or_default();
    let uninstaller = places.dir.join(UNINSTALLER);
    if !same_text(&me.to_string_lossy(), &uninstaller.to_string_lossy()) {
        let _ = std::fs::remove_file(&uninstaller);
        let _ = std::fs::remove_dir(&places.dir);
        return;
    }
    let line = format!(
        "/C ping 127.0.0.1 -n 3 > nul & del /f /q \"{}\" & rmdir /q \"{}\"",
        uninstaller.display(),
        places.dir.display()
    );
    let mut cmd = quiet("cmd");
    // cmd does not read the \" quoting that Rust would add.
    #[cfg(windows)]
    std::os::windows::process::CommandExt::raw_arg(&mut cmd, line);
    #[cfg(not(windows))]
    cmd.arg(line);
    let _ = cmd.spawn();
}

pub fn open_veyl(places: &Places) {
    if !places.sandbox {
        let _ = Command::new(places.exe()).current_dir(&places.dir).spawn();
    }
}

/// Opens a file or folder as Explorer would.
pub fn show(path: &Path) {
    let _ = Command::new("explorer.exe").arg(path).spawn();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn payload(extension_files: &[&str]) -> (Vec<u8>, u64) {
        let mut files = vec![
            ("veyl.exe".to_string(), b"new app".to_vec()),
            ("veyl-host.exe".to_string(), b"new helper".to_vec()),
            ("START-HERE.txt".to_string(), b"steps".to_vec()),
        ];
        for f in extension_files {
            files.push((format!("extension/{f}"), b"js".to_vec()));
        }
        let size = files.iter().map(|(_, d)| d.len() as u64).sum();
        (crate::pack::pack(&files).unwrap(), size)
    }

    struct Sandbox {
        _root: tempfile::TempDir,
        places: Places,
    }

    impl Sandbox {
        fn new() -> Self {
            let root = tempfile::tempdir().unwrap();
            let places = Places::sandbox(root.path());
            Self { _root: root, places }
        }
    }

    impl Drop for Sandbox {
        fn drop(&mut self) {
            reg::delete_key(&self.places.keys);
            reg::delete_empty(r"Software\VeylSetupSandbox");
        }
    }

    fn progress() -> Shared {
        Arc::default()
    }

    const NO_LINKS: Options = Options { desktop: false, start_with_windows: false, launch: false };

    #[test]
    fn a_setup_without_veyl_says_so() {
        let s = Sandbox::new();
        let got = install_from(&s.places, &NO_LINKS, &[], 0, &progress());
        assert_eq!(got, Err(Problem::Empty));
        assert!(!s.places.dir.exists());
    }

    #[test]
    fn installing_puts_the_files_in_place() {
        let s = Sandbox::new();
        let (packed, size) = payload(&["manifest.json", "fonts/Sora.ttf"]);
        install_from(&s.places, &NO_LINKS, &packed, size, &progress()).unwrap();
        let dir = &s.places.dir;
        assert_eq!(std::fs::read(dir.join("veyl.exe")).unwrap(), b"new app");
        assert!(dir.join("extension").join("fonts").join("Sora.ttf").is_file());
        assert!(dir.join(UNINSTALLER).is_file());
        let list = read_list(dir);
        assert!(list.contains(&"extension/fonts/Sora.ttf".to_string()));
    }

    #[test]
    fn updating_drops_files_the_new_version_lacks() {
        let s = Sandbox::new();
        let (first, size) = payload(&["manifest.json", "old.js"]);
        install_from(&s.places, &NO_LINKS, &first, size, &progress()).unwrap();
        // Left by the setup before 1.0.
        std::fs::write(s.places.dir.join(OLD_UNINSTALLER), b"nsis").unwrap();
        let (second, size) = payload(&["manifest.json", "new.js"]);
        install_from(&s.places, &NO_LINKS, &second, size, &progress()).unwrap();
        let ext = s.places.dir.join("extension");
        assert!(!ext.join("old.js").exists());
        assert!(ext.join("new.js").is_file());
        assert!(!s.places.dir.join(OLD_UNINSTALLER).exists());
    }

    #[test]
    fn uninstalling_keeps_vaults_and_other_files() {
        let s = Sandbox::new();
        let (packed, size) = payload(&["manifest.json", "fonts/a.ttf"]);
        install_from(&s.places, &NO_LINKS, &packed, size, &progress()).unwrap();
        let vault = s.places.data.join("vaults").join("Personal.veyl");
        std::fs::create_dir_all(vault.parent().unwrap()).unwrap();
        std::fs::write(&vault, b"secret").unwrap();
        let theirs = s.places.dir.join("notes.txt");
        std::fs::write(&theirs, b"mine").unwrap();

        uninstall_here(&s.places, &progress()).unwrap();
        assert!(vault.is_file());
        assert!(theirs.is_file());
        for name in ["veyl.exe", "veyl-host.exe", "START-HERE.txt", LIST, "extension"] {
            assert!(!s.places.dir.join(name).exists(), "{name}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn registers_and_unregisters_with_windows() {
        let s = Sandbox::new();
        let (packed, size) = payload(&["manifest.json"]);
        let opts = Options { start_with_windows: true, ..NO_LINKS };
        install_from(&s.places, &opts, &packed, size, &progress()).unwrap();
        let found = existing(&s.places).expect("in Installed apps");
        assert_eq!(found.version, VERSION);
        assert_eq!(found.dir, s.places.dir);
        assert!(starts_with_windows(&s.places));

        // Switched off in Task Manager: an update that keeps it on undoes that.
        reg::set(&s.places.key(APPROVED_KEY), RUN_NAME, "x").unwrap();
        uninstall_here(&s.places, &progress()).unwrap();
        assert!(existing(&s.places).is_none());
        assert!(reg::get(&s.places.key(RUN_KEY), RUN_NAME).is_none());
    }

    #[cfg(windows)]
    #[test]
    fn another_copys_start_entry_is_left_alone() {
        let s = Sandbox::new();
        let elsewhere = r#""D:\Tools\Veyl\veyl.exe" --background"#;
        reg::set(&s.places.key(RUN_KEY), RUN_NAME, elsewhere).unwrap();
        let (packed, size) = payload(&["manifest.json"]);
        install_from(&s.places, &NO_LINKS, &packed, size, &progress()).unwrap();
        uninstall_here(&s.places, &progress()).unwrap();
        assert_eq!(reg::get(&s.places.key(RUN_KEY), RUN_NAME).as_deref(), Some(elsewhere));
    }

    #[test]
    fn the_browser_helper_follows_only_its_own_copy() {
        let s = Sandbox::new();
        let file = s.places.host_file();
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        let (packed, size) = payload(&["manifest.json"]);

        // Not set up yet.
        let p = progress();
        install_from(&s.places, &NO_LINKS, &packed, size, &p).unwrap();
        assert_eq!(p.lock().unwrap().helper, Some(Helper::NotSetUp));

        // Set up for this folder.
        let here = s.places.dir.join("veyl-host.exe").display().to_string();
        std::fs::write(
            &file,
            serde_json::json!({ "name": "app.veyl.host", "path": here }).to_string(),
        )
        .unwrap();
        let p = progress();
        install_from(&s.places, &NO_LINKS, &packed, size, &p).unwrap();
        assert_eq!(p.lock().unwrap().helper, Some(Helper::Updated));
        let manifest: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        assert_eq!(manifest["name"], "app.veyl.host");

        // Another copy that still exists keeps it.
        let other = s.places.data.join("other-veyl-host.exe");
        std::fs::write(&other, b"x").unwrap();
        std::fs::write(&file, serde_json::json!({ "path": other }).to_string()).unwrap();
        let p = progress();
        install_from(&s.places, &NO_LINKS, &packed, size, &p).unwrap();
        assert_eq!(p.lock().unwrap().helper, Some(Helper::Elsewhere));
        uninstall_here(&s.places, &progress()).unwrap();
        assert!(file.is_file(), "another copy's helper stays set up");
    }

    /// A copy of a small Windows program, kept running for a moment.
    #[cfg(windows)]
    #[test]
    fn a_running_program_is_in_use() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("veyl.exe");
        let system = std::env::var_os("SystemRoot").map(PathBuf::from).unwrap();
        std::fs::copy(system.join(r"System32\PING.EXE"), &exe).unwrap();
        assert!(!in_use(&exe));
        let mut child = quiet(&exe.display().to_string())
            .args(["-n", "30", "127.0.0.1"])
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        std::thread::sleep(Duration::from_millis(300));
        let running = in_use(&exe);
        let _ = child.kill();
        let _ = child.wait();
        assert!(running);
    }

    #[test]
    fn a_file_in_use_is_moved_aside() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("veyl-host.exe");
        std::fs::write(&path, b"old").unwrap();
        aside(&path).unwrap();
        assert!(dir.path().join("veyl-host.exe.old-1").is_file());
        remove_old_copies(dir.path());
        assert!(!dir.path().join("veyl-host.exe.old-1").exists());
    }
}
