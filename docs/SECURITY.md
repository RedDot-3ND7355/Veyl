# Security notes

## Reporting a security hole

Please report it privately, not in a public issue: on GitHub, open Veyl's
**Security** tab and choose **Report a vulnerability**. Only you and the maintainer
see the report.

Say what you found and, if you can, the steps to show it. You will get an answer as
soon as possible. Once a fix is released, the report can be made public, with credit
to you if you want it.

## Protected

- **Someone copies the vault folder.** They must guess the master password, at
  256 MiB of memory per guess. The PIN file is no help without the device
  secret, which is in the system keychain.
- **Someone edits a vault file.** It refuses to open.
- **Someone guesses the PIN on this device.** After the third miss they wait
  5 seconds, then 15, 45, 135, and 300 from there on. The tenth miss in a row
  destroys the device secret, leaving only the master password.
- **An old password leaks.** It opens old copies of the file, but nothing saved
  after the password was changed.
- **A crash or power cut during a save.** The file is the old version or the
  new one, never a mix.

## Not protected

- **Malware running as you, or someone at your unlocked session.** It can read
  the app's memory while a vault is open: the measures below make that harder, not
  impossible. It can also read the keychain, then guess the PIN without the delays.
  Using Windows Hello instead of the PIN removes that second route.
- **Profile names, colours and dates.** They are visible in a locked file. So
  is its approximate size.
- **Rollback.** Someone who can write to the folder can put back an older,
  genuine copy of a vault. It opens, with older contents.
- **A forgotten master password with no recovery code.** Nobody can open it.
- **Hibernation.** Windows writes all memory to disk then, locked memory included.
  Veyl locks first, which wipes the vault.

## Choices that differ from the first spec

- The vault key never comes from the PIN alone. A six-digit PIN has only a
  million values.
- XChaCha20-Poly1305 replaces AES-256-GCM or plain ChaCha20-Poly1305. Its longer
  nonce is safe to choose at random on every save.

## Backups and the trash

- A copy of each vault file is made at most once a day, when the vault is opened:
  the ten newest are kept, then one a month for a year. They are as encrypted as the
  vault, and stay in the `backups` folder beside it. A second folder is optional.
- **A backup opens with the password it had then.** So changing the master password
  deletes all backups that Veyl can reach and makes a new one. Copies on a drive that
  is not plugged in keep the old password.
- Deleted entries stay in the trash, inside the vault, for 30 days. They stay in older
  backups for longer.
- Deleting a profile deletes its backups too, where they can be reached.

## Import and export

- **Both files are plain text.** Anyone who opens an exported or imported CSV file can
  read every password in it. Veyl says so before either, and offers to delete the
  imported file once it is done. It deletes it for good, without the Recycle Bin; copies
  elsewhere, and what the drive may keep, are out of its reach.
- **Exporting asks for the master password**, even with the vault open. A PIN or Windows
  Hello is not enough, as they stay on one device and an export does not. On Linux and
  macOS the file is readable only by its owner.
- **Nothing is saved while a file is read.** Every login is shown, with those already
  saved or listed twice, until Import is chosen. An updated password keeps the old one in
  the entry's history.
- 2FA keys from another app come along. One Veyl can't use, such as Steam's, is kept in a
  hidden custom field named "2FA key".
- An export leaves out old passwords and the trash.

## 2FA codes

- The key is kept in the vault like a password, and a code is made only when one is
  shown, copied or filled.
- Keeping codes beside passwords is handy but makes them one factor: whoever opens the
  vault has both. Veyl says so wherever codes are added or shown. For accounts that
  matter most, keep codes on a separate device.
- The extension gets a code only for an entry whose website matches the page, as with
  passwords.
- On a setup page, the extension reads the QR code's picture only when **Add** is
  chosen. The page's own copy of the picture goes to the app, which reads it in Rust and
  keeps only the key. Nothing is captured from the screen, and pictures from other sites,
  which the page itself may not read, are left alone. Text that looks like a setup key is
  read too, from links, read-only boxes and text on its own, never from password boxes.
- The app gives the key only to an entry whose website matches the page, and asks
  before replacing a key that an entry has already.
- **Paste QR picture** in the app reads a picture from the clipboard and drops it.

## The breach check

- Off until turned on in Settings, with a dialog that says what is sent. It is the only
  feature that goes online, and the only network code is in `veyl-desktop/src/pwned.rs`.
- Each password's SHA-1 hash is made on this computer. Only its first 5 characters go to
  `api.pwnedpasswords.com`, over HTTPS, with padding asked for so that the size of the
  answer gives nothing away either. The match is looked for here.
- The service sees your IP address and when you check. Requests carry only "Veyl
  password manager" as their program name.
- Passwords are checked when a vault opens and when one changes. Results stay in memory,
  and turning the check off forgets them. Settings says when the last check ended and
  what it found.

## Windows Hello

Hello holds a private key, in the security chip if the computer has one, and signs
only after Windows has checked your face, fingerprint or PIN. The signature of a fixed
random challenge, stretched with Argon2id, wraps the vault key. No other program can
make that signature without Windows showing its prompt. If one shows up that you did
not ask for, refuse it.

## Limits of memory wiping

Keys, passwords and notes are kept in memory that is locked, so that it is not written
to the swap file, and are wiped when dropped. If the system refuses to lock memory,
Veyl carries on without. Titles, usernames and websites are in ordinary memory.

All memory is wiped when it is given back, including what libraries and the UI used.
On Windows, Veyl also:

- refuses other programs that run as you when they ask to read or change its memory.
  Administrators can still do it.
- makes no crash reports, which would hold memory.
- does not load libraries from other computers or from the current folder.

Phase 4 checked this by searching the running app's memory on Linux. After locking,
no copy was found of an entry, its old passwords, the master password or text typed
in the app, including after revealing and editing an entry. The check used sample
data and one build, so it is evidence, not proof. It was not repeated on Windows.

## The desktop app

- Copied secrets are wiped after 10, 20 or 60 seconds and when Veyl closes,
  unless something else was copied since. Windows is asked to keep them out of
  clipboard history and cloud sync. Another running program can still read the
  clipboard in the meantime.
- Auto-lock counts from the last key press, click or mouse move in Veyl, and
  counts time asleep. An unfinished edit is dropped when it locks.
- `settings.json` holds preferences only and is not encrypted.
- Text being typed passes through the UI toolkit in ordinary memory. Its undo history
  is dropped on opening and on locking.
- An entry keeps its last five passwords, encrypted with everything else in the
  vault. Deleting the entry removes them.
- **Hide from screen capture** asks Windows to leave Veyl out of screenshots and
  screen sharing. It is off at first, and does not stop malware or a camera.
- **Start with Windows** is off at first. It adds one line to your own `Run` key in
  the registry and starts Veyl in the tray (or minimized, with **Close to tray**
  off), with every vault locked.
- **Close to tray** is on at first: the window's X hides Veyl instead of quitting.
  Hiding it does not lock the vault; auto-lock, locking with Windows and **Lock now**
  in the tray menu still do, and keep counting while it is hidden. **Quit Veyl** in
  that menu locks the vault, clears what Veyl put on the clipboard, and closes it.
- The tray menu's switches are the same ones as in Settings. Turning on the breach
  check from there opens Veyl and asks first, as Settings does. The tooltip says
  only whether a vault is open and when it locks, never a name.
- One copy of the app runs at a time for each data folder. Starting it again
  brings the first one forward.
- **Setup** installs for your account only and never asks for administrator rights.
  Before it replaces Veyl, it asks the copy running from that folder to lock and
  quit, as **Quit Veyl** in the tray does. Any program running as you could send that
  request too; it can do no more than end Veyl, which such a program can do anyway.
  Uninstalling removes only the files setup put there, the shortcuts, the browser
  helper if it belongs to that copy, and a **Start with Windows** entry for that copy.
  It never touches the vaults.
- Veyl locks when Windows locks, sleeps, signs out or switches user, unless you turn
  that off. An unfinished edit is dropped then, as with the timer.

## The browser extension

- **At first it cannot see your browsing.** It has no access to websites. It can
  touch a page only after you press its button or shortcut there, and only that tab.
- **Two switches need more**, and both are off at first: showing logins on login
  forms, and offering to save new ones. Either gives it access to all `https`
  websites, for a small script that watches for login forms. Turning both off gives
  the access back.
- **The list on a login form** is a page of the extension's own, in a frame. The
  website cannot read it, press its buttons, or fake a click in it. If something
  covers, fades or distorts it, the browser says so and Veyl refuses to fill.
- **What a website can notice** while that is on: that something was added to its
  form, so that you use Veyl, and that you have a login there or Veyl is locked. It
  does not learn how many logins, or which, until you choose one.
- **A login waiting for your answer** is held in the browser's memory for at most
  five minutes. One waiting for you to unlock a profile is held by the app for the
  same time. Neither is written to disk.
- **The "never" list** is stored by the browser, unencrypted: only site names.
- **Otherwise it adds nothing to pages.** With the first switch off, everything stays
  in Veyl's own popup.
- **The app decides what matches.** Before releasing a login it compares the
  entry's website with the page's address, as reported by the browser. Look-alike
  names, other sites and unencrypted pages are refused.
- **Browsers have to be let in.** The app checks that the caller is its own helper,
  finds the program that started it, and asks you before that program can use an open
  vault. Your answer is kept inside the vault, where nothing else can add itself. While
  Veyl is locked, only profile names can be asked for.
- **It fills one exact document.** If the tab moves on in between, nothing is
  filled. Hidden fields are skipped, and forms are never submitted.
- **A saved password enters the browser only when it is filled.** Lists hold names,
  usernames and websites, and whether an entry has a 2FA key. Copying is done by the app.
- **Suggested passwords** are made by the app, with the generator's settings. Choosing
  one fills the new-password boxes and saves the login in the open profile at once, so
  it is not lost if the site fails afterwards. The username is added when the form is
  sent, if it was not typed yet.
- **The link is local.** A named pipe (a socket file outside Windows) with a
  random name, and a token in a file only your account can read. It is off until
  you turn it on.

What this does not stop: malware running as you could take over a browser that you
have let in. A site that is itself compromised can read what is
filled into it.

## Tested so far

- Vaults written by 0.5, 0.6 and 0.7 open, with their password and their recovery code,
  and keep everything once saved by this version. That holds with argon2 0.6 and
  chacha20poly1305 0.11, the libraries those vaults were not made with.
- Sample exports in the columns of Chrome, Edge, Firefox, Bitwarden, 1Password and
  KeePassXC, and Veyl's own export read back unchanged.
- 2FA codes against the RFC 6238 test values.
- Finding sign-up, change-password and 2FA code boxes, including codes split over six
  boxes, in headless Chrome.
- One real breach lookup, for "password", which was found.

- Linux, with a real Secret Service keychain.
- The Windows build under Wine, including its credential store, registry entries
  and named pipe.
- The extension in Chromium 159 on Linux, with the Linux app, including saving
  and picking a login on the page. Also on pages that cover the list, make it nearly
  invisible, fake clicks, or use the strictest security headers.
- 4,000 randomly damaged vault files: each was refused, with no crash.
- Every control has a name for screen readers and can be reached by keyboard.
- Setup and the uninstaller in a sandbox folder on Windows 11, including updating
  over a running Veyl, which locks and quits when asked. The setup before 1.0 was
  tested under Wine.
- On GitHub, at each change: all tests on real Windows and on Linux, known holes in
  libraries, and random damaged vaults, websites and messages.

## Not yet tested

- This version on a real Windows PC, or in Chrome or Edge themselves. The version
  before it was tried by hand on one.
- Anything on macOS.
- Windows Hello, which no test machine has. Its logic is tested with a stand-in.
- Using it with an actual screen reader.
- Review by anyone other than its author.

## Known issues in dependencies

- RUSTSEC-2026-0724 (medium), in `zbus`: a malformed message can cut the app off
  from D-Bus. Linux only, and not part of the Windows build. Waiting on newer
  releases of the keychain and accessibility libraries.
