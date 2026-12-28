// Runs on pages only while "Offer to save new logins" is on. Notices a login
// being sent, and whether it seems to have worked. It shows nothing in the page
// and decides nothing: background.js does.
if (!globalThis.veylCapture) {
  globalThis.veylCapture = true;
  const tell = (message) => chrome.runtime.sendMessage(message).catch(() => {});
  let watch = 0;

  /** Scripts in the page can fake events but not `isTrusted`. */
  function sent(event) {
    if (!event.isTrusted) return;
    const login = globalThis.veylForm.read();
    if (!login.username && !login.password) return;
    tell({ type: "sent", ...login });
    if (login.password) waitForItToGo();
  }

  /** For sites that log in without loading a new page. */
  function waitForItToGo() {
    clearInterval(watch);
    let left = 40;
    watch = setInterval(() => {
      if (!globalThis.veylForm.asksForPassword()) {
        clearInterval(watch);
        tell({ type: "arrived", asks: false });
      } else if (--left === 0) clearInterval(watch);
    }, 500);
  }

  const isButton = (el) =>
    el instanceof Element && el.closest("button, input[type=submit], input[type=button], [role=button]");

  // On window and in the capture phase, so that pages cannot hide them.
  addEventListener("submit", sent, true);
  addEventListener("click", (e) => isButton(e.composedPath()[0]) && sent(e), true);
  addEventListener("keydown", (e) => e.key === "Enter" && sent(e), true);

  // A password form after a login usually means that it was refused. Give the
  // page a moment to draw itself before looking.
  const look = () =>
    setTimeout(() => tell({ type: "arrived", asks: globalThis.veylForm.asksForPassword() }), 900);
  if (document.readyState === "complete") look();
  else addEventListener("load", look, { once: true });
}
