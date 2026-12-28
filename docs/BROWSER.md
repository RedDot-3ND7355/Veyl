# The browser extension

For Chrome and Edge, version 127 or later.

## Set it up

1. Start Veyl, unlock your vault, and in Settings turn on **Browser extension**.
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

Entries need a website, such as `fernmail.example`, to be offered on a page.

| To do this | Do that |
| --- | --- |
| Fill the login for this page | Alt+Shift+L |
| Open Veyl's popup | Alt+Shift+V, or its toolbar button |
| Copy a username or password | The two small buttons on each row |
| Save a login you typed | Popup, **Save the login typed on this page** |
| Find a login for another site | Type in the popup's search box |

If a site has several logins, Alt+Shift+L opens the popup so you can choose. If a
key does nothing, another extension may have it: change it at
`chrome://extensions/shortcuts`.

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

## Which pages match

| The entry says | It fills on | It does not fill on |
| --- | --- | --- |
| `bank.example` | `bank.example`, `login.bank.example` | `bank.example.evil.test`, `http://bank.example` |
| `login.bank.example` | `login.bank.example` | `bank.example` |
| `http://router.example` | `http` and `https` | |
| `localhost:3000` | That port only | `localhost:8080` |

## Not there yet

- Firefox.
- Login forms inside a frame from another site.
