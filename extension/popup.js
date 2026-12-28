import { ask, currentPage, explain, fill, hasTyped, readTyped, switches } from "./veyl.js";

const $ = (id) => document.getElementById(id);
const page = await currentPage();
const host = page && /^https?:/.test(page.url) ? new URL(page.url).host : "";
// Empty if the browser gave the key to something else.
const shortcut = (await chrome.commands.getAll()).find((c) => c.name === "fill")?.shortcut;
let latest = 0;

function say(text, good = false) {
  $("status").textContent = text;
  $("status").className = good ? "good" : "";
}

function row(item, here) {
  const li = $("row").content.cloneNode(true).firstElementChild;
  const name = item.title || "Untitled";
  li.querySelector(".letter").textContent = [...name][0].toUpperCase();
  li.querySelector("b").textContent = name;
  li.querySelector("small").textContent = (here ? item.username : item.site || item.username) || "No username";
  li.querySelector(".do").textContent = here ? "Fill" : "";
  const main = li.querySelector(".main");
  main.setAttribute("aria-label", here ? `Fill ${name}, ${item.username}` : `Copy password for ${name}`);
  main.onclick = here ? () => fillIn(item) : () => copy(item, "password");
  for (const [part, what] of [["user", "username"], ["pass", "password"]]) {
    const button = li.querySelector(`.${part}`);
    button.title = `Copy ${what}`;
    button.setAttribute("aria-label", `Copy ${what} for ${name}`);
    button.onclick = () => copy(item, what);
  }
  return li;
}

async function fillIn(item) {
  const problem = await fill(page, item.id);
  if (problem) return say(problem);
  window.close();
}

/** The app does the copying, so the password never comes here. */
async function copy(item, what) {
  const reply = await ask({ type: "copy", id: item.id, what });
  if (reply.type !== "done") return say(explain(reply));
  say(`${what === "password" ? "Password" : "Username"} copied. Veyl will clear it soon.`, true);
}

async function refresh() {
  const turn = ++latest;
  const reply = await ask({ type: "list", url: page?.url ?? "", query: $("search").value });
  if (turn !== latest || !$("offer").hidden) return; // A later keystroke has already asked again.
  const open = reply.type === "list";
  const wasOpen = !$("vault").hidden;
  $("vault").hidden = !open;
  $("notice").hidden = open;
  if (!open) return showNotice(reply);

  document.documentElement.style.setProperty("--a", reply.color);
  $("profile").textContent = reply.profile;
  $("here-title").textContent = host || "This page";
  if (reply.matches.length) {
    $("here").replaceChildren(...reply.matches.map((m) => row(m, true)));
  } else {
    const li = document.createElement("li");
    li.className = "empty";
    li.textContent = host ? "No login saved for this site. If you expected one, check the address above carefully." : "Veyl cannot fill in this page.";
    $("here").replaceChildren(li);
  }
  $("hint").textContent = `Next time, ${shortcut} fills this without opening Veyl.`;
  $("hint").hidden = !shortcut || reply.matches.length !== 1;
  const searching = $("search").value.trim() !== "";
  $("others-part").hidden = !searching;
  $("others").replaceChildren(...reply.others.map((o) => row(o, false)));
  if (searching && !reply.others.length) {
    const li = document.createElement("li");
    li.className = "empty";
    li.textContent = "Nothing else matches.";
    $("others").replaceChildren(li);
  }
  if (!wasOpen) (reply.matches.length ? $("here").querySelector(".main") : $("search")).focus();
}

function showNotice(reply) {
  $("profile").textContent = "";
  const text = {
    approve: `Veyl wants to know if ${reply.browser} may connect. Open it and choose Allow.`,
    locked: "Unlock it in the app, then come back here.",
    not_running: "Start it and unlock your vault to fill logins.",
    not_connected: "In the Veyl app, open Settings and turn on Browser extension.",
  };
  $("notice-title").textContent = explain(reply);
  $("notice-text").textContent = text[reply.type] ?? "Try again in a moment.";
  // Without the helper there is no way to reach the app from here.
  $("open").hidden = reply.type === "not_connected";
}

$("open").onclick = async () => {
  const reply = await ask({ type: "open" });
  if (reply.type !== "done") say(explain(reply));
};

let typing;
$("search").oninput = () => {
  clearTimeout(typing);
  typing = setTimeout(refresh, 120);
};

// ---- Saving a login ----

const PAGES = { origins: ["https://*/*"] };
const tab = page?.tabId ?? (await chrome.tabs.query({ active: true, currentWindow: true }))[0]?.id;
const tell = (type, more) => chrome.runtime.sendMessage({ type, tabId: tab, ...more });

function showOffer(offer) {
  for (const part of ["vault", "notice", "footer"]) $(part).hidden = true;
  $("offer").hidden = false;
  say("");
  const asking = offer.status === "approve";
  const stopped = asking || offer.status === "not_running";
  const changed = offer.status === "changed";
  $("offer-title").textContent = changed ? `Update ${offer.title}?` : "Save this login?";
  $("offer-host").textContent = offer.host;
  $("offer-user").value = offer.username;
  $("offer-secret").textContent = `Password: ${"•".repeat(Math.min(offer.length, 24))}`;
  $("offer-to").hidden = stopped;

  const profiles = offer.profiles ?? [];
  const pick = profiles.find((p) => p.open) ?? profiles[0];
  if (pick) document.documentElement.style.setProperty("--a", pick.color);
  $("offer-profiles").replaceChildren(
    ...profiles.map((p) => {
      const pill = document.createElement("label");
      pill.className = "pill";
      pill.style.setProperty("--c", p.color);
      const radio = Object.assign(document.createElement("input"), {
        type: "radio",
        name: "profile",
        value: p.id,
        checked: p === pick,
      });
      radio.onchange = explainChoice;
      const name = Object.assign(document.createElement("span"), { textContent: p.name });
      pill.append(radio, document.createElement("i"), name);
      return pill;
    }),
  );
  const chosen = () => profiles.find((p) => p.id === document.querySelector("[name=profile]:checked")?.value);
  function explainChoice() {
    const p = chosen();
    $("offer-note").textContent = asking
      ? "Veyl wants to know if this browser may connect. Open it and choose Allow, and this comes back."
      : stopped
      ? "Veyl is not running. Open it, and this comes back so you can choose where to save."
      : !p?.open
        ? `${p?.name} is locked. Veyl will ask you to unlock it, then save this.`
        : changed && p === pick
          ? "The old password is kept in the entry, in case you need it."
          : "";
    $("offer-note").hidden = !$("offer-note").textContent;
    $("offer-save").textContent = stopped ? "Open Veyl" : changed && p === pick ? "Update password" : "Save login";
  }
  explainChoice();

  $("offer-save").onclick = async () => {
    $("offer-save").disabled = true;
    const reply = stopped
      ? await tell("start")
      : await tell("save", { username: $("offer-user").value, profile: chosen().id });
    $("offer-save").disabled = false;
    if (["done", "unlock"].includes(reply.type)) return window.close();
    say(explain(reply));
  };
  $("offer-later").onclick = () => tell("dismiss").then(() => window.close());
  $("offer-never").onclick = () => tell("dismiss", { forever: true }).then(() => window.close());
  // Opens by itself, so a key meant for the page must not press anything here.
  document.activeElement?.blur();
}

const on = await switches();
const showSwitches = () => {
  for (const which of ["show", "save"]) $(which).checked = on[which];
  $("access-note").hidden = on.show || on.save;
};
showSwitches();
for (const which of ["show", "save"]) {
  $(which).onchange = async () => {
    const want = { ...on, [which]: $(which).checked };
    // Noted first: the browser asks the person itself, which may close this
    // popup. If they refuse, both count as off whatever is noted here.
    await chrome.storage.local.set(want);
    if (want.show || want.save) await chrome.permissions.request(PAGES);
    else await chrome.permissions.remove(PAGES);
    Object.assign(on, await switches());
    showSwitches();
    if (on[which]) say("On", true);
  };
}

$("typed").onclick = async () => {
  const login = await readTyped(page);
  if (!login?.password) return say("There is no password typed on this page");
  const offer = await tell("typed", { url: page.url, ...login });
  if (offer.status === "known") return say("That login is already saved", true);
  if (offer.status === "unavailable") return say("Veyl cannot save it right now. Is there a vault yet?");
  showOffer(offer);
};

const waiting = await tell("offer");
if (waiting) {
  showOffer(waiting);
} else {
  await refresh();
  $("footer").hidden = false;
  $("typed").hidden = !host || !(await hasTyped(page));
  // Notices an unlock while the popup stays open.
  setInterval(() => $("vault").hidden && $("offer").hidden && refresh(), 1500);
}
