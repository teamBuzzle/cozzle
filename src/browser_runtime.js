// Cozzle 브라우저 탭마다 페이지가 시작될 때 심는 스크립트.
// 에이전트가 `cozzle browser ...`로 페이지를 읽고 다루는 데 쓴다.
(() => {
  if (window.__cozzle) return;
  // 앱이 이 탭에만 준 비밀값. 페이지 스크립트보다 먼저 돌므로 원래 함수를 붙잡아 두어
  // 페이지가 postMessage나 JSON.stringify를 바꿔치기해도 비밀값을 빼내지 못한다.
  const SECRET = "__COZZLE_SECRET__";
  const stringify = JSON.stringify;
  const ipcPost = window.ipc.postMessage.bind(window.ipc);
  // 아무 주소도 열지 않은 빈 탭은 흰 화면 대신 Cozzle 배경색을 보인다.
  if (location.href === "about:blank" && document.documentElement) {
    document.documentElement.style.background = "#1A1A1C";
    document.documentElement.style.colorScheme = "dark";
  }
  const MAX_LOGS = 500;
  const MAX_NET = 300;
  const logs = [];
  const net = [];
  let nextRef = 1;

  const short = (value, max = 500) => {
    let text;
    try {
      text = typeof value === "string" ? value : JSON.stringify(value);
    } catch (_) {
      text = String(value);
    }
    if (text === undefined) text = String(value);
    return text.length > max ? text.slice(0, max) + "…" : text;
  };
  const push = (list, max, item) => {
    list.push(item);
    if (list.length > max) list.shift();
  };

  // 콘솔과 오류를 모은다.
  for (const level of ["log", "info", "warn", "error", "debug"]) {
    const original = console[level].bind(console);
    console[level] = (...args) => {
      push(logs, MAX_LOGS, { level, text: args.map((a) => short(a)).join(" "), at: Date.now() });
      original(...args);
    };
  }
  window.addEventListener("error", (e) =>
    push(logs, MAX_LOGS, { level: "error", text: short(e.message + " @ " + e.filename + ":" + e.lineno), at: Date.now() })
  );
  window.addEventListener("unhandledrejection", (e) =>
    push(logs, MAX_LOGS, { level: "error", text: "unhandled rejection: " + short(e.reason), at: Date.now() })
  );

  // fetch·XHR 요청을 모은다.
  const originalFetch = window.fetch && window.fetch.bind(window);
  if (originalFetch) {
    window.fetch = async (input, init) => {
      const started = performance.now();
      const method = (init && init.method) || (input && input.method) || "GET";
      const url = typeof input === "string" ? input : (input && input.url) || String(input);
      try {
        const response = await originalFetch(input, init);
        push(net, MAX_NET, { type: "fetch", method, url, status: response.status, ms: Math.round(performance.now() - started) });
        return response;
      } catch (error) {
        push(net, MAX_NET, { type: "fetch", method, url, status: 0, ms: Math.round(performance.now() - started), error: short(error, 200) });
        throw error;
      }
    };
  }
  const open = XMLHttpRequest.prototype.open;
  const send = XMLHttpRequest.prototype.send;
  XMLHttpRequest.prototype.open = function (method, url, ...rest) {
    this.__cozzle = { method, url: String(url) };
    return open.call(this, method, url, ...rest);
  };
  XMLHttpRequest.prototype.send = function (...args) {
    const info = this.__cozzle || {};
    const started = performance.now();
    this.addEventListener("loadend", () =>
      push(net, MAX_NET, { type: "xhr", method: info.method, url: info.url, status: this.status, ms: Math.round(performance.now() - started) })
    );
    return send.apply(this, args);
  };

  const INTERACTIVE =
    "a[href],button,input,select,textarea,summary,[role=button],[role=link],[role=checkbox],[role=radio],[role=tab],[role=menuitem],[role=option],[role=switch],[role=combobox],[role=textbox],[contenteditable=''],[contenteditable=true],[onclick],[tabindex]:not([tabindex='-1'])";

  const visible = (el) => {
    const rect = el.getBoundingClientRect();
    if (rect.width === 0 && rect.height === 0) return false;
    const style = getComputedStyle(el);
    return style.visibility !== "hidden" && style.display !== "none" && style.opacity !== "0";
  };
  const nameOf = (el) => {
    const label =
      el.getAttribute("aria-label") ||
      (el.labels && el.labels[0] && el.labels[0].innerText) ||
      el.getAttribute("placeholder") ||
      el.getAttribute("title") ||
      el.getAttribute("alt") ||
      el.innerText ||
      el.value ||
      "";
    return label.replace(/\s+/g, " ").trim().slice(0, 80);
  };
  const roleOf = (el) => {
    const role = el.getAttribute("role");
    if (role) return role;
    const tag = el.tagName.toLowerCase();
    if (tag === "a") return "link";
    if (tag === "input") return "input:" + (el.type || "text");
    return tag;
  };
  const refOf = (el) => {
    if (!el.dataset.cozzleRef) el.dataset.cozzleRef = "e" + nextRef++;
    return el.dataset.cozzleRef;
  };
  const find = (target) => {
    const byRef = document.querySelector(`[data-cozzle-ref="${target}"]`);
    if (byRef) return byRef;
    try {
      return document.querySelector(target);
    } catch (_) {
      return null;
    }
  };
  const fail = (message) => ({ ok: false, error: message });

  // 페이지가 키보드를 쥐고 있어도 Cozzle 단축키와 ⌘ 누름이 앱에 닿게 넘긴다.
  // 편집 키(⌘C·⌘V·⌘X·⌘A·⌘Z)는 페이지가 그대로 쓴다.
  const EDITING = new Set(["c", "v", "x", "a", "z"]);
  const keyName = (e) => {
    const code = e.code || "";
    if (code.startsWith("Digit")) return code.slice(5);
    if (code.startsWith("Key")) return code.slice(3).toLowerCase();
    // 한글 입력 중에는 e.key가 ₩처럼 바뀌므로 기호 키도 자판 위치(code)로 읽는다.
    const named = { BracketLeft: "[", BracketRight: "]", Backslash: "\\", Comma: ",", Period: ".", Slash: "/", Semicolon: ";", Quote: "'", Backquote: "`", ArrowLeft: "left", ArrowRight: "right", ArrowUp: "up", ArrowDown: "down", Minus: "-", Equal: "=", Enter: "enter", Tab: "tab", Escape: "escape", F2: "f2" };
    return named[code] || (e.key || "").toLowerCase();
  };
  const post = (message) => {
    try {
      // 비밀값은 JSON.stringify에 넘기지 않는다. 페이지가 Object.prototype.toJSON 등을 심어
      // 직렬화하는 객체를 엿볼 수 있어서, 비밀값은 + 연산으로만 붙인다.
      ipcPost('{"secret":"' + SECRET + '","m":' + stringify(message) + "}");
    } catch (_) {}
  };
  // 탭 아이콘으로 쓸 파비콘. gpui는 ICO를 못 그려서 여기서 32×32 PNG로 바꿔 넘긴다.
  const sendFavicon = async () => {
    if (window.top !== window || !/^https?:$/.test(location.protocol)) return;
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
          if (png) return post({ kind: "favicon", origin: location.origin, png });
        } finally {
          URL.revokeObjectURL(blobUrl);
        }
      } catch (_) {}
    }
  };
  // 설치한 사용자 스크립트(@match가 맞는 것)를 넣어 달라고 한다.
  if (window.top === window) {
    if (document.readyState === "loading")
      document.addEventListener("DOMContentLoaded", () => post({ kind: "userscripts" }), { once: true });
    else post({ kind: "userscripts" });
  }
  if (document.readyState === "complete") sendFavicon();
  else window.addEventListener("load", sendFavicon, { once: true });
  const mods = (e) => ({ cmd: e.metaKey, shift: e.shiftKey, alt: e.altKey, ctrl: e.ctrlKey });
  for (const type of ["keydown", "keyup"]) {
    window.addEventListener(
      type,
      (e) => {
        // 페이지 스크립트가 만든 가짜 키 이벤트로 앱 단축키(커밋·올리기 등)를 일으키지 못하게 한다.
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

  window.__cozzle = {
    logs: (clear) => {
      const out = logs.slice();
      if (clear) logs.length = 0;
      return out;
    },
    net: (clear) => {
      const out = net.slice();
      if (clear) net.length = 0;
      return out;
    },
    // 에이전트가 고를 수 있는 요소 목록. 각 요소에 ref(e1, e2…)를 붙인다.
    snapshot: (limit = 300) => {
      const elements = [];
      for (const el of document.querySelectorAll(INTERACTIVE)) {
        if (elements.length >= limit) break;
        if (!visible(el)) continue;
        const item = { ref: refOf(el), role: roleOf(el), name: nameOf(el) };
        if (el.tagName === "A") item.href = el.getAttribute("href").slice(0, 120);
        if ("value" in el && el.tagName !== "BUTTON" && el.value) item.value = String(el.value).slice(0, 80);
        if (el.checked) item.checked = true;
        if (el.disabled) item.disabled = true;
        elements.push(item);
      }
      const headings = [...document.querySelectorAll("h1,h2,h3")]
        .filter(visible)
        .slice(0, 30)
        .map((h) => h.tagName.toLowerCase() + " " + h.innerText.replace(/\s+/g, " ").trim().slice(0, 80));
      return { url: location.href, title: document.title, headings, elements };
    },
    text: (max = 8000) => {
      const text = (document.body ? document.body.innerText : "").replace(/\n{3,}/g, "\n\n").trim();
      return text.length > max ? text.slice(0, max) + "\n…(" + (text.length - max) + "자 더 있음)" : text;
    },
    html: (selector, max = 20000) => {
      const el = selector ? find(selector) : document.documentElement;
      if (!el) return fail("요소를 찾지 못했습니다: " + selector);
      const html = el.outerHTML;
      return html.length > max ? html.slice(0, max) + "…" : html;
    },
    click: (target) => {
      const el = find(target);
      if (!el) return fail("요소를 찾지 못했습니다: " + target);
      el.scrollIntoView({ block: "center" });
      el.focus && el.focus();
      el.click();
      return { ok: true, clicked: refOf(el), name: nameOf(el) };
    },
    fill: (target, value) => {
      const el = find(target);
      if (!el) return fail("요소를 찾지 못했습니다: " + target);
      el.scrollIntoView({ block: "center" });
      el.focus && el.focus();
      if (el.isContentEditable) {
        el.textContent = value;
      } else {
        // React 같은 프레임워크가 바뀐 값을 알아채도록 원래 setter를 부른다.
        const proto = el.tagName === "TEXTAREA" ? HTMLTextAreaElement.prototype : el.tagName === "SELECT" ? HTMLSelectElement.prototype : HTMLInputElement.prototype;
        const setter = Object.getOwnPropertyDescriptor(proto, "value").set;
        setter.call(el, value);
      }
      el.dispatchEvent(new Event("input", { bubbles: true }));
      el.dispatchEvent(new Event("change", { bubbles: true }));
      return { ok: true, filled: refOf(el) };
    },
    press: (key) => {
      const el = document.activeElement || document.body;
      for (const type of ["keydown", "keypress", "keyup"]) {
        el.dispatchEvent(new KeyboardEvent(type, { key, bubbles: true, cancelable: true }));
      }
      if (key === "Enter" && el.form) el.form.requestSubmit ? el.form.requestSubmit() : el.form.submit();
      return { ok: true, key, target: el.tagName.toLowerCase() };
    },
    scroll: (where) => {
      if (where === "top") window.scrollTo(0, 0);
      else if (where === "bottom") window.scrollTo(0, document.documentElement.scrollHeight);
      else if (where === "up") window.scrollBy(0, -window.innerHeight * 0.8);
      else if (where === "down") window.scrollBy(0, window.innerHeight * 0.8);
      else {
        const el = find(where);
        if (!el) return fail("요소를 찾지 못했습니다: " + where);
        el.scrollIntoView({ block: "center" });
      }
      return { ok: true, y: Math.round(window.scrollY), height: document.documentElement.scrollHeight };
    },
    // 선택자에 맞는 요소나 글이 보이면 true.
    exists: (target) => {
      if (target.startsWith("text:")) return (document.body ? document.body.innerText : "").includes(target.slice(5));
      const el = find(target);
      return !!el && visible(el);
    },
    storage: () => {
      const dump = (store) => {
        const out = {};
        for (let i = 0; i < store.length; i++) {
          const key = store.key(i);
          out[key] = short(store.getItem(key), 300);
        }
        return out;
      };
      return { local: dump(localStorage), session: dump(sessionStorage) };
    },
    // 페이지 위에 도형·글자를 그린다. 좌표는 문서 기준 CSS 픽셀이라 스크롤해도 따라간다.
    // 그림 층은 클릭을 막지 않는다.
    draw: (spec) => {
      const NS = "http://www.w3.org/2000/svg";
      // 그림 층을 문서 안에 두어 페이지와 함께 스크롤되게 한다(스크롤 이벤트로 따라가면 한 박자 늦다).
      // 페이지 CSS가 html 위치를 옮겨도 어긋나지 않게, 그릴 때마다 실제 원점을 재서 보정한다.
      let svg = document.getElementById("__cozzle_draw");
      if (!svg) {
        svg = document.createElementNS(NS, "svg");
        svg.id = "__cozzle_draw";
        const layer = document.createElementNS(NS, "g");
        layer.id = "__cozzle_layer";
        svg.appendChild(layer);
        document.documentElement.appendChild(svg);
      }
      const doc = document.documentElement;
      svg.setAttribute(
        "style",
        `all:initial;position:absolute;left:0;top:0;width:${Math.max(doc.scrollWidth, innerWidth)}px;height:${Math.max(doc.scrollHeight, innerHeight)}px;pointer-events:none;z-index:2147483647;overflow:visible;opacity:1;filter:none;mix-blend-mode:normal;transform:none`
      );
      const origin = svg.getBoundingClientRect();
      const dx = origin.left + scrollX;
      const dy = origin.top + scrollY;
      if (dx || dy) svg.style.transform = `translate(${-dx}px, ${-dy}px)`;
      const layer = document.getElementById("__cozzle_layer");
      if (spec.shape === "clear") {
        layer.replaceChildren();
        return { ok: true, cleared: true };
      }
      const color = spec.color || "#FF2D55";
      const width = spec.width || 4;
      const make = (tag, attrs, parent = layer) => {
        const el = document.createElementNS(NS, tag);
        for (const [k, v] of Object.entries(attrs)) el.setAttribute(k, v);
        parent.appendChild(el);
        return el;
      };
      // 단색 선에 부드러운 그림자만 둔다. 밝은 배경·어두운 배경 모두에서 떠 보인다.
      const SHADOW = "filter: drop-shadow(0 2px 5px rgba(0,0,0,.35))";
      const stroke = (tag, attrs) => {
        const group = make("g", { style: SHADOW });
        make(tag, { ...attrs, fill: "none", stroke: color, "stroke-width": width, "stroke-linecap": "round", "stroke-linejoin": "round" }, group);
        return group;
      };
      const label = (x, y, text) => {
        if (!text) return;
        const group = make("g", { style: SHADOW });
        const size = spec.size || 15;
        const t = make("text", { x, y, fill: "#fff", "font-size": size, "font-family": "-apple-system, 'Apple SD Gothic Neo', sans-serif", "font-weight": 700 }, group);
        t.textContent = text;
        const b = t.getBBox();
        const bg = make("rect", { x: b.x - 8, y: b.y - 4, width: b.width + 16, height: b.height + 8, rx: 6, fill: color }, group);
        group.insertBefore(bg, t);
      };
      let box = null;
      if (spec.target) {
        const el = find(spec.target);
        if (!el) return fail("요소를 찾지 못했습니다: " + spec.target);
        const r = el.getBoundingClientRect();
        const pad = spec.shape === "highlight" ? 2 : 6;
        box = { x: r.left + scrollX - pad, y: r.top + scrollY - pad, w: r.width + pad * 2, h: r.height + pad * 2 };
      } else if (spec.w !== undefined) {
        box = { x: spec.x, y: spec.y, w: spec.w, h: spec.h };
      }
      // 이름표는 도형 위에 두되, 화면 맨 위에 붙으면 아래로 내린다.
      const above = (y) => (y - 12 < scrollY + 20 ? y + (box ? box.h : 0) + 26 : y - 12);
      switch (spec.shape) {
        case "rect":
        case "box":
          stroke("rect", { x: box.x, y: box.y, width: box.w, height: box.h, rx: 8 });
          label(box.x, above(box.y), spec.label);
          break;
        case "highlight":
          make("rect", { x: box.x, y: box.y, width: box.w, height: box.h, rx: 6, fill: color, "fill-opacity": 0.28 });
          stroke("rect", { x: box.x, y: box.y, width: box.w, height: box.h, rx: 6 });
          label(box.x, above(box.y), spec.label);
          break;
        case "ellipse":
          stroke("ellipse", { cx: box.x + box.w / 2, cy: box.y + box.h / 2, rx: box.w / 2, ry: box.h / 2 });
          label(box.x, above(box.y), spec.label);
          break;
        case "line":
        case "arrow": {
          stroke("line", { x1: spec.x1, y1: spec.y1, x2: spec.x2, y2: spec.y2 });
          if (spec.shape === "arrow") {
            const angle = Math.atan2(spec.y2 - spec.y1, spec.x2 - spec.x1);
            const head = 18;
            const point = (a) => `${spec.x2 - head * Math.cos(angle - a)},${spec.y2 - head * Math.sin(angle - a)}`;
            const tip = make("g", { style: SHADOW });
            make("polygon", { points: `${spec.x2},${spec.y2} ${point(0.5)} ${point(-0.5)}`, fill: color, stroke: color, "stroke-width": 2, "stroke-linejoin": "round" }, tip);
          }
          label(spec.x1, spec.y1 - 12, spec.label);
          break;
        }
        case "text":
          label(spec.x, spec.y, spec.text);
          break;
        default:
          return fail("모르는 도형입니다: " + spec.shape);
      }
      return { ok: true, shape: spec.shape, count: layer.childNodes.length };
    },
    perf: () => {
      const nav = performance.getEntriesByType("navigation")[0];
      const resources = performance.getEntriesByType("resource");
      return {
        url: location.href,
        domContentLoadedMs: nav ? Math.round(nav.domContentLoadedEventEnd) : null,
        loadMs: nav ? Math.round(nav.loadEventEnd) : null,
        resources: resources.length,
        transferKb: Math.round(resources.reduce((sum, r) => sum + (r.transferSize || 0), 0) / 1024),
      };
    },
  };
})();
