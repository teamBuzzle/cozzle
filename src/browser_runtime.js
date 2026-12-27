// cozzle 브라우저 탭마다 페이지가 시작될 때 심는 스크립트.
// 에이전트가 `cozzle browser ...`로 페이지를 읽고 다루는 데 쓴다.
(() => {
  if (window.__cozzle) return;
  // 아무 주소도 열지 않은 빈 탭은 흰 화면 대신 cozzle 배경색을 보인다.
  if (location.href === "about:blank" && document.documentElement) {
    document.documentElement.style.background = "#1A1A1C";
    document.documentElement.style.colorScheme = "dark";
  }
  const MAX_LOGS = 500;
  const MAX_NET = 300;
  const logs = [];
  const net = [];
  let nextRef = 1;
  let nextCall = 1;
  const toolCalls = new Map();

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

  // 콘솔과 오류를 모은다. 사이트가 패스키 응답을 찍어도 에이전트에게는 넘기지 않는다.
  const PASSKEY_DATA = /clientDataJSON|attestationObject|authenticatorData/;
  for (const level of ["log", "info", "warn", "error", "debug"]) {
    const original = console[level].bind(console);
    console[level] = (...args) => {
      const parts = args.map((a) => short(a, Infinity));
      const text = parts.some((p) => PASSKEY_DATA.test(p))
        ? "(패스키 응답이라 숨김)"
        : parts.map((p) => short(p)).join(" ");
      push(logs, MAX_LOGS, { level, text, at: Date.now() });
      original(...args);
    };
  }
  // Kept before the page can replace the console, for WebMCP schema warnings (toolIssues).
  const logError = console.error;
  const logWarn = console.warn;
  const reportedIssues = new Set();
  window.addEventListener("error", (e) =>
    push(logs, MAX_LOGS, { level: "error", text: short(e.message + " @ " + e.filename + ":" + e.lineno), at: Date.now() })
  );
  window.addEventListener("unhandledrejection", (e) =>
    push(logs, MAX_LOGS, { level: "error", text: "unhandled rejection: " + short(e.reason), at: Date.now() })
  );

  // fetch·XHR 요청을 모은다. 진행 중인 요청 수와 마지막으로 바뀐 때는 `wait --network-idle`이 쓴다.
  let inflight = 0;
  let netChanged = Date.now();
  const netStart = () => {
    inflight++;
    netChanged = Date.now();
  };
  const netEnd = () => {
    inflight = Math.max(0, inflight - 1);
    netChanged = Date.now();
  };
  const originalFetch = window.fetch && window.fetch.bind(window);
  if (originalFetch) {
    window.fetch = async (input, init) => {
      const started = performance.now();
      const method = (init && init.method) || (input && input.method) || "GET";
      const url = typeof input === "string" ? input : (input && input.url) || String(input);
      netStart();
      try {
        const response = await originalFetch(input, init);
        push(net, MAX_NET, { type: "fetch", method, url, status: response.status, ms: Math.round(performance.now() - started) });
        return response;
      } catch (error) {
        push(net, MAX_NET, { type: "fetch", method, url, status: 0, ms: Math.round(performance.now() - started), error: short(error, 200) });
        throw error;
      } finally {
        netEnd();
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
    netStart();
    this.addEventListener("loadend", () => {
      netEnd();
      push(net, MAX_NET, { type: "xhr", method: info.method, url: info.url, status: this.status, ms: Math.round(performance.now() - started) });
    });
    return send.apply(this, args);
  };

  const INTERACTIVE =
    "a[href],button,input,select,textarea,summary,[role=button],[role=link],[role=checkbox],[role=radio],[role=tab],[role=menuitem],[role=option],[role=switch],[role=combobox],[role=textbox],[role=slider],[contenteditable=''],[contenteditable=true],[onclick],[draggable=true],[tabindex]:not([tabindex='-1'])";

  // 이 문서와, 스크립트로 들여다볼 수 있는 같은 origin iframe 문서들. 다른 origin iframe은 따로 모은다.
  const frames = () => {
    const docs = [document];
    const blocked = [];
    for (let i = 0; i < docs.length && docs.length < 30; i++) {
      for (const frame of docs[i].querySelectorAll("iframe,frame")) {
        let inner = null;
        try {
          inner = frame.contentDocument;
        } catch (_) {}
        if (inner && inner.documentElement) docs.push(inner);
        else blocked.push((frame.getAttribute("src") || "").slice(0, 160));
      }
    }
    return { docs, blocked };
  };
  const viewOf = (el) => el.ownerDocument.defaultView || window;
  const visible = (el) => {
    if (!el.isConnected) return false;
    const rect = el.getBoundingClientRect();
    if (rect.width === 0 && rect.height === 0) return false;
    const style = viewOf(el).getComputedStyle(el);
    return style.visibility !== "hidden" && style.display !== "none" && style.opacity !== "0";
  };
  // 요소가 들어 있는 창(iframe이면 그 iframe) 화면 안에 보이는지.
  const onScreen = (el) => {
    const r = el.getBoundingClientRect();
    const view = viewOf(el);
    return r.bottom > 0 && r.right > 0 && r.top < view.innerHeight && r.left < view.innerWidth;
  };
  const clean = (text) => (text || "").replace(/\s+/g, " ").trim();
  const nameOf = (el) => {
    const labelled = el.getAttribute("aria-labelledby");
    const byId =
      labelled &&
      labelled
        .split(/\s+/)
        .map((id) => el.ownerDocument.getElementById(id))
        .filter(Boolean)
        .map((n) => n.innerText)
        .join(" ");
    const label =
      el.getAttribute("aria-label") ||
      byId ||
      (el.labels && el.labels[0] && el.labels[0].innerText) ||
      el.getAttribute("placeholder") ||
      el.getAttribute("title") ||
      el.getAttribute("alt") ||
      (el.tagName !== "SELECT" && el.tagName !== "INPUT" && el.tagName !== "TEXTAREA" && el.innerText) ||
      (el.tagName === "INPUT" && /^(submit|button|reset)$/.test(el.type) && el.value) ||
      el.getAttribute("name") ||
      el.id ||
      "";
    return clean(label).slice(0, 80);
  };
  const roleOf = (el) => {
    const role = el.getAttribute("role");
    if (role) return role;
    const tag = el.tagName.toLowerCase();
    if (tag === "a") return "link";
    if (tag === "input") return "input:" + (el.type || "text");
    return tag;
  };
  // ref는 DOM에 표시를 남기지 않고 여기 적어 둔다. 프레임워크가 요소를 새로 그려 원래 요소가 사라지면
  // 같은 역할·이름의 요소가 하나뿐일 때 그 요소로 다시 잇는다(조금 바뀐 페이지에서도 ref가 그대로 쓰이게).
  const refs = new Map();
  const refByEl = new WeakMap();
  const signature = (el) => roleOf(el) + "|" + nameOf(el);
  const refOf = (el) => {
    let ref = refByEl.get(el);
    if (!ref) {
      ref = "e" + nextRef++;
      refByEl.set(el, ref);
    }
    refs.set(ref, { el: new WeakRef(el), sig: signature(el), href: location.href });
    return ref;
  };
  const interactive = () => frames().docs.flatMap((doc) => [...doc.querySelectorAll(INTERACTIVE)]);
  const byRef = (ref) => {
    const entry = refs.get(ref);
    if (!entry) return null;
    const el = entry.el.deref();
    if (el && el.isConnected) return el;
    // After the address changed (a list page became another list, an item was deleted) "the one
    // element with the same role and name" may be a different item, so do not guess there.
    if (entry.href !== location.href) return null;
    const again = interactive().filter((c) => visible(c) && !refByEl.get(c) && signature(c) === entry.sig);
    if (again.length !== 1) return null;
    refByEl.set(again[0], ref);
    entry.el = new WeakRef(again[0]);
    return again[0];
  };
  // ref(e3), `text:글자`(그 글자를 이름으로 가진 요소), CSS 선택자 순으로 찾는다. 같은 origin iframe 안도 본다.
  const find = (target) => {
    target = String(target || "");
    if (/^e\d+$/.test(target)) return byRef(target);
    if (target.startsWith("text:")) {
      const want = clean(target.slice(5)).toLowerCase();
      const hits = [];
      for (const el of interactive()) {
        if (!visible(el)) continue;
        const name = nameOf(el).toLowerCase();
        if (name === want) return el;
        if (name.includes(want)) hits.push(el);
      }
      return hits[0] || null;
    }
    for (const doc of frames().docs) {
      try {
        const el = doc.querySelector(target);
        if (el) return el;
      } catch (_) {
        return null;
      }
    }
    return null;
  };
  const fail = (message) => ({ ok: false, error: message });
  const secretField = __SECRET_FIELD__;
  // 찾지 못했을 때 에이전트가 고칠 수 있게 무엇이 틀렸는지와 다음 명령을 알려 준다.
  const missing = (target) => {
    target = String(target || "");
    if (!target) return fail("대상을 주세요: ref(e3), text:글자, CSS 선택자 중 하나");
    if (/^e\d+$/.test(target))
      return fail(`ref ${target}를 찾지 못했습니다. 페이지가 바뀌어 요소가 사라졌습니다 — \`cozzle browser snapshot\`으로 ref를 다시 받으세요`);
    if (target.startsWith("text:"))
      return fail(`이름에 "${target.slice(5)}"가 든 보이는 요소가 없습니다. \`cozzle browser snapshot\`으로 이름을 확인하세요`);
    try {
      document.querySelector(target);
    } catch (_) {
      return fail(`CSS 선택자가 잘못되었습니다: ${target}. ref(e3)나 text:글자도 쓸 수 있습니다`);
    }
    const blocked = frames().blocked;
    const hint = blocked.length ? ` 다른 origin iframe(${blocked.slice(0, 3).join(", ")}) 안은 볼 수 없습니다 — 그 주소를 \`browser open\`으로 따로 여세요.` : "";
    return fail(`선택자에 맞는 요소가 없습니다: ${target}.${hint} \`cozzle browser snapshot\`으로 ref를 받으세요`);
  };
  const describe = (el) => `${roleOf(el)} "${nameOf(el)}"`;
  const hidden = (el, target) =>
    fail(`${target}(${describe(el)})는 화면에 보이지 않습니다(숨김·크기 0). 메뉴를 먼저 열거나 \`cozzle browser scroll ${target}\` 뒤 다시 하세요`);
  // 보이는 요소를 찾아 화면 가운데로 옮긴다. 못 찾으면 `{error}`.
  const reach = (target) => {
    const el = find(target);
    if (!el) return { error: missing(target) };
    if (!visible(el)) return { error: hidden(el, target) };
    el.scrollIntoView({ block: "center", inline: "center" });
    return { el };
  };
  const center = (el) => {
    const r = el.getBoundingClientRect();
    return { clientX: r.left + r.width / 2, clientY: r.top + r.height / 2 };
  };
  // 요소 영역을 맨 위 창 화면 기준 CSS 픽셀로 잰다. 같은 origin iframe 안이면 그 iframe의 내용 자리
  // (테두리·안쪽 여백 안쪽)만큼 옮긴다.
  const screenBox = (el) => {
    const r = el.getBoundingClientRect();
    let x = r.left;
    let y = r.top;
    for (let view = viewOf(el); view !== window && view.frameElement; view = view.parent) {
      const frame = view.frameElement;
      const f = frame.getBoundingClientRect();
      const style = view.parent.getComputedStyle(frame);
      x += f.left + frame.clientLeft + parseFloat(style.paddingLeft);
      y += f.top + frame.clientTop + parseFloat(style.paddingTop);
    }
    return { x, y, w: r.width, h: r.height };
  };

  // 그림(draw). 그린 것을 적어 두고 매 프레임 화면 좌표로 다시 재서, 바뀌었을 때만 그림 층을 새로 그린다.
  // 요소에 붙인 상자는 안쪽 스크롤 상자·iframe·고정 요소·움직이는 요소를 따라가고, 좌표 그림은 문서 기준
  // CSS 픽셀에 남는다. 그림 층은 문서 안에 두어 문서 스크롤은 브라우저가 바로 따라가게 한다.
  // ponytail: 그림이 있는 동안 매 프레임 요소 영역을 잰다. 그림이 수십 개라 느려지면 움직인 요소만 다시 재게 바꾼다.
  const NS = "http://www.w3.org/2000/svg";
  const SHAPES = ["rect", "box", "highlight", "ellipse", "line", "arrow", "text"];
  // 페이지 CSS가 그림 층을 건드리지 못하게 모두 되돌린다. 100px 상자는 원점과 배율(html 변형)을 재는 데 쓴다.
  const LAYER_STYLE = "all:initial;position:absolute;left:0;top:0;width:100px;height:100px;overflow:visible;pointer-events:none;z-index:2147483647";
  // 단색 선에 부드러운 그림자만 둔다. 밝은 배경·어두운 배경 모두에서 떠 보인다.
  const SHADOW = "filter: drop-shadow(0 2px 5px rgba(0,0,0,.35))";
  // Labels wrap instead of running past the box or the window edge (a long Korean label used to be cut off).
  const LABEL_FONT = "-apple-system, 'Apple SD Gothic Neo', 'Malgun Gothic', 'Noto Sans CJK KR', sans-serif";
  const LABEL_MAX_WIDTH = 280;
  const LABEL_LINE_HEIGHT = 1.3;
  const LABEL_PAD_X = 8;
  const LABEL_PAD_Y = 4;
  const LABEL_MARGIN = 4;
  const LABEL_GAP = 6;
  const LABEL_STACK_OFFSET = 10;
  let labelMeasure = null;
  // Breaks text into lines no wider than `max`: at a space when the line has one, otherwise between any
  // two characters, since CJK text often has no spaces. `\n` starts a new line.
  const wrapLabel = (text, max, measure) => {
    const lines = [];
    for (const part of String(text).split("\n")) {
      let line = "";
      for (const ch of part) {
        if (!line || measure(line + ch) <= max) {
          line += ch;
          continue;
        }
        const cut = line.lastIndexOf(" ");
        if (ch !== " " && cut > 0) {
          lines.push(line.slice(0, cut));
          line = line.slice(cut + 1) + ch;
        } else {
          lines.push(line);
          line = ch === " " ? "" : ch;
        }
      }
      lines.push(line);
    }
    return lines;
  };
  const overlaps = (a, b) => a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h;
  // Rect {x, y, w, h} for a w x h label inside `view`, clear of `taken` (other boxes and labels already
  // placed), so labels neither run off screen nor cover each other. Tried in order next to its box (`at`
  // with w and h) or point: above, below, inside the top-left corner, right, left. When none is free it
  // takes the nearest free row above or below, else stacks on the first spot with a small offset; both
  // set `leader` so a thin line ties the label back to its box. `exact` keeps the position (draw text).
  const placeLabel = (w, h, at, view, taken = []) => {
    const left = view.x + LABEL_MARGIN;
    const top = view.y + LABEL_MARGIN;
    const right = view.x + view.w - LABEL_MARGIN;
    const bottom = view.y + view.h - LABEL_MARGIN;
    const clamp = (v, lo, hi) => Math.max(lo, Math.min(v, hi));
    const put = (x, y) => ({ x: clamp(x, left, right - w), y: clamp(y, top, bottom - h), w, h });
    if (at.exact) return put(at.x, at.y);
    const own = { x: at.x, y: at.y, w: at.w || 0, h: at.h || 0 };
    const free = (r, coversOwn = false) => !taken.some((t) => overlaps(r, t)) && (coversOwn || !overlaps(r, own));
    const above = put(own.x, own.y - LABEL_GAP - h);
    const below = put(own.x, own.y + own.h + LABEL_GAP);
    const inside = at.h !== undefined ? put(own.x + LABEL_GAP, own.y + LABEL_GAP) : null;
    const toRight = put(own.x + own.w + LABEL_GAP, own.y);
    const toLeft = put(own.x - LABEL_GAP - w, own.y);
    if (free(above)) return above;
    if (free(below)) return below;
    if (inside && free(inside, true)) return inside;
    if (free(toRight)) return toRight;
    if (free(toLeft)) return toLeft;
    const step = h + LABEL_GAP;
    for (let k = 1; k * step < view.h; k++) {
      for (const dy of [k * step, -k * step]) {
        const row = put(above.x, above.y + dy);
        if (free(row)) return { ...row, leader: true };
      }
    }
    const stacked = taken.filter((t) => overlaps(above, t)).length * LABEL_STACK_OFFSET;
    return { ...put(above.x + stacked, above.y + stacked), leader: true };
  };
  const drawings = [];
  const REFIND_MS = 1000;
  const MAX_MISSES = 5;
  let painted = "";
  let ticking = false;
  // Whether the app shows this tab. A hidden tab paints nothing, so its drawings never appear over
  // the tab in view, and keeps them for when it is seen again.
  let tabShown = true;
  const startTicking = () => {
    if (ticking || !tabShown || !drawings.length) return;
    ticking = true;
    requestAnimationFrame(tick);
  };
  const tick = () => {
    if (!drawings.length || !tabShown) {
      ticking = false;
      return;
    }
    paint();
    requestAnimationFrame(tick);
  };
  // 스크롤(안쪽 상자 포함, 캡처로 받는다)·크기 바뀜에도 바로 다시 잰다. 창이 가려져 프레임이 멈춰도
  // 스크롤 이벤트는 오므로 이것만으로 따라간다. 문서마다 한 번만 단다.
  const followed = new WeakSet();
  const follow = (doc) => {
    if (followed.has(doc)) return;
    followed.add(doc);
    const again = () => drawings.length && paint();
    doc.addEventListener("scroll", again, { capture: true, passive: true });
    if (doc.defaultView) doc.defaultView.addEventListener("resize", again, { passive: true });
  };
  // 그림 하나를 화면 좌표의 도형으로 푼다. 대상 요소가 사라졌으면 null.
  const resolve = ({ spec, el }) => {
    const shape = spec.shape;
    let box = null;
    if (el && el.isConnected) {
      const r = screenBox(el);
      const pad = shape === "highlight" ? 2 : 6;
      box = { x: r.x - pad, y: r.y - pad, w: r.w + pad * 2, h: r.h + pad * 2 };
    } else if (spec.target && spec.w === undefined) {
      return null;
    } else if (spec.w !== undefined) {
      box = { x: spec.x - scrollX, y: spec.y - scrollY, w: spec.w, h: spec.h };
    }
    const out = { shape, color: spec.color || "#FF2D55", width: spec.width || 4, size: spec.size || 15, box };
    if (shape === "line" || shape === "arrow") {
      out.line = { x1: spec.x1 - scrollX, y1: spec.y1 - scrollY, x2: spec.x2 - scrollX, y2: spec.y2 - scrollY };
      if (spec.label) out.label = { x: out.line.x1, y: out.line.y1, text: spec.label };
    } else if (shape === "text") {
      out.label = { x: spec.x - scrollX, y: spec.y - scrollY, text: spec.text, at: "baseline" };
    } else if (spec.label) {
      out.label = { x: box.x, y: box.y, w: box.w, h: box.h, text: spec.label };
    }
    return out;
  };
  // The visible rectangle of a drawing; a line has the one of its end, where an arrow points.
  const areaOf = (drawing) => {
    const s = resolve(drawing);
    if (!s) return null;
    if (s.box) return s.box;
    return s.line ? { x: s.line.x2, y: s.line.y2, w: 0, h: 0 } : { x: s.label.x, y: s.label.y, w: 0, h: 0 };
  };
  const paint = () => {
    let svg = document.getElementById("__cozzle_draw");
    if (!drawings.length || !tabShown) {
      if (svg) svg.remove();
      painted = "";
      return;
    }
    if (!svg) {
      svg = document.createElementNS(NS, "svg");
      svg.id = "__cozzle_draw";
      const g = document.createElementNS(NS, "g");
      g.id = "__cozzle_layer";
      svg.appendChild(g);
      painted = "";
    }
    // 바뀐 것이 없으면 DOM을 건드리지 않는다(페이지의 MutationObserver가 매 프레임 깨지 않게).
    if (svg.parentNode !== document.documentElement) document.documentElement.appendChild(svg);
    if (svg.getAttribute("style") !== LAYER_STYLE) svg.setAttribute("style", LAYER_STYLE);
    const now = Date.now();
    for (let i = drawings.length - 1; i >= 0; i--) {
      const d = drawings[i];
      if (!d.spec.target || (d.el && d.el.isConnected) || now - (d.tried || 0) < REFIND_MS) continue;
      d.tried = now;
      d.el = find(d.spec.target);
      if (d.el) d.misses = 0;
      // A drawing restored with a saved rectangle stays there; one without it goes.
      else if ((d.misses = (d.misses || 0) + 1) >= MAX_MISSES) d.spec.w === undefined ? drawings.splice(i, 1) : delete d.spec.target;
    }
    // 화면 좌표를 그림 층 좌표로 바꾼다. 층의 실제 원점·배율을 재므로 html 위치·여백·변형이 있어도 맞는다.
    const o = svg.getBoundingClientRect();
    const sx = o.width / 100 || 1;
    const sy = o.height / 100 || 1;
    const X = (x) => +((x - o.left) / sx).toFixed(2);
    const Y = (y) => +((y - o.top) / sy).toFixed(2);
    const view = { x: X(0), y: Y(0), w: +(Math.min(innerWidth, document.documentElement.clientWidth || innerWidth) / sx).toFixed(2), h: +(innerHeight / sy).toFixed(2) };
    const shapes = drawings.map(resolve).filter(Boolean).map((s) => {
      if (s.box) s.box = { x: X(s.box.x), y: Y(s.box.y), w: +(s.box.w / sx).toFixed(2), h: +(s.box.h / sy).toFixed(2) };
      if (s.line) s.line = { x1: X(s.line.x1), y1: Y(s.line.y1), x2: X(s.line.x2), y2: Y(s.line.y2) };
      if (s.label) {
        s.label = { ...s.label, x: X(s.label.x), y: Y(s.label.y) };
        if (s.label.w !== undefined) Object.assign(s.label, { w: +(s.label.w / sx).toFixed(2), h: +(s.label.h / sy).toFixed(2) });
        // The label is laid out against the visible area, so a resize must repaint it.
        s.label.view = view;
      }
      return s;
    });
    const key = JSON.stringify(shapes);
    if (key === painted) return;
    painted = key;
    const layer = svg.firstChild;
    layer.replaceChildren();
    // Labels are placed one by one around every box and the labels before them.
    const taken = shapes.filter((s) => s.box).map((s) => s.box);
    for (const s of shapes) render(layer, s, taken);
  };
  const startDrawing = () => {
    for (const doc of frames().docs) follow(doc);
    paint();
    startTicking();
  };
  // A CSS path that finds the element again in a new document of the same page.
  const cssPath = (el) => {
    const parts = [];
    for (; el && el.nodeType === 1 && el !== el.ownerDocument.documentElement; el = el.parentElement) {
      if (el.id) {
        parts.unshift("#" + CSS.escape(el.id));
        break;
      }
      let n = 1;
      for (let s = el.previousElementSibling; s; s = s.previousElementSibling) if (s.localName === el.localName) n++;
      parts.unshift(`${el.localName}:nth-of-type(${n})`);
    }
    return parts.join(" > ");
  };
  const render = (layer, { shape, color, width, size, box, line, label }, taken) => {
    const make = (tag, attrs, parent = layer) => {
      const el = document.createElementNS(NS, tag);
      for (const [k, v] of Object.entries(attrs)) el.setAttribute(k, v);
      parent.appendChild(el);
      return el;
    };
    const stroke = (tag, attrs) => {
      const group = make("g", { style: SHADOW });
      make(tag, { ...attrs, fill: "none", stroke: color, "stroke-width": width, "stroke-linecap": "round", "stroke-linejoin": "round" }, group);
    };
    if (shape === "rect" || shape === "box") stroke("rect", { x: box.x, y: box.y, width: box.w, height: box.h, rx: 8 });
    if (shape === "highlight") {
      make("rect", { x: box.x, y: box.y, width: box.w, height: box.h, rx: 6, fill: color, "fill-opacity": 0.28 });
      stroke("rect", { x: box.x, y: box.y, width: box.w, height: box.h, rx: 6 });
    }
    if (shape === "ellipse") stroke("ellipse", { cx: box.x + box.w / 2, cy: box.y + box.h / 2, rx: box.w / 2, ry: box.h / 2 });
    if (line) {
      stroke("line", line);
      if (shape === "arrow") {
        const angle = Math.atan2(line.y2 - line.y1, line.x2 - line.x1);
        const head = 18;
        const point = (a) => `${line.x2 - head * Math.cos(angle - a)},${line.y2 - head * Math.sin(angle - a)}`;
        const tip = make("g", { style: SHADOW });
        make("polygon", { points: `${line.x2},${line.y2} ${point(0.5)} ${point(-0.5)}`, fill: color, stroke: color, "stroke-width": 2, "stroke-linejoin": "round" }, tip);
      }
    }
    if (label && label.text) {
      // Inline style so page CSS (font-size on svg text and the like) cannot change the measured text.
      const font = `700 ${size}px ${LABEL_FONT}`;
      const group = make("g", { style: SHADOW });
      const t = make("text", { x: 0, y: 0, fill: "#fff", style: `font:${font};letter-spacing:normal;word-spacing:normal` }, group);
      const room = label.view.w - 2 * LABEL_MARGIN - 2 * LABEL_PAD_X;
      const max = label.at === "baseline" ? room : Math.min(Math.max(label.w || 0, LABEL_MAX_WIDTH), room);
      labelMeasure = labelMeasure || document.createElement("canvas").getContext("2d");
      labelMeasure.font = font;
      wrapLabel(label.text, max, (s) => labelMeasure.measureText(s).width).forEach((line, i) => {
        make("tspan", { x: 0, dy: i ? size * LABEL_LINE_HEIGHT : 0 }, t).textContent = line;
      });
      const b = t.getBBox();
      const w = b.width + 2 * LABEL_PAD_X;
      const h = b.height + 2 * LABEL_PAD_Y;
      const natural = label.at === "baseline" ? { x: label.x + b.x - LABEL_PAD_X, y: label.y + b.y - LABEL_PAD_Y, exact: true } : label;
      const at = placeLabel(w, h, natural, label.view, taken.filter((r) => r !== box));
      taken.push(at);
      if (at.leader) {
        // From the box edge nearest the label's middle to the label edge nearest that point.
        const tx = Math.max(natural.x, Math.min(at.x + w / 2, natural.x + (natural.w || 0)));
        const ty = Math.max(natural.y, Math.min(at.y + h / 2, natural.y + (natural.h || 0)));
        const lead = make("g", { style: SHADOW });
        make("line", { x1: tx, y1: ty, x2: Math.max(at.x, Math.min(tx, at.x + w)), y2: Math.max(at.y, Math.min(ty, at.y + h)), stroke: color, "stroke-width": 1.5, "stroke-linecap": "round" }, lead);
        layer.insertBefore(lead, group);
      }
      group.insertBefore(make("rect", { x: 0, y: 0, width: w, height: h, rx: 6, fill: color }, group), t);
      t.setAttribute("transform", `translate(${LABEL_PAD_X - b.x} ${LABEL_PAD_Y - b.y})`);
      group.setAttribute("transform", `translate(${at.x} ${at.y})`);
    }
  };
  const mouse = (el, type, at, extra = {}) => {
    const View = viewOf(el);
    const init = { bubbles: true, cancelable: true, composed: true, view: View, ...at, ...extra };
    let Ctor = View.MouseEvent;
    if (type.startsWith("pointer") && View.PointerEvent) {
      Ctor = View.PointerEvent;
      Object.assign(init, { pointerId: 1, pointerType: "mouse", isPrimary: true });
    }
    return el.dispatchEvent(new Ctor(type, init));
  };
  // React 같은 프레임워크가 바뀐 값을 알아채도록 원래 setter를 부른다.
  const setValue = (el, value) => {
    const View = viewOf(el);
    const proto =
      el.tagName === "TEXTAREA" ? View.HTMLTextAreaElement.prototype : el.tagName === "SELECT" ? View.HTMLSelectElement.prototype : View.HTMLInputElement.prototype;
    Object.getOwnPropertyDescriptor(proto, "value").set.call(el, value);
    el.dispatchEvent(new Event("input", { bubbles: true }));
    el.dispatchEvent(new Event("change", { bubbles: true }));
  };
  // 포커스된 요소. 같은 origin iframe 안으로 들어간다.
  const focused = () => {
    let el = document.activeElement;
    while (el && (el.tagName === "IFRAME" || el.tagName === "FRAME")) {
      let inner = null;
      try {
        inner = el.contentDocument && el.contentDocument.activeElement;
      } catch (_) {}
      if (!inner) break;
      el = inner;
    }
    return el;
  };
  const KEY_CODES = { Enter: "Enter", Tab: "Tab", Escape: "Escape", Backspace: "Backspace", Delete: "Delete", ArrowUp: "ArrowUp", ArrowDown: "ArrowDown", ArrowLeft: "ArrowLeft", ArrowRight: "ArrowRight", " ": "Space", Home: "Home", End: "End", PageUp: "PageUp", PageDown: "PageDown" };
  const KEY_NUMBERS = { Enter: 13, Tab: 9, Escape: 27, Backspace: 8, Delete: 46, ArrowUp: 38, ArrowDown: 40, ArrowLeft: 37, ArrowRight: 39, " ": 32 };
  // US layout: punctuation has its own code and keyCode. Taking the char code instead turns "." into 46
  // (Delete), "," into 44, "-" into 45 (Insert) and "(" into 40 (ArrowDown), which editors treat as navigation.
  const PUNCT = { ".": ["Period", 190], ",": ["Comma", 188], "/": ["Slash", 191], ";": ["Semicolon", 186], "'": ["Quote", 222], "[": ["BracketLeft", 219], "]": ["BracketRight", 221], "\\": ["Backslash", 220], "-": ["Minus", 189], "=": ["Equal", 187], "`": ["Backquote", 192] };
  const SHIFTED = { "<": ",", ">": ".", "?": "/", ":": ";", '"': "'", "{": "[", "}": "]", "|": "\\", "_": "-", "+": "=", "~": "`", "!": "1", "@": "2", "#": "3", "$": "4", "%": "5", "^": "6", "&": "7", "*": "8", "(": "9", ")": "0" };
  const baseOf = (key) => SHIFTED[key] || key;
  const codeOf = (key) => {
    const base = baseOf(key);
    return KEY_CODES[key] || (PUNCT[base] ? PUNCT[base][0] : /^[a-z]$/i.test(key) ? "Key" + key.toUpperCase() : /^[0-9]$/.test(base) ? "Digit" + base : "");
  };
  // Other scripts (Korean and so on) come through an IME, whose keydown is keyCode 229.
  const keyCodeOf = (key) => {
    const base = baseOf(key);
    return KEY_NUMBERS[key] || (PUNCT[base] ? PUNCT[base][1] : /^[a-z0-9]$/i.test(base) ? base.toUpperCase().charCodeAt(0) : key.length === 1 && key.charCodeAt(0) > 127 ? 229 : 0);
  };
  const keyEvent = (el, type, key, mods = {}) => {
    // A keypress carries the character, not the key: "." is 46 there and 190 in the keydown.
    const keyCode = type === "keypress" ? (key === "Enter" ? 13 : key.charCodeAt(0)) : keyCodeOf(key);
    const shiftKey = key in SHIFTED || /^[A-Z]$/.test(key);
    return el.dispatchEvent(
      new (viewOf(el).KeyboardEvent)(type, { key, code: codeOf(key), keyCode, which: keyCode, charCode: type === "keypress" ? key.charCodeAt(0) : 0, shiftKey, bubbles: true, cancelable: true, composed: true, ...mods })
    );
  };
  const reader = (__PAGE_READER__)({ frames, find, missing, viewOf, visible, onScreen, clean, nameOf, roleOf, refOf, secretField, idle: (quiet) => api.idle(quiet) });
  // Fixed, so a page script cannot swap it by accident. The app still treats every answer as page data.
  const api = {
    ...reader,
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
    // 지금 화면에 보이는 요소를 먼저 담고, 남은 자리에 스크롤해야 보이는 요소(offscreen)를 담는다.
    // `hideValues`: 로그인 정보를 채운 문서라 입력 칸 값을 하나도 내보내지 않는다(앱이 정한다).
    // `savedLogins`: 이 사이트에 저장한 로그인 수(앱이 센다). 끝에 쓸 수 있는 길을 알려 준다.
    // `within`: only elements inside this target. `inView`: only elements on the screen now.
    snapshot: (limit = 300, hideValues = false, savedLogins = 0, within = null, inView = false) => {
      const { docs, blocked } = frames();
      const scope = within ? find(within) : null;
      if (within && !scope) return missing(within);
      const wanted = (el) => (!scope || scope.contains(el)) && (!inView || onScreen(el));
      const shown = [];
      const below = [];
      for (const [frame, doc] of docs.entries()) {
        for (const el of doc.querySelectorAll(INTERACTIVE)) {
          if (!wanted(el) || !visible(el)) continue;
          (onScreen(el) ? shown : below).push([frame, el]);
        }
      }
      const total = shown.length + below.length;
      const picked = shown.concat(below).slice(0, limit);
      const elements = picked.map(([frame, el]) => {
        const item = { ref: refOf(el), role: roleOf(el), name: nameOf(el) };
        if (el.tagName === "A") item.href = (el.getAttribute("href") || "").slice(0, 120);
        // 비밀번호·인증 코드 칸의 값은 늘, 로그인 정보를 채운 문서면 모든 입력 칸의 값을 내보내지 않는다.
        // 값이 있다는 것만 filled로 알린다.
        const field = "value" in el && el.tagName !== "BUTTON" && !/^(checkbox|radio)$/.test(el.type);
        if (el.tagName === "SELECT") {
          const option = el.selectedOptions[0];
          if (option) item.value = clean(option.textContent).slice(0, 80);
          item.options = [...el.options].slice(0, 15).map((o) => clean(o.textContent).slice(0, 40));
        } else if (field && el.value) {
          if (hideValues || secretField(el)) item.filled = true;
          else item.value = String(el.value).slice(0, 80);
        }
        if (el.checked || el.getAttribute("aria-checked") === "true") item.checked = true;
        if (el.disabled) item.disabled = true;
        if (!onScreen(el)) item.offscreen = true;
        if (frame) item.frame = frame;
        return item;
      });
      const headings = docs
        .flatMap((doc) => [...doc.querySelectorAll("h1,h2,h3")])
        .filter((el) => wanted(el) && visible(el))
        .slice(0, 30)
        .map((h) => h.tagName.toLowerCase() + " " + clean(h.innerText).slice(0, 80));
      const out = { url: location.href, title: document.title, scroll: `${Math.round(scrollY)}/${document.documentElement.scrollHeight}`, headings, elements };
      if (total > picked.length) out.more = `${total - picked.length}개 더 있음 — --max를 늘리거나 scroll 뒤 다시 snapshot`;
      if (blocked.length) out.crossOriginFrames = blocked.slice(0, 10);
      // 출력이 다음 할 일을 가르친다: 이 페이지의 WebMCP 도구와 저장한 로그인.
      let tools = [];
      try {
        const listed = window.__cozzleTools && window.__cozzleTools.list();
        if (listed) tools = listed.tools.slice(0, 20).map((t) => t.name);
      } catch (_) {}
      if (tools.length && !hideValues) out.pageTools = `WebMCP 도구 ${tools.join(", ")} — 누르기 전에 \`cozzle browser tools\`로 설명을 보고 \`cozzle browser call <이름> '<json>'\`로 부르세요`;
      if (savedLogins > 0 && !hideValues) out.savedLogin = `이 사이트에 저장한 로그인 ${savedLogins}개 — 로그인은 \`cozzle browser logins\` 뒤 \`cozzle browser login --account <아이디> --submit\`(eval 먼저 금지)`;
      return out;
    },
    text: (max = 8000) => {
      const parts = frames().docs.map((doc, i) => (i ? "\n[iframe]\n" : "") + (doc.body ? doc.body.innerText : ""));
      const text = parts.join("").replace(/\n{3,}/g, "\n\n").trim();
      return text.length > max ? text.slice(0, max) + "\n…(" + (text.length - max) + "자 더 있음, --max로 늘리세요)" : text;
    },
    html: (selector, max = 20000) => {
      const el = selector ? find(selector) : document.documentElement;
      if (!el) return missing(selector);
      const html = el.outerHTML;
      return html.length > max ? html.slice(0, max) + "…" : html;
    },
    click: (target) => {
      const { el, error } = reach(target);
      if (error) return error;
      const at = center(el);
      for (const type of ["pointerover", "mouseover", "pointerdown", "mousedown"]) mouse(el, type, at, { buttons: 1 });
      el.focus && el.focus({ preventScroll: true });
      for (const type of ["pointerup", "mouseup"]) mouse(el, type, at);
      el.click();
      return { ok: true, clicked: refOf(el), name: nameOf(el) };
    },
    hover: (target) => {
      const { el, error } = reach(target);
      if (error) return error;
      const at = center(el);
      for (const type of ["pointerover", "pointerenter", "mouseover", "mouseenter", "pointermove", "mousemove"]) mouse(el, type, at);
      return { ok: true, hovered: refOf(el), name: nameOf(el) };
    },
    fill: (target, value) => {
      const { el, error } = reach(target);
      if (error) return error;
      el.focus && el.focus({ preventScroll: true });
      if (el.isContentEditable) {
        el.textContent = value;
        el.dispatchEvent(new Event("input", { bubbles: true }));
      } else if (el.tagName === "SELECT") {
        return window.__cozzle.select(target, value);
      } else if (el.tagName === "INPUT" || el.tagName === "TEXTAREA") {
        if (/^(checkbox|radio)$/.test(el.type)) return fail(`${target}는 ${el.type}입니다. \`cozzle browser check ${target}\`를 쓰세요`);
        if (el.type === "file") return fail(`${target}는 파일 칸입니다. \`cozzle browser upload ${target} <파일>\`을 쓰세요`);
        setValue(el, value);
      } else {
        return fail(`${target}(${describe(el)})는 입력 칸이 아닙니다. 입력 칸을 snapshot에서 찾거나, 직접 만든 입력이면 click 뒤 \`cozzle browser type <글자>\`를 쓰세요`);
      }
      return { ok: true, filled: refOf(el) };
    },
    // 옵션을 값이나 보이는 이름으로 고른다.
    select: (target, wanted) => {
      const { el, error } = reach(target);
      if (error) return error;
      if (el.tagName !== "SELECT")
        return fail(`${target}(${describe(el)})는 <select>가 아닙니다. 직접 만든 목록이면 click으로 펼친 뒤 옵션을 click하세요`);
      const options = [...el.options];
      const label = (o) => clean(o.textContent);
      const want = clean(wanted);
      const option =
        options.find((o) => o.value === wanted) ||
        options.find((o) => label(o) === want) ||
        options.find((o) => label(o).toLowerCase().includes(want.toLowerCase()));
      if (!option) return fail(`"${wanted}" 옵션이 없습니다. 고를 수 있는 것: ${options.slice(0, 20).map(label).join(", ")}`);
      if (option.disabled) return fail(`"${label(option)}" 옵션은 고를 수 없게 막혀 있습니다`);
      el.focus && el.focus({ preventScroll: true });
      setValue(el, option.value);
      return { ok: true, selected: option.value, label: label(option) };
    },
    check: (target, on) => {
      const { el, error } = reach(target);
      if (error) return error;
      const state = () => (el.tagName === "INPUT" ? el.checked : el.getAttribute("aria-checked") === "true");
      const toggles = (el.tagName === "INPUT" && /^(checkbox|radio)$/.test(el.type)) || /^(checkbox|switch|radio|menuitemcheckbox)$/.test(el.getAttribute("role") || "");
      if (!toggles) {
        // 라벨을 가리켰으면 그 칸을 쓴다.
        const control = el.control || el.querySelector("input[type=checkbox],input[type=radio],[role=checkbox],[role=switch]");
        if (control && control !== el) return window.__cozzle.check(refOf(control), on);
        return fail(`${target}(${describe(el)})는 체크박스·라디오·스위치가 아닙니다`);
      }
      if (on === false && el.type === "radio") return fail("라디오 단추는 끌 수 없습니다. 같은 묶음의 다른 단추를 check하세요");
      if (state() !== on) window.__cozzle.click(refOf(el));
      if (state() !== on) return fail(`${target}의 상태가 바뀌지 않았습니다(페이지가 막음). snapshot으로 확인하세요`);
      return { ok: true, checked: state() };
    },
    // 포커스된 칸에 글자를 하나씩 친다. 글자마다 keydown·keypress·input·keyup이 일어난다.
    type: (text) => {
      const el = focused();
      if (!el || el === document.body || el === document.documentElement)
        return fail("포커스된 입력 칸이 없습니다. 먼저 `cozzle browser click <ref>`로 입력 칸을 누르세요");
      const doc = el.ownerDocument;
      const editable = el.isContentEditable || ((el.tagName === "INPUT" || el.tagName === "TEXTAREA") && !el.readOnly && !el.disabled);
      for (const ch of [...text]) {
        if (ch === "\n") {
          window.__cozzle.press("Enter");
          continue;
        }
        if (!keyEvent(el, "keydown", ch)) continue;
        if (!keyEvent(el, "keypress", ch) || !editable) {
          keyEvent(el, "keyup", ch);
          continue;
        }
        // execCommand는 실제 입력처럼 beforeinput·input을 일으키고 커서 자리에 넣는다.
        if (!doc.execCommand("insertText", false, ch)) setValue(el, (el.value || "") + ch);
        keyEvent(el, "keyup", ch);
      }
      return { ok: true, typed: [...text].length, target: describe(el), editable };
    },
    press: (key) => {
      const el = focused() || document.body;
      const mods = {};
      const parts = key.split("+");
      key = parts.pop();
      for (const m of parts) mods[{ ctrl: "ctrlKey", control: "ctrlKey", shift: "shiftKey", alt: "altKey", option: "altKey", meta: "metaKey", cmd: "metaKey" }[m.toLowerCase()] || "x"] = true;
      // "Ctrl+A" names the key, not a capital letter: Shift is down only when it is named.
      if (parts.length && /^[a-z]$/i.test(key)) mods.shiftKey = !!mods.shiftKey;
      const go = keyEvent(el, "keydown", key, mods);
      if (key.length === 1 || key === "Enter") keyEvent(el, "keypress", key, mods);
      keyEvent(el, "keyup", key, mods);
      if (go && key === "Enter" && el.form && el.tagName !== "TEXTAREA") el.form.requestSubmit ? el.form.requestSubmit() : el.form.submit();
      return { ok: true, key, target: el.tagName.toLowerCase() };
    },
    // 끌어다 놓기. draggable 요소는 HTML 끌어 놓기 이벤트, 나머지는 포인터·마우스를 움직이는 이벤트로 한다.
    drag: (from, to) => {
      const a = reach(from);
      if (a.error) return a.error;
      const target = find(to);
      if (!target) return missing(to);
      const source = a.el;
      const start = center(source);
      const end = center(target);
      if (source.draggable) {
        const data = new DataTransfer();
        const drag = (el, type, at) => el.dispatchEvent(new DragEvent(type, { bubbles: true, cancelable: true, composed: true, dataTransfer: data, ...at }));
        drag(source, "dragstart", start);
        drag(source, "drag", start);
        drag(target, "dragenter", end);
        drag(target, "dragover", end);
        drag(target, "drop", end);
        drag(source, "dragend", end);
        return { ok: true, mode: "html5", from: refOf(source), to: refOf(target) };
      }
      mouse(source, "pointerdown", start, { buttons: 1 });
      mouse(source, "mousedown", start, { buttons: 1 });
      const steps = 8;
      for (let i = 1; i <= steps; i++) {
        const at = { clientX: start.clientX + ((end.clientX - start.clientX) * i) / steps, clientY: start.clientY + ((end.clientY - start.clientY) * i) / steps };
        const under = source.ownerDocument.elementFromPoint(at.clientX, at.clientY) || target;
        mouse(under, "pointermove", at, { buttons: 1 });
        mouse(under, "mousemove", at, { buttons: 1 });
      }
      mouse(target, "pointerup", end);
      mouse(target, "mouseup", end);
      return { ok: true, mode: "pointer", from: refOf(source), to: refOf(target) };
    },
    // 앱이 읽어 준 파일(base64)을 파일 칸에 넣거나, 파일 칸이 아니면 그 요소에 끌어다 놓는다.
    upload: (target, files) => {
      const el = find(target);
      if (!el) return missing(target);
      const input = el.matches("input[type=file]") ? el : (el.control && el.control.matches("input[type=file]") && el.control) || el.querySelector("input[type=file]");
      const data = new DataTransfer();
      for (const f of files) {
        const raw = atob(f.data);
        const bytes = new Uint8Array(raw.length);
        for (let i = 0; i < raw.length; i++) bytes[i] = raw.charCodeAt(i);
        data.items.add(new File([bytes], f.name, { type: f.type, lastModified: Date.now() }));
      }
      if (input) {
        if (!input.multiple && files.length > 1) return fail("이 파일 칸은 파일 하나만 받습니다");
        input.files = data.files;
        input.dispatchEvent(new Event("input", { bubbles: true }));
        input.dispatchEvent(new Event("change", { bubbles: true }));
        return { ok: true, mode: "input", files: files.map((f) => f.name), count: input.files.length };
      }
      if (!visible(el)) return hidden(el, target);
      el.scrollIntoView({ block: "center" });
      const at = center(el);
      for (const type of ["dragenter", "dragover", "drop"]) el.dispatchEvent(new DragEvent(type, { bubbles: true, cancelable: true, composed: true, dataTransfer: data, ...at }));
      return { ok: true, mode: "drop", files: files.map((f) => f.name) };
    },
    scroll: (where) => {
      if (where === "top") window.scrollTo(0, 0);
      else if (where === "bottom") window.scrollTo(0, document.documentElement.scrollHeight);
      else if (where === "up") window.scrollBy(0, -window.innerHeight * 0.8);
      else if (where === "down") window.scrollBy(0, window.innerHeight * 0.8);
      else {
        // Text that is no control's name is looked for in the page's own text.
        const el = find(where) || (where.startsWith("text:") && reader.locate(where.slice(5)));
        if (!el) return missing(where);
        el.scrollIntoView({ block: "center" });
      }
      const height = document.documentElement.scrollHeight;
      return { ok: true, y: Math.round(window.scrollY), height, atBottom: window.scrollY + window.innerHeight >= height - 2 };
    },
    // 선택자에 맞는 요소나 글이 보이면 true.
    exists: (target) => {
      if (target.startsWith("text:")) return frames().docs.some((doc) => (doc.body ? doc.body.innerText : "").includes(target.slice(5)));
      const el = find(target);
      return !!el && visible(el);
    },
    // 문서를 다 읽었고 fetch·XHR이 quiet ms 동안 없으면 true.
    idle: (quiet = 500) => document.readyState === "complete" && inflight === 0 && Date.now() - netChanged >= quiet,
    // 주소가 패턴에 맞으면 true. `*`가 있으면 전체 맞춤(glob), 없으면 들어 있기만 하면 된다.
    urlIs: (pattern) => {
      if (!pattern.includes("*")) return location.href.includes(pattern);
      const source = pattern.split("*").map((p) => p.replace(/[.+?^${}()|[\]\\]/g, "\\$&")).join(".*");
      return new RegExp("^" + source + "$").test(location.href);
    },
    // 요소 영역(문서 기준이 아닌 웹뷰 화면 기준 CSS 픽셀). 스크린샷 --selector가 쓴다.
    rect: (target) => {
      const { el, error } = reach(target);
      if (error) return error;
      return { ok: true, ...screenBox(el) };
    },
    // 문서 전체 크기. 스크린샷 --full이 쓴다.
    pageSize: () => ({ w: Math.max(document.documentElement.scrollWidth, innerWidth), h: Math.max(document.documentElement.scrollHeight, innerHeight), vw: innerWidth, vh: innerHeight, y: scrollY }),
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
    // 페이지 위에 도형·글자를 그린다. 좌표는 문서 기준 CSS 픽셀, ref·선택자로 그린 상자는 그 요소를 따라간다.
    // 그림 층은 클릭을 막지 않는다.
    draw: (spec) => {
      if (spec.hidden !== undefined) tabShown = !spec.hidden;
      if (spec.shape === "clear") {
        const kept = spec.mark ? drawings.filter((d) => d.spec.mark !== spec.mark) : [];
        drawings.splice(0, drawings.length, ...kept);
        paint();
        return { ok: true, cleared: true };
      }
      if (!SHAPES.includes(spec.shape)) return fail("모르는 도형입니다: " + spec.shape);
      let el = null;
      if (spec.target) {
        el = find(spec.target);
        if (!el) return missing(spec.target);
      }
      drawings.push({ spec, el });
      startDrawing();
      const out = { ok: true, shape: spec.shape, count: drawings.length, shown: tabShown, at: areaOf(drawings[drawings.length - 1]) };
      // The app saves these to draw the shape again after a reload: refs do not survive one.
      if (el) {
        const r = screenBox(el);
        out.selector = cssPath(el);
        out.rect = { x: r.x + scrollX, y: r.y + scrollY, w: r.w, h: r.h };
      }
      return out;
    },
    // Saved drawings for a page loaded anew (reload, restart). A target not found uses its saved rectangle.
    redraw: (specs) => {
      drawings.length = 0;
      for (const spec of specs || []) {
        if (SHAPES.includes(spec.shape)) drawings.push({ spec, el: spec.target ? find(spec.target) : null });
      }
      startDrawing();
      return { ok: true, count: drawings.length, shown: tabShown };
    },
    // Where the marks are, for the app's own controls to remove them (browser_marks.rs).
    marks: () => drawings.filter((d) => d.spec.mark).map((d) => ({ mark: d.spec.mark, ...areaOf(d) })).filter((m) => m.x !== undefined),
    // The app calls this when the tab is shown or hidden (Browser::set_shown).
    shown: (on) => {
      tabShown = !!on;
      paint();
      startTicking();
      return tabShown;
    },
    // 페이지가 WebMCP로 등록한 도구(browser_webmcp.js). frames()가 들여다볼 수 있는 같은 origin 문서만 본다.
    // 다른 origin iframe의 도구는 여기에 나오지 않는다. 값은 모두 페이지가 준 것이라 앱이 다시 거른다.
    // Declarative form tools and schema issues come along; the app derives their schemas.
    tools: () => {
      const out = [];
      const forms = [];
      const issues = [];
      let ready = true;
      for (const [frame, doc] of frames().docs.entries()) {
        const view = doc.defaultView;
        try {
          const listed = view && view.__cozzleTools && view.__cozzleTools.list();
          if (!listed) continue;
          if (!listed.ready) ready = false;
          const origin = view.origin;
          for (const tool of listed.tools.slice(0, 200)) out.push({ ...tool, frame, origin });
          for (const form of (listed.forms || []).slice(0, 50)) forms.push({ ...form, frame, origin });
          for (const issue of (listed.issues || []).slice(0, 50)) issues.push({ ...issue, frame, origin });
        } catch (_) {}
        if (out.length >= 200 || forms.length >= 200) break;
      }
      return { ready, tools: out, forms, issues };
    },
    // Writes each WebMCP schema warning to the console once per document, as errors or warnings.
    toolIssues: (list) => {
      for (const issue of list || []) {
        const key = JSON.stringify(issue);
        if (reportedIssues.has(key)) continue;
        reportedIssues.add(key);
        const where = [issue.tool && `tool "${issue.tool}"`, issue.element].filter(Boolean).join(", ");
        const write = issue.severity === "error" ? logError : logWarn;
        write(`WebMCP: ${issue.message}${where ? ` (${where})` : ""}`);
      }
      return true;
    },
    toolStart: (frame, name, input) => {
      const doc = frames().docs[frame];
      const view = doc && doc.defaultView;
      if (!view || !view.__cozzleTools) return fail("그 프레임이 사라졌습니다. `cozzle browser tools`로 다시 보세요");
      const started = view.__cozzleTools.start(name, input);
      if (!started || started.ok !== true) return fail((started && started.error) || "도구를 시작하지 못했습니다");
      // A form tool that filled or submitted at once answers here.
      if (started.finished) {
        push(logs, MAX_LOGS, { level: "info", text: short(`[webmcp] call ${name} (frame ${frame}): ${started.finished.state}`), at: Date.now() });
        return { ok: true, finished: started.finished };
      }
      const key = "t" + nextCall++;
      toolCalls.set(key, { tools: view.__cozzleTools, id: started.call, name });
      push(logs, MAX_LOGS, { level: "info", text: short(`[webmcp] call ${name} (frame ${frame})`), at: Date.now() });
      return { ok: true, call: key };
    },
    toolPoll: (key) => {
      const call = toolCalls.get(key);
      if (!call) return { state: "gone" };
      let state;
      try {
        state = call.tools.poll(call.id);
      } catch (_) {
        state = { state: "gone" };
      }
      if (state.state !== "running") {
        toolCalls.delete(key);
        push(logs, MAX_LOGS, { level: state.state === "done" ? "info" : "error", text: short(`[webmcp] ${call.name}: ${state.state}`), at: Date.now() });
      }
      return state;
    },
    toolCancel: (key) => {
      const call = toolCalls.get(key);
      if (!call) return false;
      toolCalls.delete(key);
      push(logs, MAX_LOGS, { level: "error", text: short(`[webmcp] ${call.name}: cancelled`), at: Date.now() });
      try {
        return call.tools.cancel(call.id);
      } catch (_) {
        return false;
      }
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
  Object.defineProperty(window, "__cozzle", { value: Object.freeze(api) });
})();
