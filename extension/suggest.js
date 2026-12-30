// Runs on pages only while "Show logins on login forms" is on. Puts Veyl's mark
// in login fields and opens the list under them.
//
// The list is suggest.html, a page of the extension in a frame of its own. The
// website cannot look inside it, and neither does this script need to: it only
// says where the frame goes.
if (!globalThis.veylSuggest) {
  globalThis.veylSuggest = true;
  const MARK = 28;
  const GAP = 8;
  const form = globalThis.veylForm;
  const host = document.createElement("div");
  // Closed, and made by this script's own copy of the DOM functions, so that
  // the page has no way in.
  const root = host.attachShadow({ mode: "closed" });
  // Not a <style> element, which the security rules of some sites forbid.
  const style = new CSSStyleSheet();
  style.replaceSync(`
    button { all: initial; position: fixed; width: ${MARK}px; height: ${MARK}px; cursor: pointer; }
    button:hover { filter: brightness(1.4); }
    svg { display: block; }
    iframe { position: fixed; border: 0; border-radius: 20px; color-scheme: dark; box-shadow: 0 18px 44px #08102261; }
    [role=status] { position: fixed; width: 1px; height: 1px; overflow: hidden; clip-path: inset(50%); }`);
  root.adoptedStyleSheets = [style];
  const status = document.createElement("div");
  status.setAttribute("role", "status");
  root.append(status);
  // The page's own style rules must not reach the host.
  const BARE = {
    all: "initial", position: "fixed", inset: "0 auto auto 0", width: "0", height: "0",
    overflow: "visible", border: "0", padding: "0", margin: "0", background: "none", display: "block",
  };
  for (const [name, value] of Object.entries(BARE)) host.style.setProperty(name, value, "important");
  host.popover = "manual";

  /** Login fields, each with its mark. */
  const marks = new Map();
  /** What each marked field is for: "login", "new", "code", or "setup" for a 2FA QR code. */
  const kinds = new Map();
  /** What background.js said: { show, rows }. */
  let state = null;
  /** The open list: { frame, field, height }. */
  let list = null;
  let asked = 0;
  /** The QR code whose card opened by itself already. Once is enough. */
  let offered = null;
  let byKey = false;
  let timer = 0;

  const alive = () => Boolean(chrome.runtime?.id);

  function mark(field) {
    const button = document.createElement("button");
    button.tabIndex = -1;
    button.setAttribute("aria-label", "Veyl logins");
    button.innerHTML = `<svg aria-hidden="true" width="${MARK}" height="${MARK}" viewBox="0 0 56 56">
      <rect x=".5" y=".5" width="55" height="55" rx="15" fill="#0a1326" stroke="#40618a"/>
      <g transform="translate(10 10) scale(.9)"><path d="M3 5C12 6 15 14 20 35C11 30 5 20 3 5Z" fill="#4fd8ff"/>
      <path d="M37 5C28 6 21 14 15 33L20 35C30 30 35 20 37 5Z" fill="#9a80ff" fill-opacity=".85"/></g></svg>`;
    // Keeps the caret where it is.
    button.addEventListener("mousedown", (e) => e.preventDefault());
    button.addEventListener("click", (e) => {
      if (!e.isTrusted) return;
      if (list?.field === field) return close();
      field.focus();
      open(field);
    });
    return button;
  }

  /** The topmost element at a point, looking from where `field` lives. */
  const at = (field, x, y) => field.getRootNode().elementFromPoint(x, y);

  /** Puts a mark at the right end of its field, clear of the site's own buttons. */
  function place(field, button) {
    const box = field.getBoundingClientRect();
    if (kinds.get(field) === "setup") {
      // Beside the QR code, never on it: a phone may still scan it.
      const outside = box.right + 6 + MARK <= innerWidth;
      Object.assign(button.style, {
        display: "block", left: `${outside ? box.right + 6 : box.right - MARK - 4}px`, top: `${box.top + 4}px`,
        width: `${MARK}px`, height: `${MARK}px`,
      });
      return;
    }
    const y = box.top + box.height / 2;
    button.style.display = "none";
    const middle = at(field, box.left + box.width / 2, y);
    // Behind a menu bar or another box. Labels may lie on top of a field.
    const covered = middle !== field && !middle?.closest("label") && !field.parentElement?.contains(middle);
    if (covered || box.width < 120 || box.height < 18) return;
    const size = Math.min(MARK, box.height - 4);
    // Edge draws an eye of its own in password fields.
    const eye = field.type === "password" && navigator.userAgentData?.brands.some((b) => /Edge/.test(b.brand));
    let left = box.right - size - (eye ? 40 : 10);
    for (let i = 0; i < 4 && left > box.left + box.width / 2; i++, left -= 8) {
      const taken = [left, left + size / 2, left + size].map((x) => at(field, x, y)).find((el) => el !== field);
      if (!taken) break;
      const other = taken?.getBoundingClientRect();
      if (other && other.left > box.left + box.width / 2) left = Math.min(left, other.left - size);
    }
    Object.assign(button.style, {
      display: "block", left: `${left}px`, top: `${y - size / 2}px`, width: `${size}px`, height: `${size}px`,
    });
    button.firstElementChild.setAttribute("width", size);
    button.firstElementChild.setAttribute("height", size);
  }

  function placeList() {
    if (!list) return;
    const { frame, field, height } = list;
    const box = field.getBoundingClientRect();
    if (!field.isConnected || box.width === 0 || box.bottom < 0 || box.top > innerHeight) return close();
    if (kinds.get(field) === "setup") return placeBeside(frame, box, height);
    const width = Math.min(Math.max(box.width, 300), 420, innerWidth - 16);
    const below = innerHeight - box.bottom - GAP;
    const up = below < height && box.top - GAP > below;
    const left = Math.min(Math.max(box.left, 8), Math.max(innerWidth - width - 8, 8));
    const top = up ? Math.max(box.top - GAP - height, 0) : box.bottom + GAP;
    const next = [left, top, width, height].map((n) => `${Math.round(n)}px`);
    ["left", "top", "width", "height"].forEach((side, i) => {
      // Only when it moved: every change restarts the frame's own checks.
      if (frame.style[side] !== next[i]) frame.style[side] = next[i];
    });
  }

  /** To the right of the QR code if there is room, else under it. */
  function placeBeside(frame, box, height) {
    const width = Math.min(380, innerWidth - 16);
    const right = box.right + GAP + MARK + GAP;
    const beside = right + width + 8 <= innerWidth;
    const left = beside ? right : Math.min(Math.max(box.left, 8), Math.max(innerWidth - width - 8, 8));
    const top = beside
      ? Math.min(Math.max(box.top, 8), Math.max(innerHeight - height - 8, 8))
      : box.bottom + GAP;
    const next = [left, top, width, height].map((n) => `${Math.round(n)}px`);
    ["left", "top", "width", "height"].forEach((side, i) => {
      if (frame.style[side] !== next[i]) frame.style[side] = next[i];
    });
  }

  function placeAll() {
    if (!marks.size) return;
    marks.forEach((button, field) => place(field, button));
    placeList();
  }

  /** Where the host has to be to show above everything and still take clicks. */
  function attach() {
    const field = marks.keys().next().value;
    let parent = document.documentElement;
    // An open modal dialog makes everything outside it dead to clicks.
    for (let el = field; el; el = el.parentElement ?? el.getRootNode().host) {
      if (el.matches("dialog:modal")) {
        parent = el;
        break;
      }
    }
    if (host.parentElement !== parent) parent.append(host);
    if (!host.matches(":popover-open")) host.showPopover();
  }

  /** Finds the login fields again, and asks whether there are logins for them. */
  async function look(again = false) {
    if (!alive()) return stop();
    const logins = form.loginFields();
    const fresh = form.newSecrets();
    const codes = form.codeFields();
    const qr = form.setupCode();
    if (!logins.length && !fresh.length && !codes.length && !qr) {
      if (marks.size) clear();
      return;
    }
    if (!state || (again && Date.now() - asked > 1500)) {
      asked = Date.now();
      state = await chrome.runtime.sendMessage({ type: "form" }).catch(() => null);
    }
    kinds.clear();
    if (state?.show) logins.forEach((f) => kinds.set(f, "login"));
    if (state?.reachable) fresh.forEach((f) => kinds.set(f, "new"));
    // Several one-character boxes: one mark, on the first.
    const code = codes.filter((f) => f.maxLength !== 1 || f === codes.find((c) => c.maxLength === 1));
    if (state?.codes || (state?.reachable && !state.open)) code.forEach((f) => kinds.set(f, "code"));
    if (qr && (state?.rows || (state?.reachable && !state.open))) kinds.set(qr, "setup");
    const fields = [...kinds.keys()];
    if (!fields.length) return clear();
    for (const [field, button] of marks) {
      if (fields.includes(field)) continue;
      button.remove();
      marks.delete(field);
    }
    for (const field of fields) {
      if (marks.has(field)) continue;
      const button = mark(field);
      if (kinds.get(field) === "setup") button.setAttribute("aria-label", "Add this 2FA key to Veyl");
      marks.set(field, button);
      root.append(button);
    }
    attach();
    placeAll();
    timer ||= setInterval(placeAll, 300);
    if (qr && kinds.has(qr) && offered !== qr && !list) {
      offered = qr;
      open(qr);
    }
  }

  function clear() {
    close();
    clearInterval(timer);
    timer = 0;
    marks.forEach((button) => button.remove());
    marks.clear();
    host.remove();
  }

  function open(field) {
    if (!marks.has(field) || list?.field === field) return;
    close();
    attach();
    const frame = document.createElement("iframe");
    frame.title = "Veyl logins";
    // Lets it load on sites that refuse frames from elsewhere (COEP).
    frame.credentialless = true;
    const kind = kinds.get(field) ?? "login";
    frame.src = `${chrome.runtime.getURL("suggest.html")}?kind=${kind}`;
    // A first guess. The frame says how tall it is once it knows.
    const rows = kind === "new" ? 1 : kind === "code" ? state.codes : state.rows;
    const note = kind === "setup" ? 44 : 0;
    list = { frame, field, height: (rows ? 106 + 70 * Math.min(rows, 4) : 166) + note };
    placeList();
    root.append(frame);
    form.choose(field);
    status.textContent =
      kind === "setup"
        ? "Veyl can keep the 2FA codes for this site. Press the down arrow to choose a login."
        : kind === "new"
        ? "Veyl can suggest a new password. Press the down arrow to see it."
        : kind === "code"
          ? "Veyl 2FA codes. Press the down arrow to choose one."
          : "Veyl logins. Press the down arrow to choose one.";
  }

  function close() {
    if (!list) return;
    list.frame.remove();
    list = null;
    form.choose(null);
    status.textContent = "";
  }

  /** The field that an event really happened in, even inside a web component. */
  const fieldOf = (event) => {
    const el = event.composedPath()[0];
    return el instanceof HTMLInputElement ? el : null;
  };

  async function wanted(field) {
    await look();
    open(field);
  }

  // Scripts in the page can fake events but not `isTrusted`. Being focused is
  // not enough: many pages do that by themselves.
  addEventListener("click", (e) => {
    if (!e.isTrusted || e.composedPath()[0] === host) return;
    const field = fieldOf(e);
    if (field) wanted(field);
    if (field !== list?.field) close();
  }, true);
  addEventListener("keydown", (e) => {
    if (!e.isTrusted) return;
    byKey = e.key === "Tab";
    if (!list || e.composedPath()[0] === host) return;
    if (e.key === "ArrowDown") {
      e.preventDefault();
      e.stopImmediatePropagation();
      list.frame.focus();
    } else if (e.key === "Escape") {
      e.preventDefault();
      e.stopImmediatePropagation();
      close();
    } else if (e.key === "Tab" || e.key === "Enter") close();
  }, true);
  addEventListener("focusin", (e) => {
    const field = fieldOf(e);
    if (field && byKey) wanted(field);
    byKey = false;
  }, true);
  // Someone who types does not need the list.
  addEventListener("input", (e) => e.isTrusted && close(), true);

  chrome.runtime.onMessage.addListener((message, sender) => {
    if (sender.id !== chrome.runtime.id || !list) return;
    if (message.type === "size") {
      list.height = Math.min(Math.max(Number(message.height) || 0, 60), 420);
      placeList();
    } else if (message.type === "close") {
      const { field } = list;
      close();
      if (message.back) field.focus();
    }
  });

  addEventListener("scroll", placeAll, { capture: true, passive: true });
  addEventListener("resize", placeAll);
  // The app may have been locked or unlocked meanwhile.
  addEventListener("focus", (e) => e.target === window && look(true));

  let soon = 0;
  const changes = new MutationObserver(() => {
    soon ||= setTimeout(() => {
      soon = 0;
      look();
    }, 700);
  });
  changes.observe(document.documentElement, { childList: true, subtree: true });

  /** The extension was updated or removed: this copy can no longer do anything. */
  function stop() {
    changes.disconnect();
    clear();
  }

  look();
}
