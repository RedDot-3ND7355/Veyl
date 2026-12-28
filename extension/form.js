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
    return true;
  }

  /** Never submits. False if there was nothing to fill. */
  function fill(username, password) {
    const shown = inputs().filter(usable);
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

  const asksForPassword = () => inputs().some((el) => el.type === "password" && usable(el));

  return { fill, read, asksForPassword };
})();
