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

  // Using a held modifier takes the app's shortcut hints away. An empty key runs no shortcut. Registered
  // before Design Mode, which stops clicks. Scrolls and drags come in floods, so one per 100 ms is enough.
  const mods = (e) => ({ cmd: e.metaKey, shift: e.shiftKey, alt: e.altKey, ctrl: e.ctrlKey });
  const usedModifier = (e) => {
    if (e.isTrusted && (e.metaKey || e.altKey || e.ctrlKey)) post({ kind: "key", key: "", ...mods(e) });
  };
  let usedAt = -Infinity;
  const usedModifierOften = (e) => {
    if (e.timeStamp - usedAt < 100) return;
    usedAt = e.timeStamp;
    usedModifier(e);
  };
  window.addEventListener("pointerdown", usedModifier, true);
  window.addEventListener("pointermove", (e) => { if (e.buttons) usedModifierOften(e); }, true);
  window.addEventListener("wheel", (e) => { if (e.deltaX || e.deltaY) usedModifierOften(e); }, { capture: true, passive: true });
  // The release of a held modifier goes to whatever takes the keyboard next (a frame, the app).
  window.addEventListener("blur", (e) => {
    if (e.isTrusted && e.target === window) post({ kind: "mods", cmd: false, shift: false, alt: false, ctrl: false });
  }, true);

  // Design Mode: hovering outlines an element, a click picks it without reaching the page. Runs here
  // so page scripts cannot fake a pick; the app turns it on with `__cozzleDesign(true)` in this world.
  // The outline sits just outside the element box so the cropped element screenshot leaves it out.
  let design = false;
  let outline = null;
  const SOURCE_ATTR = /^data-(source(-file|-loc|-location|-line)?|sourcefile|loc|file|inspector-.+)$/i;
  const box = (el) => {
    if (!outline) {
      outline = document.createElement("div");
      outline.style.cssText = "all:initial;position:fixed;pointer-events:none;z-index:2147483647;border:2px solid #4c8dff;border-radius:2px";
    }
    if (!outline.isConnected) document.documentElement.appendChild(outline);
    const r = el.getBoundingClientRect();
    Object.assign(outline.style, { left: r.left - 4 + "px", top: r.top - 4 + "px", width: r.width + 4 + "px", height: r.height + 4 + "px" });
  };
  const target = (e) => {
    const el = e.composedPath ? e.composedPath()[0] : e.target;
    return el && el.nodeType === 1 && el !== outline ? el : null;
  };
  const pick = (el) => {
    const path = [];
    for (let n = el; n && n.nodeType === 1 && n.localName !== "html" && path.length < 12; n = n.parentElement) {
      const same = n.parentElement ? [...n.parentElement.children].filter((c) => c.localName === n.localName) : [n];
      const id = n.id || "";
      let unique = false;
      try { unique = !!id && document.querySelectorAll("#" + CSS.escape(id)).length === 1; } catch (_) {}
      path.push({ tag: n.localName, id, unique, nth: same.indexOf(n) + 1, count: same.length });
    }
    let source = "";
    for (let n = el, i = 0; n && n.nodeType === 1 && i < 6 && !source; n = n.parentElement, i++)
      source = [...n.attributes].filter((a) => SOURCE_ATTR.test(a.name)).map((a) => a.name + "=" + a.value).join(" ");
    const s = getComputedStyle(el);
    const r = el.getBoundingClientRect();
    const x = Math.max(r.left, 0), y = Math.max(r.top, 0);
    const w = Math.min(r.right, innerWidth) - x, h = Math.min(r.bottom, innerHeight) - y;
    return {
      url: location.href,
      path,
      classes: [...el.classList].slice(0, 20),
      text: (el.innerText || el.textContent || "").replace(/\s+/g, " ").trim().slice(0, 1000),
      styles: {
        box: `${Math.round(r.width)}x${Math.round(r.height)}`,
        margin: s.margin,
        padding: s.padding,
        font: `${s.fontWeight} ${s.fontSize}/${s.lineHeight} ${s.fontFamily}`,
        color: s.color,
        background: s.backgroundColor,
        display: s.display,
        position: s.position,
      },
      source,
      rect: w > 0 && h > 0 ? [x, y, w, h] : null,
    };
  };
  const stop = (e) => {
    if (!design || !e.isTrusted) return;
    e.preventDefault();
    e.stopImmediatePropagation();
    // The focus report below never sees this press.
    if (e.type === "mousedown") post({ kind: "focus" });
  };
  for (const type of ["pointerdown", "pointerup", "mousedown", "mouseup", "dblclick", "auxclick", "contextmenu", "submit"])
    window.addEventListener(type, stop, true);
  window.addEventListener("mousemove", (e) => {
    const el = design && e.isTrusted && target(e);
    if (el) box(el);
  }, true);
  window.addEventListener("click", (e) => {
    if (!design || !e.isTrusted) return;
    stop(e);
    const el = target(e);
    if (el) post({ kind: "design", pick: pick(el) });
  }, true);
  window.__cozzleDesign = (on) => {
    design = !!on;
    if (!design && outline) outline.remove();
    return "ok";
  };

  // The app redraws over the system web view and sets the mouse cursor each time, so it needs the
  // page's cursor. "auto" is resolved like the web view does: a hand on links, a text cursor on
  // editable fields and over text.
  const editable = (el) =>
    el.isContentEditable ||
    el.tagName === "TEXTAREA" ||
    (el.tagName === "INPUT" && !/^(button|submit|reset|checkbox|radio|range|color|file|image|hidden)$/.test(el.type));
  const overText = (x, y) => {
    const caret = document.caretRangeFromPoint && document.caretRangeFromPoint(x, y);
    const node = caret && caret.startContainer;
    if (!node || node.nodeType !== Node.TEXT_NODE || !node.length) return false;
    const start = Math.min(caret.startOffset, node.length - 1);
    const range = document.createRange();
    range.setStart(node, start);
    range.setEnd(node, start + 1);
    return [...range.getClientRects()].some((b) => b.left - 4 <= x && x <= b.right + 4 && b.top <= y && y <= b.bottom);
  };
  let cursor = "";
  document.addEventListener("mousemove", (e) => {
    const el = e.isTrusted && e.target instanceof Element ? e.target : null;
    if (!el) return;
    // A url() cursor lists a keyword fallback last.
    let now = getComputedStyle(el).cursor.split(",").pop().trim();
    if (now === "auto") {
      if (el.closest("a[href], area[href]")) now = "pointer";
      else now = editable(el) || overText(e.clientX, e.clientY) ? "text" : "default";
    }
    if (now !== cursor) {
      cursor = now;
      post({ kind: "cursor", cursor: now });
    }
  }, true);
  // Leaving the page forgets the cursor, so coming back reports it even when it is the same.
  document.addEventListener("mouseout", (e) => { if (!e.relatedTarget) cursor = ""; }, true);

  // A real click in the page moves the app focus to this tab.
  document.addEventListener("mousedown", (e) => { if (e.isTrusted) post({ kind: "focus" }); }, true);
  // The first real key press: from then on the page is the user's and agents do not reuse the tab.
  const typed = (e) => {
    if (!e.isTrusted) return;
    document.removeEventListener("keydown", typed, true);
    post({ kind: "typed" });
  };
  document.addEventListener("keydown", typed, true);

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
        if (!chord || (e.metaKey && !e.shiftKey && !e.altKey && EDITING.has(key))) return usedModifier(e);
        post({ kind: "key", key, ...mods(e) });
        e.preventDefault();
        e.stopPropagation();
      },
      true
    );
  }
})();
