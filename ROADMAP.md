# Roadmap

Where Veyl is going, in order. No dates: a version is done when it works and is
tested. Plans can change.

**Until there has been an independent security audit, do not keep real passwords in
Veyl.** Reaching 1.0 does not change that.

## Done

- [x] **0.1 to 0.4**: encrypted vaults, the desktop app, the extension for Chrome and
      Edge, offering to save logins, and a Windows installer
- [x] **0.5**: start with Windows
- [x] **0.6**: pick a login right on the login form
- [x] **0.7**: backups and a trash, Windows Hello, locking with Windows, approving
      browsers, protected memory, and automatic checks on every change

## 0.8: the everyday essentials

- [x] **Import** from Chrome, Edge, Firefox, Bitwarden, 1Password, KeePassXC and other CSV
      files
  - [x] Show what will be added, and spot duplicates, before anything is saved
  - [x] Remind people to delete the file afterwards, as it is not encrypted
- [x] **Export**, after asking for the master password and warning that the file is not
      encrypted
- [x] **2FA codes** (TOTP)
  - [x] Add one from a setup key or an `otpauth://` link
  - [x] Show the code with its countdown, copy it, and fill it from the extension
  - [x] Say plainly that keeping codes beside passwords is handy but less safe than a
        separate device
- [x] **Generator in the browser**: suggest a strong password on sign-up forms and save it
- [x] **Passphrases** made of words, for passwords that have to be typed
- [x] **Breached password check**
  - [x] Off until turned on, as it is the one feature that goes online
  - [x] Sends only the first few characters of a password's hash, never the password

## 1.0: ready to share

- [ ] A new installer in Veyl's own style
- [ ] Windows Hello, locking with Windows and the extension confirmed on real PCs
- [ ] Newer encryption libraries, once vaults from every earlier version are shown to
      open with them
- [ ] Tested with a real screen reader
- [ ] A license, and a private way to report security holes

## After 1.0

- [ ] Signed downloads, so that Windows can tell they are genuine. Until then it warns
      about an unknown publisher
- [ ] The extension in the Chrome Web Store and in Edge Add-ons
- [ ] Automatic updates, once downloads are signed
- [ ] An independent security audit
- [ ] Passkeys
- [ ] Firefox
- [ ] Sync through a folder of your own, such as OneDrive, with no Veyl server
- [ ] A phone app
- [ ] A system tray icon with Open, Lock and Quit
- [ ] Cards and identities
- [ ] File attachments
- [ ] Filling logins in desktop apps
- [ ] Login forms inside frames

## Not planned

These need servers or accounts, and Veyl is meant to work without either.

- Family and team sharing
- Dark web monitoring
- A Veyl cloud
