# The browser extension

For Chrome and Edge, version 127 or later.

## Set it up

1. Start Veyl, unlock your vault, and in Settings, under Browser & online, turn on **Browser extension**.
2. Choose **Show folder** beside it to find the `extension` folder. If you use the
   zip instead of the installer, keep its files together, somewhere they can stay.
3. In Chrome open `chrome://extensions`, or in Edge `edge://extensions`.
4. Turn on **Developer mode**.
5. Choose **Load unpacked** and pick the `extension` folder.
6. Pin Veyl to the toolbar from the puzzle-piece menu.

The browser loads the extension from that folder each time. After an update, press
the round arrow on Veyl's card on the extensions page. If you move Veyl, start it
once from the new place and load the extension again.

## Use it

The first time, Veyl asks whether this browser may use the vault. Open the app and
choose **Allow**. Each vault asks once for each browser. **Forget browsers** in Settings
undoes it.

Entries need a website, such as `fernmail.example`, to be offered on a page.

| To do this | Do that |
| --- | --- |
| Fill the login for this page | Alt+Shift+L |
| Open Veyl's popup | Alt+Shift+V, or its toolbar button |
| Copy a username or password | The two small buttons on each row |
| Save a login you typed | Popup, **Save the login typed on this page** |
| Find a login for another site | Type in the popup's search box |

Start Veyl normally, not as administrator. Windows keeps the browser from talking
to programs run as administrator, and the extension says so.

If a site has several logins, Alt+Shift+L opens the popup so you can choose. If a
key does nothing, another extension may have it: change it at
`chrome://extensions/shortcuts`.

## Pick a login on the page

Turn on **Show logins on login forms** at the bottom of the popup. The browser asks
for access to websites, because Veyl has to notice login forms.

- Click a username or password box, or reach it with Tab. Your logins for that site
  open under it. Choose one and it is filled in. You still log in yourself.
- With the keyboard: down arrow to go into the list, Enter to fill, Escape to close.
- Veyl's mark in the box opens and closes the list.
- The number on Veyl's toolbar button is how many logins the open profile has for a
  page with a login form.
- If Veyl is locked or closed, a button there opens it. The list follows by itself.
- With nothing saved for the site, nothing is added to the page.

If the browser's own password list appears as well, turn that off in the browser's
password settings.

## New passwords and 2FA codes

These come with **Show logins on login forms** too.

- **On a sign-up or change-password form**, Veyl's mark appears in the new-password
  boxes. Its list suggests a password, made with the generator's settings in the app.
  **Try another** makes a new one. Choose it, and Veyl fills both boxes and saves the
  login in the open profile right away, so it is kept even if the site fails. The
  username is added when you send the form, if it wasn't typed yet.
- **When a site asks for a 2FA code**, the list shows your logins for that site that
  have a 2FA key. Choose one and its current code is filled in, also into sites that
  use one box per digit.
- **When a site shows a QR code to set up 2FA**, Veyl's card opens beside it with your
  logins for that site. Choose **Add**, and Veyl reads the QR code, or the setup key
  written under it, keeps the key in that login, and fills in the first code to finish.
  A login that has a key already asks before it is replaced. Veyl's mark beside the QR
  code opens the card again.
- For a QR code anywhere else, press Win+Shift+S, drag around it, and choose **Paste QR
  picture** in the login's 2FA section in the app.

## Be asked about new logins

Turn on **Offer to save new logins** at the bottom of the popup. The browser asks
for access to websites, because Veyl has to notice a login form being sent.

After you log in, Veyl's popup opens with the username, and you choose the profile
to save in. If the browser cannot open it, the button shows a **+** instead.

- A login that is already saved brings up nothing.
- A changed password is offered as an update. The entry keeps the last five.
- If the profile is locked, Veyl asks you to unlock it, then saves.
- If the password box is still there after sending, the login is taken as failed
  and nothing is offered.
- **Never for this site** stops the question there. Turning the offer off and on
  does not reset that list; removing the extension does.

Both switches use the same access. Turning both off gives it back.

## Which pages match

| The entry says | It fills on | It does not fill on |
| --- | --- | --- |
| `bank.example` | `bank.example`, `login.bank.example` | `bank.example.evil.test`, `http://bank.example` |
| `login.bank.example` | `login.bank.example` | `bank.example` |
| `http://router.example` | `http` and `https` | |
| `localhost:3000` | That port only | `localhost:8080` |

## Not there yet

- Firefox.
- Login forms inside a frame. Copy the login from the popup instead.
