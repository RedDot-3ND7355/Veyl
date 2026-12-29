// The list under a login field. Shown in a frame inside a website, so it has to
// expect that website to be hostile: see `reallySeen`.
import { ask, explain, fill, fillCode, fillNew, pageIn } from "./veyl.js";

const $ = (id) => document.getElementById(id);
const { id: tabId } = await chrome.tabs.getCurrent();
const page = await pageIn(tabId);
const tell = (message) =>
  chrome.tabs.sendMessage(tabId, message, { documentId: page.documentId }).catch(() => {});
const TINTS = ["#ffcf70", "#7ce5b5", "#ff9ccf", "#8fc7ff"];
let shown = "";
/** What the field it opened from is for: "login", "new" or "code". */
const kind = new URLSearchParams(location.search).get("kind") ?? "login";
/** The suggested password, while kind is "new": { password, profile, name }. */
let made = null;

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
  li.firstElementChild.onclick = reallySeen(async () => {
    const problem = await (kind === "code" ? fillCode : fill)(page, item.id);
    if (problem) return say(problem);
    tell({ type: "close" });
  });
  return li;
}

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
