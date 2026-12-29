// The keyboard shortcut, saving logins, and the number on the button.
import { ask, currentPage, fill, switches } from "./veyl.js";

chrome.commands.onCommand.addListener(async (command) => {
  if (command !== "fill") return;
  const page = await currentPage();
  if (page) {
    const reply = await ask({ type: "list", url: page.url });
    // With a choice to make or a problem to explain, show the popup instead.
    if (reply.type === "list" && reply.matches.length === 1) {
      if (!(await fill(page, reply.matches[0].id))) return tick(page.tabId);
    }
  }
  chrome.action.openPopup().catch(() => {});
});

/** A brief tick on the toolbar button. */
async function tick(tabId) {
  const before = await chrome.action.getBadgeText({ tabId });
  await badge(tabId, "✓", "#7ce5b5");
  setTimeout(() => badge(tabId, before === "+" || before === "✓" ? "" : before), 1800);
}

/** Text on the toolbar button, for one tab. The tab may be gone by now. */
async function badge(tabId, text, color = "#4fd8ff") {
  await chrome.action.setBadgeBackgroundColor({ tabId, color }).catch(() => {});
  await chrome.action.setBadgeText({ tabId, text }).catch(() => {});
}

// ---- Logins on their way to being saved ----
//
// Kept per tab in session storage: in memory only, out of reach of pages, and
// gone when the browser closes. Dropped after five minutes at the latest.
//
//   { url, username, password, at, offer? }
//
// `offer` holds what the app said about it, once it is worth asking about.

const HELD = 5 * 60_000;
const key = (tabId) => `login-${tabId}`;

async function held(tabId) {
  const login = (await chrome.storage.session.get(key(tabId)))[key(tabId)];
  if (!login) return null;
  if (Date.now() - login.at < HELD) return login;
  await drop(tabId);
  return null;
}

async function hold(tabId, login) {
  await chrome.storage.session.set({ [key(tabId)]: login });
  await chrome.alarms.create("sweep", { delayInMinutes: 5.5 });
}

async function drop(tabId) {
  await chrome.storage.session.remove(key(tabId));
  if ((await chrome.action.getBadgeText({ tabId }).catch(() => "")) === "+") await badge(tabId, "");
}

chrome.alarms.onAlarm.addListener(async () => {
  for (const name of Object.keys(await chrome.storage.session.get(null))) {
    if (name.startsWith("login-")) await held(Number(name.slice("login-".length)));
  }
});
chrome.tabs.onRemoved.addListener(drop);

const hostOf = (url) => new URL(url).host;
const never = async () => (await chrome.storage.local.get({ never: [] })).never;

/** Asks the app about a held login. Resolves to it if it is worth offering. */
async function consider(tabId) {
  const login = await held(tabId);
  if (!login?.password) return null;
  const { url, username, password } = login;
  const reply = await ask({ type: "check", url, username, password });
  // Busy, or without a vault yet: keep it, in case asking again goes better.
  if (reply.type === "error") return null;
  const offer =
    reply.type === "check"
      ? reply
      : ["approve", "not_running"].includes(reply.type)
        ? { status: reply.type }
        : null;
  if (!offer || offer.status === "known") {
    await drop(tabId);
    return null;
  }
  // The person may have sent another login meanwhile. That one gets its own turn.
  if ((await held(tabId))?.at !== login.at) return null;
  login.offer = offer;
  await hold(tabId, login);
  return login;
}

/** Shows the offer: a mark on the button, and the popup if the tab is in front. */
async function offer(tabId) {
  await badge(tabId, "+");
  const tab = await chrome.tabs.get(tabId).catch(() => null);
  // Fails if the window is not in front. The mark stays, so nothing is lost.
  if (tab?.active) await chrome.action.openPopup({ windowId: tab.windowId }).catch(() => {});
}

/** From capture.js, in a page. The address comes from the browser, not the page. */
async function fromPage(message, { tab, url }) {
  if (message.type === "sent") {
    const username = String(message.username ?? "");
    const password = String(message.password ?? "");
    if ((await never()).includes(hostOf(url))) return;
    const before = await held(tab.id);
    // The username may have been asked for on the page before this one.
    const earlier = before && !before.password && hostOf(before.url) === hostOf(url);
    if (!password && before?.password) return;
    await hold(tab.id, {
      url,
      username: username || (earlier ? before.username : ""),
      password,
      at: Date.now(),
    });
  } else if (message.type === "arrived" && !message.asks) {
    const login = await held(tab.id);
    if (login?.password && !login.offer && (await consider(tab.id))) await offer(tab.id);
  }
}

/**
 * From suggest.js: the page has a login, sign-up or 2FA form. Counts the logins
 * for it, and says whether there is anything to show there, but not what.
 *
 *   show: worth a list on login fields      rows: logins for the site
 *   codes: of those, ones with 2FA codes    reachable: the app can answer, or be opened
 *   open: a vault is open and lets this browser in
 */
async function count({ tab, url }) {
  if (!(await switches()).show) return { show: false, rows: 0, codes: 0, reachable: false, open: false };
  const reply = await ask({ type: "list", url });
  const open = reply.type === "list";
  const rows = open ? reply.matches.length : 0;
  const codes = open ? reply.matches.filter((m) => m.totp).length : 0;
  if (!(await held(tab.id))?.offer) await badge(tab.id, rows ? String(rows) : "");
  const reachable = open || ["approve", "locked", "not_running"].includes(reply.type);
  return { show: rows > 0 || (reachable && !open), rows, codes, reachable, open };
}

/** What the popup may know. The password itself stays here. */
const shown = (login) =>
  login?.offer && {
    host: hostOf(login.url),
    username: login.username,
    length: [...login.password].length,
    ...login.offer,
  };

/** Offers again as soon as the app can say which profiles exist. */
async function offerOnceRunning(tabId) {
  for (let i = 0; i < 20; i++) {
    await new Promise((done) => setTimeout(done, 1000));
    const login = await consider(tabId);
    if (login && !["approve", "not_running"].includes(login.offer.status)) return offer(tabId);
  }
}

const popup = {
  // Asks again, because Veyl may have been opened or unlocked since.
  offer: async ({ tabId }) => ((await held(tabId))?.offer ? shown(await consider(tabId)) : null),

  /** A login that the person asked to save, read from the page by the popup. */
  typed: async ({ tabId, url, username, password }) => {
    await hold(tabId, { url, username, password, at: Date.now() });
    const offer = shown(await consider(tabId));
    return offer ?? { status: (await held(tabId)) ? "unavailable" : "known" };
  },

  save: async ({ tabId, username, profile }) => {
    const login = await held(tabId);
    if (!login) return { type: "error", message: "That login is no longer here" };
    const { url, password } = login;
    const reply = await ask({ type: "save", url, username, password, profile });
    if (["done", "unlock"].includes(reply.type)) {
      await drop(tabId);
      if (reply.type === "done") await tick(tabId);
    }
    return reply;
  },

  start: async ({ tabId }) => {
    const reply = await ask({ type: "open" });
    // Not awaited: the popup can close meanwhile.
    if (reply.type === "done") offerOnceRunning(tabId);
    return reply;
  },

  dismiss: async ({ tabId, forever }) => {
    const login = await held(tabId);
    if (login && forever) {
      const hosts = new Set(await never()).add(hostOf(login.url));
      await chrome.storage.local.set({ never: [...hosts] });
    }
    await drop(tabId);
  },
};

chrome.runtime.onMessage.addListener((message, sender, respond) => {
  if (sender.id !== chrome.runtime.id) return;
  if (sender.url === chrome.runtime.getURL("popup.html") && Object.hasOwn(popup, message.type)) {
    popup[message.type](message).then(respond);
    return true;
  }
  if (sender.tab && sender.frameId === 0 && sender.url?.startsWith("https://")) {
    if (message.type === "form") {
      count(sender).then(respond);
      return true;
    }
    fromPage(message, sender);
  }
});

// ---- What runs in pages ----

const PAGES = { origins: ["https://*/*"] };
const SCRIPTS = {
  save: { js: ["form.js", "capture.js"], runAt: "document_start" },
  show: { js: ["form.js", "suggest.js"], runAt: "document_idle" },
};

/** The browser runs the scripts on pages that load from now on, not on these. */
async function startOnOpenPages(id) {
  const tabs = await chrome.tabs.query({ url: PAGES.origins, discarded: false });
  const start = (tab) =>
    chrome.scripting.executeScript({ target: { tabId: tab.id }, files: SCRIPTS[id].js });
  // Some pages are off limits to every extension.
  await Promise.allSettled(tabs.map(start));
}

/** Runs each script on pages exactly when the person has allowed it. */
async function sync() {
  const on = await switches();
  const running = await chrome.scripting.getRegisteredContentScripts();
  // Left by earlier versions.
  const old = running.map((r) => r.id).filter((id) => !Object.hasOwn(SCRIPTS, id));
  if (old.length) await chrome.scripting.unregisterContentScripts({ ids: old });
  for (const [id, script] of Object.entries(SCRIPTS)) {
    const runs = running.some((r) => r.id === id);
    if (on[id] && !runs) {
      await chrome.scripting.registerContentScripts([
        { id, matches: PAGES.origins, persistAcrossSessions: true, ...script },
      ]);
      await startOnOpenPages(id);
    } else if (!on[id] && runs) {
      await chrome.scripting.unregisterContentScripts({ ids: [id] });
    }
  }
}

// One at a time, as several of these can happen together.
let turn = Promise.resolve();
const later = () => {
  turn = turn.then(sync).catch(console.error);
};
chrome.permissions.onAdded.addListener(later);
chrome.permissions.onRemoved.addListener(later);
chrome.storage.local.onChanged.addListener(later);
chrome.runtime.onInstalled.addListener(later);
chrome.runtime.onStartup.addListener(async () => {
  later();
  await turn;
  // Pages from last time can be quicker than the browser's own start.
  const on = await switches();
  for (const id of Object.keys(SCRIPTS)) if (on[id]) await startOnOpenPages(id);
});
