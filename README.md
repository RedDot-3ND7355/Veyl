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

Put `veyl.exe`, `veyl-host.exe`, `extension/` and `installer/START-HERE.txt` in one
folder, then, with NSIS installed:

```
makensis -DVERSION=0.8.0 -DFILES=/path/to/folder -DOUT=/path/to/Veyl-Setup.exe installer/veyl.nsi
```

It installs for the current user, without administrator rights. Uninstalling leaves
the vaults in `%LOCALAPPDATA%\Veyl`.

## Layout

| Path | What it is |
| --- | --- |
| `veyl-core/` | Vaults, encryption, PIN, generator, password checks |
| `veyl-desktop/` | The app (egui) |
| `veyl-guard/` | Protection that needs the operating system, and all unsafe code |
| `veyl-host/` | The helper that connects browsers to the app |
| `extension/` | The browser extension |
| `fuzz/` | Feeds damaged data to the parts that read it |
| `installer/` | The Windows installer (NSIS) |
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
