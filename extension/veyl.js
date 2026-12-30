// Shared by the popup and the shortcut: talking to the app, and filling.

/** Sends one request to the app. Always resolves to a reply with a `type`. */
export async function ask(request) {
  try {
    return await chrome.runtime.sendNativeMessage("app.veyl.host", request);
  } catch {
    // No helper registered: the switch in Veyl's settings is off.
    return { type: "not_connected" };
  }
}

/**
 * The page in front, as the browser itself reports it.
 *
 * `location` is read inside the extension's own isolated world, which a page
 * cannot tamper with. `documentId` names this exact document: if the tab moves
 * on before we fill, the browser refuses instead of filling the next page.
 */
export async function currentPage() {
  const [tab] = await chrome.tabs.query({ active: true, currentWindow: true });
  return tab?.id ? pageIn(tab.id) : null;
}

/** The same for the page in one tab. */
export async function pageIn(tabId) {
  try {
    const [{ documentId, result }] = await chrome.scripting.executeScript({
      target: { tabId },
      func: () => location.href,
    });
    return { tabId, documentId, url: result };
  } catch {
    // Browser settings, the web store and other pages extensions cannot touch.
    return null;
  }
}

/** Runs one of form.js's functions in that exact document. */
async function inPage(page, func, args = []) {
  const target = { tabId: page.tabId, documentIds: [page.documentId] };
  await chrome.scripting.executeScript({ target, files: ["form.js"] });
  const [{ result }] = await chrome.scripting.executeScript({ target, func, args });
  return result;
}

/** Whether a password has been typed on the page. Does not read it. */
export const hasTyped = (page) =>
  inPage(page, () => globalThis.veylForm.read().password !== "").catch(() => false);

/** The login typed on the page. */
export const readTyped = (page) => inPage(page, () => globalThis.veylForm.read()).catch(() => null);

/** Fetches one login and fills it in. Resolves to "" or what went wrong. */
export async function fill(page, id) {
  const reply = await ask({ type: "login", id, url: page.url });
  if (reply.type !== "login") return explain(reply);
  try {
    const fields = [reply.username, reply.password];
    const result = await inPage(page, (u, p) => globalThis.veylForm.fill(u, p), fields);
    return result ? "" : "No login form found on this page";
  } catch {
    return "The page changed. Try again.";
  }
}

/** Fetches the current 2FA code of one entry and fills it in. Resolves to "" or what went wrong. */
export async function fillCode(page, id, setup = false) {
  const reply = await ask({ type: "code", id, url: page.url });
  if (reply.type !== "code") return explain(reply);
  return putCode(page, reply.code, setup);
}

/** Puts a code in. Resolves to "" or what went wrong. */
export async function putCode(page, code, setup = false) {
  try {
    const done = await inPage(page, (c, s) => globalThis.veylForm.fillCode(c, s), [code, setup]);
    return done ? "" : "No box for the code found on this page";
  } catch {
    return "The page changed. Try again.";
  }
}

/** What a 2FA setup page shows: its QR code's picture, if it can be read, and text that may be the key. */
export const readSetup = (page) =>
  inPage(page, () => ({ picture: globalThis.veylForm.setupPicture(), keys: globalThis.veylForm.setupKeys() })).catch(
    () => null,
  );

/** Fills a new password in. Resolves to the username typed beside it, or null. */
export const fillNew = (page, password) =>
  inPage(page, (p) => globalThis.veylForm.fillNew(p), [password]).catch(() => null);

export function explain(reply) {
  switch (reply.type) {
    case "locked":
      return "Veyl is locked";
    case "approve":
      return "One more step";
    case "has_key":
      return "That login has a 2FA key already";
    case "not_running":
      return "Veyl is not running";
    case "not_connected":
      return "Not connected to Veyl";
    default:
      return reply.message ?? "Something went wrong";
  }
}

/**
 * Which of the two helpers in pages are on. Both need access to websites. Before
 * there were two, having that access meant that saving was on.
 */
export async function switches() {
  const allowed = await chrome.permissions.contains({ origins: ["https://*/*"] });
  const { save, show } = await chrome.storage.local.get({ save: true, show: false });
  return { save: allowed && save, show: allowed && show };
}
