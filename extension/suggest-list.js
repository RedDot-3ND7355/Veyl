// The list under a login field. Shown in a frame inside a website, so it has to
// expect that website to be hostile: see `reallySeen`.
import { ask, explain, fill, fillCode, fillNew, pageIn, putCode, readSetup } from "./veyl.js";

const $ = (id) => document.getElementById(id);
const { id: tabId } = await chrome.tabs.getCurrent();
const page = await pageIn(tabId);
const tell = (message) =>
  chrome.tabs.sendMessage(tabId, message, { documentId: page.documentId }).catch(() => {});
const TINTS = ["#ffcf70", "#7ce5b5", "#ff9ccf", "#8fc7ff"];
let shown = "";
/** What the field it opened from is for: "login", "new", "code", or "setup" beside a 2FA QR code. */
const kind = new URLSearchParams(location.search).get("kind") ?? "login";
/** The suggested password, while kind is "new": { password, profile, name }. */
let made = null;
/** While kind is "setup": the login that has a key already, until Replace. */
let replacing = null;
/** While kind is "setup", once the key is in: { item, code, seconds, filled }. */
let added = null;

// ---- Not being tricked into a click ----
//
// A page could put something harmless-looking over this frame, or make it nearly
// invisible, and have the person click through it. The browser reports whether
// the list is really on screen, uncovered and undistorted.

let seenSince = 0;
const watch = new IntersectionObserver(note, { trackVisibility: true, delay: 100, threshold: [0, 0.5, 0.9] });
function note(entries) {
  const { isVisible, intersectionRatio } = entries.at(-1);
  const seen = isVisible && intersectionRatio >= 0.9;
  if (!seen) seenSince = 0;
  else seenSince ||= performance.now();
}
watch.observe($("all"));

/** For handlers: only real clicks, on a list that has been in view a moment. */
const reallySeen = (action) => async (event) => {
  const waiting = watch.takeRecords();
  if (waiting.length) note(waiting);
  if (!event.isTrusted) return;
  if (!seenSince) return say("Something on this page covers Veyl. Use its toolbar button instead.");
  if (performance.now() - seenSince > 300) await action();
};

// ---- What it shows ----

function size() {
  tell({ type: "size", height: Math.ceil($("all").getBoundingClientRect().height) });
}

function say(text) {
  $("problem").textContent = text;
  size();
}

/** "Used yesterday", from Unix seconds. */
function used(at) {
  if (!at) return "Not used yet";
  const day = (date) => Math.floor((date - date.getTimezoneOffset() * 60_000) / 86_400_000);
  const then = new Date(at * 1000);
  const days = Math.max(day(new Date()) - day(then), 0);
  if (days < 2) return days ? "Used yesterday" : "Used today";
  if (days < 30) return `Used ${days} days ago`;
  return `Used in ${then.toLocaleDateString("en", { month: "long", year: days > 300 ? "numeric" : undefined })}`;
}

function row(item, i, titled) {
  const li = $("row").content.cloneNode(true).firstElementChild;
  const name = item.username || item.title;
  li.querySelector(".tile").textContent = [...name][0].toUpperCase();
  li.querySelector(".tile").style.color = TINTS[i % TINTS.length];
  li.querySelector("b").textContent = name;
  li.querySelector("small").textContent = [titled && item.title, used(item.used_at)].filter(Boolean).join(" · ");
  if (kind === "code") li.querySelector("small").textContent = [titled && item.title, "2FA code"].filter(Boolean).join(" · ");
  li.querySelector(".do").textContent = "Fill";
  if (kind === "setup") {
    li.querySelector("b").textContent = item.title;
    li.querySelector("small").textContent = item.username || item.site;
    li.querySelector(".do").textContent = replacing === item.id ? "Replace" : "Add";
    li.firstElementChild.onclick = reallySeen(() => addKey(item));
    return li;
  }
  li.firstElementChild.onclick = reallySeen(async () => {
    const problem = await (kind === "code" ? fillCode : fill)(page, item.id);
    if (problem) return say(problem);
    tell({ type: "close" });
  });
  return li;
}

// ---- 2FA setup pages ----

/** Gives a login the key this page shows, then fills in the first code. */
async function addKey(item) {
  const setup = await readSetup(page);
  if (!setup) return say("The page changed. Try again.");
  const picture = setup.picture && (await toPng(setup.picture).catch(() => null));
  const replace = replacing === item.id;
  const reply = await ask({ type: "add_key", id: item.id, url: page.url, picture, keys: setup.keys, replace });
  if (reply.type === "has_key") {
    replacing = item.id;
    shown = "";
    await refresh();
    return say(`${item.title} has a 2FA key already. Choose Replace to use the one on this page instead.`);
  }
  if (reply.type !== "code") return say(explain(reply));
  const problem = await putCode(page, reply.code, true);
  added = { item, code: reply.code, seconds: reply.seconds_left, filled: !problem };
  showAdded();
}

/** The QR code as a PNG in base64, on white, large enough to read. */
async function toPng(picture) {
  let source;
  let url = "";
  if (picture.data?.startsWith("data:image/")) {
    const bytes = Uint8Array.from(atob(picture.data.split(",")[1]), (c) => c.charCodeAt(0));
    source = await createImageBitmap(new Blob([bytes]));
  } else if (picture.svg) {
    url = URL.createObjectURL(new Blob([picture.svg], { type: "image/svg+xml" }));
    source = new Image();
    source.src = url;
    await source.decode();
  } else return null;
  try {
    const long = Math.max(source.width, source.height);
    if (!long) return null;
    const scale = Math.min(Math.max(400 / long, 1), 800 / long);
    const [w, h] = [source.width * scale, source.height * scale].map(Math.round);
    const margin = Math.round(Math.max(w, h) * 0.1);
    const canvas = new OffscreenCanvas(w + 2 * margin, h + 2 * margin);
    const pen = canvas.getContext("2d");
    pen.fillStyle = "#fff";
    pen.fillRect(0, 0, canvas.width, canvas.height);
    pen.imageSmoothingEnabled = false;
    pen.drawImage(source, margin, margin, w, h);
    const bytes = new Uint8Array(await (await canvas.convertToBlob({ type: "image/png" })).arrayBuffer());
    let text = "";
    for (let i = 0; i < bytes.length; i += 0x8000) text += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
    return btoa(text);
  } finally {
    if (url) URL.revokeObjectURL(url);
  }
}

const spaced = (code) => (code.length === 6 ? `${code.slice(0, 3)} ${code.slice(3)}` : code);

/** The key is in: the first code, and how to finish. */
function showAdded() {
  const { item, code, seconds, filled } = added;
  const li = $("row").content.cloneNode(true).firstElementChild;
  li.querySelector(".tile").textContent = [...item.title][0].toUpperCase();
  li.querySelector(".tile").style.color = TINTS[0];
  li.querySelector("b").textContent = spaced(code);
  li.querySelector("b").classList.add("code");
  li.querySelector("small").textContent = [item.username, `${seconds} s left`].filter(Boolean).join(" · ");
  const action = li.querySelector(".do");
  action.textContent = filled ? "Filled" : "Fill";
  action.classList.add("shown");
  li.firstElementChild.onclick = reallySeen(async () => {
    const problem = await fillCode(page, item.id, true);
    if (problem) return say(problem);
    added.filled = true;
    action.textContent = "Filled";
  });
  $("heading").textContent = `Added to ${item.title}`;
  $("rows").replaceChildren(li);
  $("note").textContent = `${filled ? "Send the form to finish turning it on." : "Type this code on the site to finish."} If you stop before that, the key can be removed in Veyl's editor.`;
  $("switch").hidden = true;
  $("problem").textContent = "";
  size();
}

/** Counts down, and fetches the next code when this one runs out. */
setInterval(async () => {
  if (!added) return;
  added.seconds -= 1;
  if (added.seconds <= 0) {
    const reply = await ask({ type: "code", id: added.item.id, url: page.url });
    if (reply.type !== "code") return;
    Object.assign(added, { code: reply.code, seconds: reply.seconds_left });
    const filled = added.filled;
    showAdded();
    // The old code went into the page: it no longer works.
    if (filled) $("rows").querySelector(".do").textContent = "Fill";
    added.filled = false;
    return;
  }
  const small = $("rows").querySelector("small");
  if (small) small.textContent = [added.item.username, `${added.seconds} s left`].filter(Boolean).join(" · ");
}, 1000);

/** The one row of a suggested password. */
function suggestion() {
  const li = $("row").content.cloneNode(true).firstElementChild;
  li.querySelector(".tile").textContent = "✦";
  li.querySelector(".tile").style.color = "#9a80ff";
  li.querySelector("b").textContent = made.password;
  li.querySelector("b").classList.add("secret");
  li.querySelector("small").textContent = "Fills the password boxes and saves it";
  li.querySelector(".do").textContent = "Use";
  li.firstElementChild.onclick = reallySeen(async () => {
    const { password, profile } = made;
    const typed = await fillNew(page, password);
    if (!typed) return say("No box for a new password found on this page");
    // Saved now: if the site fails after creating the account, nothing is lost.
    const reply = await ask({ type: "save", url: page.url, username: typed.username, password, profile });
    if (reply.type !== "done") return say(explain(reply));
    tell({ type: "close" });
  });
  return li;
}

async function suggest(again = false) {
  if (made && !again) return;
  const reply = await ask({ type: "generate" });
  if (reply.type !== "generated") return shut(reply, false);
  made = reply;
  $("list").hidden = false;
  $("shut").hidden = true;
  $("problem").textContent = "";
  $("heading").textContent = "Use a new password";
  $("rows").replaceChildren(suggestion());
  $("profile").textContent = `Saves to ${reply.name}`;
  $("switch").textContent = "Try another";
  $("all").hidden = false;
  size();
  if (document.hasFocus()) start();
}

/** Says why there is no list, with a button to the app. */
function shut(reply, empty) {
  $("list").hidden = true;
  $("shut").hidden = false;
  $("title").textContent = empty ? (kind === "code" ? "No 2FA code here" : "No login here") : explain(reply);
  $("text").textContent = empty
    ? kind === "code"
      ? `No login for this site in ${reply.profile} has a 2FA key.`
      : `Nothing saved for this site in ${reply.profile}.`
    : reply.type === "approve"
      ? `Choose Allow in Veyl to let ${reply.browser} in.`
      : reply.type === "not_running"
        ? "Open the app to see your logins."
        : "Unlock the app to see your logins.";
  $("open").textContent = empty ? "Switch profile" : ["approve", "not_running"].includes(reply.type) ? "Open Veyl" : "Unlock Veyl";
  $("all").hidden = false;
  size();
  if (document.hasFocus()) start();
}

async function refresh() {
  if (kind === "new") return suggest();
  if (added) return;
  const reply = await ask({ type: "list", url: page.url });
  if (reply.type === "list" && kind === "code") reply.matches = reply.matches.filter((m) => m.totp);
  const text = JSON.stringify(reply);
  if (text === shown) return;
  shown = text;
  const open = reply.type === "list";
  // Unlocked, but nothing for this site in that profile.
  const empty = open && !reply.matches.length;
  $("problem").textContent = "";
  if (open) document.documentElement.style.setProperty("--a", reply.color);
  if (!open || empty) return shut(reply, empty);
  $("list").hidden = false;
  $("shut").hidden = true;
  if (kind === "code") $("heading").textContent = "Fill a 2FA code";
  if (kind === "setup") {
    $("heading").textContent = "Keep 2FA codes in Veyl?";
    $("note").textContent = "Reads the QR code on this page. If there is none, the setup key written under it.";
  }
  const titled = new Set(reply.matches.map((m) => m.title)).size > 1;
  $("rows").replaceChildren(...reply.matches.map((m, i) => row(m, i, titled)));
  $("profile").textContent = reply.profile;
  $("all").hidden = false;
  size();
  if (document.hasFocus()) start();
}

const buttons = () => [...document.querySelectorAll("button")].filter((b) => b.checkVisibility());
const start = () => buttons()[0]?.focus();
addEventListener("focus", () => document.activeElement === document.body && start());

addEventListener("keydown", (e) => {
  const all = buttons();
  const now = all.indexOf(document.activeElement);
  if (e.key === "Escape") tell({ type: "close", back: true });
  else if (e.key === "ArrowDown") all[Math.min(now + 1, all.length - 1)]?.focus();
  else if (e.key === "ArrowUp") now > 0 ? all[now - 1].focus() : tell({ type: "close", back: true });
  else return;
  e.preventDefault();
});

const toApp = reallySeen(async () => {
  const reply = await ask({ type: "open" });
  if (reply.type !== "done") say(explain(reply));
});
$("switch").onclick = kind === "new" ? reallySeen(() => suggest(true)) : toApp;
$("open").onclick = toApp;

// Only ever straight inside the page that it fills.
if (page && parent === top) {
  await refresh();
  // Notices an unlock while this stays open.
  setInterval(() => document.visibilityState === "visible" && refresh(), 2000);
}
