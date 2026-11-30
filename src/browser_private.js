// cozzle's own page script for the top-level document: shortcut keys, focus, the login form key
// button, the favicon and the user script request. On macOS it runs in a separate script world, so
// page scripts can neither see nor fake what it sends. `__COZZLE_POST__` is the sender the app puts in.
(() => {
  if (window.top !== window || window.__cozzlePrivate) return;
  window.__cozzlePrivate = true;
  const post = __COZZLE_POST__;

  const visible = (el) => {
    if (!el.isConnected) return false;
    const rect = el.getBoundingClientRect();
    if (rect.width === 0 && rect.height === 0) return false;
    const style = getComputedStyle(el);
    return style.visibility !== "hidden" && style.display !== "none" && style.opacity !== "0";
  };

  // Tell the app when a login form shows, for the key button in the address bar. Only on change.
  let loginShown = false;
  const reportLoginForm = () => {
    const now = [...document.querySelectorAll("input")].some(
      (i) => i.type === "password" && !/new-password/.test(i.autocomplete) && !i.disabled && !i.readOnly && visible(i)
    );
    if (now !== loginShown) {
      loginShown = now;
      post({ kind: "loginform", present: now });
    }
  };
  const watchLoginForm = () => {
    if (!document.documentElement) return;
    let timer = 0;
    reportLoginForm();
    new MutationObserver(() => {
      clearTimeout(timer);
      timer = setTimeout(reportLoginForm, 400);
    }).observe(document.documentElement, { childList: true, subtree: true, attributes: true, attributeFilter: ["type", "style", "class", "hidden"] });
  };

  // The favicon for the tab icon. gpui cannot draw ICO, so convert it to a 32×32 PNG here.
  const sendFavicon = async () => {
    if (!/^https?:$/.test(location.protocol)) return;
    const links = [...document.querySelectorAll("link[rel~='icon' i]")].map((l) => l.href);
    for (const href of [...links, location.origin + "/favicon.ico"]) {
      try {
        const response = await fetch(href, { credentials: "omit" });
        if (!response.ok) continue;
        const blobUrl = URL.createObjectURL(await response.blob());
        try {
          const image = new Image();
          image.src = blobUrl;
          await image.decode();
          const canvas = document.createElement("canvas");
          canvas.width = canvas.height = 32;
          canvas.getContext("2d").drawImage(image, 0, 0, 32, 32);
          const png = canvas.toDataURL("image/png").split(",")[1];
          if (png) return post({ kind: "favicon", png });
        } finally {
          URL.revokeObjectURL(blobUrl);
        }
      } catch (_) {}
    }
  };

  // Ask for the installed user scripts whose @match fits.
  if (document.readyState === "loading")
    document.addEventListener("DOMContentLoaded", () => post({ kind: "userscripts" }), { once: true });
  else post({ kind: "userscripts" });
  if (document.readyState === "complete") sendFavicon();
  else window.addEventListener("load", sendFavicon, { once: true });
  if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", watchLoginForm, { once: true });
  else watchLoginForm();

  // A real click in the page moves the app focus to this tab.
  document.addEventListener("mousedown", (e) => { if (e.isTrusted) post({ kind: "focus" }); }, true);

  // Pass cozzle shortcuts and ⌘ presses to the app even while the page holds the keyboard.
  // Editing keys (⌘C, ⌘V, ⌘X, ⌘A, ⌘Z) stay with the page.
  const EDITING = new Set(["c", "v", "x", "a", "z"]);
  const keyName = (e) => {
    const code = e.code || "";
    if (code.startsWith("Digit")) return code.slice(5);
    if (code.startsWith("Key")) return code.slice(3).toLowerCase();
    // During Korean input e.key turns into symbols such as ₩, so read symbol keys by position (code).
    const named = { BracketLeft: "[", BracketRight: "]", Backslash: "\\", Comma: ",", Period: ".", Slash: "/", Semicolon: ";", Quote: "'", Backquote: "`", ArrowLeft: "left", ArrowRight: "right", ArrowUp: "up", ArrowDown: "down", Minus: "-", Equal: "=", Enter: "enter", Tab: "tab", Escape: "escape", F2: "f2" };
    return named[code] || (e.key || "").toLowerCase();
  };
  const mods = (e) => ({ cmd: e.metaKey, shift: e.shiftKey, alt: e.altKey, ctrl: e.ctrlKey });
  for (const type of ["keydown", "keyup"]) {
    window.addEventListener(
      type,
      (e) => {
        // Synthetic key events from page scripts must not run app shortcuts (commit, push and so on).
        if (!e.isTrusted) return;
        if (["Meta", "Alt", "Shift", "Control"].includes(e.key)) {
          post({ kind: "mods", ...mods(e) });
          return;
        }
        if (type !== "keydown") return;
        const key = keyName(e);
        const chord = e.metaKey || (e.altKey && /^[0-9]$/.test(key)) || key === "f2" || (e.ctrlKey && key === "tab");
        if (!chord || (e.metaKey && !e.shiftKey && !e.altKey && EDITING.has(key))) return;
        post({ kind: "key", key, ...mods(e) });
        e.preventDefault();
        e.stopPropagation();
      },
      true
    );
  }
})();
