// Notices a sign-in the user makes by hand, for the save-password bar (macOS). Runs in the same
// separate script world as login_fill.js, top-level document only: page scripts and `browser eval`
// can neither read what it holds nor reach its message handler, so they cannot fake a submit.
// Only a password the user typed counts: each field remembers the value its last trusted input event
// left, so a value set by script (an agent's `type`/`fill`, a saved-login fill) does not match. A
// document an agent acted on (`__cozzleAgent`) or scripted (`__cozzleScripted`) reports no secrets.
(() => {
  if (window.top !== window || window.__cozzleCapture || location.protocol !== "https:") return;
  window.__cozzleCapture = true;
  const handler = window.webkit && window.webkit.messageHandlers && window.webkit.messageHandlers.cozzleLogin;
  if (!handler) return;
  const typed = new WeakMap();
  document.addEventListener(
    "input",
    (e) => {
      const el = e.target;
      if (!(el instanceof HTMLInputElement) || el.type !== "password") return;
      if (e.isTrusted) typed.set(el, el.value);
      else typed.delete(el);
    },
    true
  );
  const name = (el) => [el.name, el.id, el.getAttribute("aria-label"), el.placeholder].join(" ");
  const report = () => {
    // One password field with a value; two or more is a sign-up or change-password form.
    const passwords = [...document.querySelectorAll("input[type=password]")].filter((i) => i.value);
    if (passwords.length !== 1) return;
    const password = passwords[0];
    if (typed.get(password) !== password.value) return;
    if (window.__cozzleAgent || window.__cozzleScripted) return handler.postMessage(JSON.stringify({ kind: "submitted", agent: true }));
    // The username field, as login_fill.js finds it.
    const inputs = [...(password.form || document).querySelectorAll("input")];
    const userish = (i) => /^(text|email|tel)$/.test(i.type) && i.value.trim();
    const before = inputs.filter((i) => i.compareDocumentPosition(password) & Node.DOCUMENT_POSITION_FOLLOWING);
    const user =
      inputs.find((i) => userish(i) && /username|email/.test(i.autocomplete)) ||
      before.filter(userish).filter((i) => /user|login|email|mail|id|account|아이디|이메일/i.test(name(i))).pop() ||
      before.filter(userish).pop();
    if (!user) return;
    handler.postMessage(JSON.stringify({ kind: "submitted", username: user.value.trim(), password: password.value }));
  };
  document.addEventListener("submit", (e) => e.isTrusted && report(), true);
  document.addEventListener("keydown", (e) => e.isTrusted && e.key === "Enter" && e.target instanceof HTMLInputElement && report(), true);
  document.addEventListener(
    "click",
    (e) => e.isTrusted && e.target instanceof Element && e.target.closest("button,input[type=submit],input[type=button],[role=button]") && report(),
    true
  );
})();
