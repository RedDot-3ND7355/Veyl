// Runs inside pages, in the extension's own isolated world: finds login fields,
// fills them, and reads what was typed. Kept apart from everything else because
// it is the only code of Veyl's that touches a page.
globalThis.veylForm ??= (() => {
  function inputs() {
    const found = [];
    const collect = (root) => {
      for (const el of root.querySelectorAll("*")) {
        if (el instanceof HTMLInputElement) found.push(el);
        if (el.shadowRoot) collect(el.shadowRoot);
      }
    };
    collect(document);
    return found;
  }

  /** Something a person could see and type in. */
  function usable(el) {
    const box = el.getBoundingClientRect();
    return (
      !el.disabled &&
      !el.readOnly &&
      box.width > 20 &&
      box.height > 8 &&
      box.right > 0 &&
      box.bottom + scrollY > 0 &&
      el.checkVisibility({ opacityProperty: true, visibilityProperty: true })
    );
  }

  // The field that the person chose a login for. Set by suggest.js.
  let chosen = null;

  const hint = (el) => (el.autocomplete || "").toLowerCase();
  const isCode = (el) => hint(el).includes("one-time-code");
  const isNew = (el) => hint(el).includes("new-password");
  const isName = (el) =>
    ["text", "email", "tel"].includes(el.type) &&
    !isCode(el) &&
    !/search|captcha|coupon|otp/i.test(`${el.name} ${el.id} ${el.role ?? ""}`);
  const looksLikeName = (el) =>
    el.type === "email" || /user|login|e-?mail/i.test(`${hint(el)} ${el.name} ${el.id}`);

  /** The username field that goes with a password field. */
  function nameFor(shown, secret) {
    const before = shown
      .slice(0, shown.indexOf(secret))
      .filter((el) => isName(el) && el.form === secret.form);
    return before.find((el) => hint(el).includes("username")) ?? before.at(-1);
  }

  /** For sites that ask for the username first and the password later. */
  function nameAlone(shown) {
    const names = shown.filter(isName);
    return names.find((el) => /username|email/.test(hint(el))) ?? names.find(looksLikeName);
  }

  function put(el, value) {
    if (!el || !value) return false;
    el.focus();
    // Past any setter that a page framework has put on the element.
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value").set.call(el, value);
    el.dispatchEvent(
      new InputEvent("input", { bubbles: true, composed: true, inputType: "insertText" }),
    );
    el.dispatchEvent(new Event("change", { bubbles: true }));
    tint(el);
    return true;
  }

  /** Colours a filled field until it is typed in. Leaves its styles alone. */
  function tint(el) {
    const look = { backgroundColor: "#e3f7fd", color: "#17211b", webkitTextFillColor: "#17211b" };
    const shade = el.animate([look, look], { duration: 1, fill: "forwards" });
    const typed = (e) => {
      if (!e.isTrusted) return;
      shade.cancel();
      el.removeEventListener("input", typed);
    };
    el.addEventListener("input", typed);
  }

  /** Password fields that ask for the password someone already has. */
  function secretsIn(shown) {
    const all = shown.filter((el) => el.type === "password" && !isCode(el));
    // Two in one form, neither marked as the current one: a sign-up form.
    const twins = (el) => all.some((o) => o !== el && o.form === el.form);
    return all.filter((el) => !isNew(el) && (hint(el).includes("current-password") || !twins(el)));
  }

  /** Fields worth offering a login on. Stricter than filling, which is asked for. */
  function loginFields() {
    const shown = inputs().filter(usable);
    const secrets = secretsIn(shown);
    if (secrets.length) {
      return [...new Set(secrets.flatMap((el) => [nameFor(shown, el), el]))].filter(Boolean);
    }
    const name = nameAlone(shown);
    if (!name) return [];
    const { id, className, action } = name.form ?? {};
    // Not every email box is a login: newsletters have them too.
    const about = [location.pathname, location.host, id, className, action].map(String).join(" ");
    const isLogin = /log.?[io]n|sign.?in|auth|sso|session/i.test(about);
    return hint(name).includes("username") || isLogin ? [name] : [];
  }

  /** Never submits. False if there was nothing to fill. */
  function fill(username, password) {
    const shown = inputs().filter(usable);
    if (chosen?.isConnected) {
      const field = chosen;
      chosen = null;
      if (field.type === "password") {
        const named = put(nameFor(shown, field), username);
        return put(field, password) || named;
      }
      const secret = secretsIn(shown).find((el) => nameFor(shown, el) === field);
      const named = put(field, username);
      return put(secret, password) || named;
    }
    const secrets = shown.filter((el) => el.type === "password" && !isNew(el) && !isCode(el));
    // Prefer the form the person is in.
    const active = document.activeElement;
    const secret =
      secrets.find((el) => el === active || (el.form && el.form === active?.form)) ?? secrets[0];
    const named = put(secret ? nameFor(shown, secret) : nameAlone(shown), username);
    return put(secret, password) || named;
  }

  /** What has been typed. Empty strings where there is nothing. */
  function read() {
    const all = inputs();
    const shown = all.filter(usable);
    const typed = shown.filter((el) => el.type === "password" && !isCode(el) && el.value);
    if (!typed.length) return { username: nameAlone(shown)?.value ?? "", password: "" };
    // On sign-up and change-password forms the new one is marked, or typed twice.
    const twice = typed.find((el, i) => typed.some((o, j) => j > i && o.value === el.value));
    const others = typed.filter((el) => !hint(el).includes("current-password"));
    const secret = typed.find(isNew) ?? twice ?? others.at(-1) ?? typed[0];
    // Change-password forms carry the username in a hidden field, by convention.
    const kept = all.find((el) => hint(el).includes("username") && el.value);
    return { username: nameFor(shown, typed[0])?.value || kept?.value || "", password: secret.value };
  }

  /** Password fields that ask for a new password: sign-up and change-password forms. */
  function newSecrets(shown = inputs().filter(usable)) {
    const all = shown.filter((el) => el.type === "password" && !isCode(el));
    const marked = all.filter(isNew);
    if (marked.length) return marked;
    const found = [];
    for (const form of new Set(all.map((el) => el.form))) {
      let group = all.filter((el) => el.form === form);
      if (group.length < 2) continue;
      group = group.filter((el) => !hint(el).includes("current-password"));
      // Current, new, and new again: the first is the one the person has.
      if (group.length === 3 && !group.some((el) => hint(el))) group = group.slice(1);
      if (group.length >= 2) found.push(...group);
    }
    return found;
  }

  /** Boxes for a 2FA code. Several one-character boxes count as one code. */
  function codeFields(shown = inputs().filter(usable)) {
    const about = (el) => `${el.name} ${el.id} ${el.getAttribute("aria-label") ?? ""} ${el.placeholder}`;
    return shown.filter(
      (el) =>
        ["text", "tel", "number"].includes(el.type) &&
        (isCode(el) || /otp|totp|2fa|mfa|one.?time|security.?code|verification|auth.?code/i.test(about(el))) &&
        !/search|captcha|coupon|promo|zip|postal/i.test(about(el)),
    );
  }

  /** Fills every new-password box in the form of the chosen field. Returns the username there. */
  function fillNew(password) {
    const shown = inputs().filter(usable);
    const all = newSecrets(shown);
    const field = chosen?.isConnected && all.includes(chosen) ? chosen : all[0];
    chosen = null;
    if (!field) return null;
    const boxes = all.filter((el) => el.form === field.form);
    boxes.forEach((el) => put(el, password));
    const name = nameFor(shown, boxes[0]) ?? nameAlone(shown);
    const kept = inputs().find((el) => hint(el).includes("username") && el.value);
    return { username: name?.value || kept?.value || "" };
  }

  /** Puts a 2FA code in, spread over one-character boxes if the site uses those. */
  function fillCode(code) {
    const all = codeFields();
    const field = chosen?.isConnected && all.includes(chosen) ? chosen : all[0];
    chosen = null;
    if (!field || !code) return false;
    if (field.maxLength !== 1) return put(field, code);
    const boxes = all.filter((el) => el.maxLength === 1 && el.form === field.form);
    [...code].forEach((digit, i) => put(boxes[i], digit));
    return boxes.length >= code.length;
  }

  const asksForPassword = () => inputs().some((el) => el.type === "password" && usable(el));

  const choose = (el) => {
    chosen = el;
  };

  return { fill, fillNew, fillCode, read, asksForPassword, loginFields, newSecrets, codeFields, choose };
})();
