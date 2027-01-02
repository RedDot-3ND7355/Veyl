# Veyl

A local-first password manager: an encrypted core, a desktop app and a browser
extension for Chrome and Edge.

![The Veyl vault with sample entries](docs/screenshot.png)

**Do not keep real passwords in it yet.** It has not been reviewed by an independent
security expert. See [what it does and does not protect](docs/SECURITY.md).

What is done and what comes next is in the [roadmap](ROADMAP.md).

## Run it

Install Rust from https://rustup.rs, then from this folder:

```
cargo build --release
cargo run --release -p veyl-desktop
cargo test
```

To try it with sample vaults, add `-- --demo` to the second line. To set up the
extension, see [docs/BROWSER.md](docs/BROWSER.md).

| Option | What it does |
| --- | --- |
| `--demo` | Opens sample vaults that are deleted afterwards |
| `--background` | Starts in the tray (or minimized); used by **Start with Windows** |
| `--data-dir FOLDER` | Keeps vaults in a folder you choose |

On Windows, vaults are kept in `%LOCALAPPDATA%\Veyl`. The folder is safe to copy
as a backup, but a PIN or Windows Hello only works on the device where it was set.
Veyl also makes a backup each day: see Settings.

## Build the Windows installer

On Windows, with Rust installed:

```
powershell -ExecutionPolicy Bypass -File installer\build.ps1
```

This builds Veyl, packs it into `veyl-setup`, and leaves `Veyl-Setup-<version>.exe`,
a zip of the same files, and their checksums in `target\dist`.

Setup installs for the current user, without administrator rights, and updates a
copy that is already there: a running Veyl is asked to lock and quit first. It adds
itself to Installed apps as **Uninstall Veyl**, which leaves the vaults in
`%LOCALAPPDATA%\Veyl`. `--quiet` installs or uninstalls without a window.

To try setup without installing anything, set `VEYL_SETUP_SANDBOX` to an empty
folder: it then puts everything in that folder and under a test registry key.

## Layout

| Path | What it is |
| --- | --- |
| `veyl-core/` | Vaults, encryption, PIN, generator, password checks |
| `veyl-desktop/` | The app (egui) |
| `veyl-guard/` | Protection that needs the operating system, and all unsafe code |
| `veyl-host/` | The helper that connects browsers to the app |
| `extension/` | The browser extension |
| `fuzz/` | Feeds damaged data to the parts that read it |
| `veyl-setup/` | Veyl Setup, the Windows installer and uninstaller |
| `installer/` | The script that builds it, and the notes that go with it |
| `docs/BROWSER.md` | Setting up and using the extension |
| `docs/FORMAT.md` | The vault file, byte by byte |
| `docs/SECURITY.md` | What Veyl protects against, and what it does not |

## Security holes

Please report them privately, as [SECURITY.md](docs/SECURITY.md#reporting-a-security-hole)
explains, not in a public issue.

## License

Veyl is free and open source, under the [Mozilla Public License 2.0](LICENSE). You may
use, change and share it. If you share a changed copy, the changed Veyl files must stay
under the same license, with their source available.

## Credits

Passphrases use the [EFF Large Wordlist](https://www.eff.org/dice) by the Electronic
Frontier Foundation, under [CC BY 3.0 US](https://creativecommons.org/licenses/by/3.0/us/).
