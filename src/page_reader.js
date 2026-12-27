// How agents read a page: `cozzle browser markdown|find|extract|changes` and `wait --stable`.
// `page_reader::runtime` puts this function into browser_runtime.js, so both engines run the same code.
// It only reads: no field value leaves the page (a field says `filled`), and nothing is sent anywhere.
// It runs in the page's own world, so a hostile page can still answer what it likes: the limits, the cleaning and
// the marks that hold are in page_reader.rs. Here they keep an honest page's answer right and the page responsive.
({ frames, find, missing, viewOf, visible, onScreen, clean, nameOf, roleOf, refOf, secretField, idle }) => {
  // A page of any size or shape must not hold up the app.
  const MAX_MS = 4000;
  const MAX_NODES = 200000;
  const MAX_DEPTH = 400;
  const MAX_URL = 2000;
  const MAX_COLUMNS = 100;
  const MAX_TABLE_ROWS = 5000;
  const MAX_CELL = 2000;
  const MAX_TABLE_TEXT = 500000;
  const SKIP = new Set("script,style,noscript,template,head,meta,link,title,object,embed,datalist,colgroup,param,source,track,rp,annotation,annotation-xml".split(","));
  // A form field named `childNodes` hides the form's own property, so these come from the prototype.
  const getter = (name) => {
    const own = window.Node && Object.getOwnPropertyDescriptor(Node.prototype, name);
    return own ? (node) => own.get.call(node) : (node) => node[name];
  };
  const childNodes = getter("childNodes");
  const typeOf = getter("nodeType");
  const getAttribute = window.Element ? (el, name) => Element.prototype.getAttribute.call(el, name) : (el, name) => el.getAttribute(name);
  const tagOf = (el) => String(el.localName).toLowerCase();
  const attr = (el, name) => getAttribute(el, name) || "";

  // ---- Walking what the user sees ----

  const budget = () => ({ nodes: 0, end: Date.now() + MAX_MS, cut: false });
  const spent = (b) => {
    if (!b.cut && (++b.nodes > MAX_NODES || (b.nodes % 128 === 0 && Date.now() > b.end))) b.cut = true;
    return b.cut;
  };
  // For steps that each cost a lot: asks the clock every time.
  const late = (b) => {
    if (Date.now() > b.end) b.cut = true;
    return b.cut;
  };
  // Children as drawn: an open shadow tree instead of the light one, and what a slot was given.
  const kids = (node) => {
    if (node.shadowRoot) return [...childNodes(node.shadowRoot)];
    if (typeOf(node) === 1 && tagOf(node) === "slot" && node.assignedNodes) {
      const given = node.assignedNodes({ flatten: true });
      if (given.length) return given;
    }
    return [...childNodes(node)];
  };
  const CONSENT = /\b(uses?|using|accept|store|allow|reject)\b[^.]{0,80}\bcookies?\b|\bcookies?\b[^.]{0,120}\b(accept|consent|allow|reject|preferences|agree)\b|쿠키[^.]{0,80}(사용|동의|허용|거부|수집)/i;
  const AGREE = /accept|agree|allow|reject|decline|got it|^ok|동의|허용|거부|확인|수락/i;
  const isConsentBanner = (el, style, b) => {
    const named = /cookie-?(banner|bar|notice|consent|popup|law)|consent-?(banner|bar|manager|popup)/i.test(attr(el, "id") + " " + attr(el, "class"));
    if (!named && style.position !== "fixed" && !/^(alert)?dialog$/.test(attr(el, "role"))) return false;
    // Reading all the text of many elements inside each other adds up.
    if (late(b)) return false;
    const text = el.textContent || "";
    if (text.length > 3000 || !CONSENT.test(clean(text)) || el.querySelector("main,article")) return false;
    return [...el.querySelectorAll("button,a,[role=button],input[type=submit]")].some((b) => AGREE.test(clean(b.textContent || b.value)));
  };
  // Whether the element and all in it stay out: not drawn, or no content. `left` collects what an agent should know.
  const gone = (el, style, left, b) => {
    if (style.display === "none" || el.id === "__cozzle_draw") return true;
    if (style.opacity === "0") {
      if (!late(b) && clean(el.textContent)) left.add("transparent");
      return true;
    }
    // An open dialog marks the page behind it aria-hidden, so only small decoration goes.
    if (attr(el, "aria-hidden") === "true" && !el.querySelector("h1,h2,h3,p,a[href],button,input")) return true;
    if (style.position === "absolute" || style.position === "fixed") {
      const r = el.getBoundingClientRect();
      const view = viewOf(el);
      const isClipped = r.width <= 1 && r.height <= 1 && style.overflow !== "visible";
      const isOutside = r.width > 0 && (r.right + view.scrollX <= 0 || r.bottom + view.scrollY <= 0);
      if ((isClipped || isOutside) && !el.querySelector("math")) return true;
    }
    if (isConsentBanner(el, style, b)) {
      left.add("cookies");
      return true;
    }
    return false;
  };
  // Text the user sees only as dots, or a code field built from an editable element. It says `filled`, never what.
  // Real fields have dots too in some engines, and `control` speaks for them.
  const isConcealed = (el, style) =>
    !/^(input|select|textarea)$/.test(tagOf(el)) && ((style.webkitTextSecurity || "none") !== "none" || (el.isContentEditable && secretField(el)));
  const concealed = (el) => {
    const name = clean(attr(el, "aria-label") || attr(el, "placeholder") || attr(el, "title")).slice(0, 80).replace(/"/g, "'");
    return `[hidden text "${name}"${clean(el.textContent) ? ", filled" : ""}]`;
  };
  const styleOf = (el) => viewOf(el).getComputedStyle(el);
  const isBlock = (style) => !/^(inline|contents|ruby)/.test(style.display);
  const innerDocument = (frame) => {
    try {
      return frame.contentDocument && frame.contentDocument.body ? frame.contentDocument : null;
    } catch (_) {
      return null;
    }
  };

  // ---- Markdown ----

  // Collects inline text into `line` and finished blocks into `blocks`. `flat`: a heading, cell or link, one line.
  const writer = (flat = false) => ({
    flat,
    line: "",
    blocks: [],
    end(gap = false) {
      const lines = this.line.split("\n").map((l) => l.replace(/[ \t\u00a0]+/g, " ").trim());
      this.line = "";
      const text = lines.join("\n").replace(/\n{2,}/g, "\n").replace(/^\n|\n$/g, "");
      if (!text) return;
      // Page text that starts like Markdown stays text.
      const safe = flat ? text : text.replace(/^(#{1,6} |> |[-+*] |```|---+$|\d+[.)] )/gm, "\\$1");
      this.blocks.push({ text: safe, gap });
    },
    block(text, gap) {
      this.end();
      if (text) this.blocks.push({ text, gap });
    },
    join(tight = false) {
      this.end();
      return this.blocks.map((b, i) => (i ? (!tight && (b.gap || this.blocks[i - 1].gap) ? "\n\n" : "\n") : "") + b.text).join("");
    },
  });
  const oneLine = (text) => text.replace(/\s*\n\s*/g, " ").trim();
  // The address in full. None for scripts and embedded data.
  const address = (el, raw) => {
    if (!raw) return "";
    try {
      const url = new URL(raw, el.baseURI);
      if (!/^(https?|mailto|tel|file|ftp):$/.test(url.protocol) || url.href.length > MAX_URL) return "";
      return url.href.replace(/\(/g, "%28").replace(/\)/g, "%29");
    } catch (_) {
      return "";
    }
  };
  const linked = (c, text, url) => {
    if (!url || c.links === "none") return text;
    if (c.links !== "list") return `[${text}](${url})`;
    if (!c.numbers.has(url)) c.numbers.set(url, c.numbers.size + 1);
    return `[${text}][${c.numbers.get(url)}]`;
  };
  const refMark = (el, c) => (c.refs ? ` {${refOf(el)}}` : "");
  const inside = (el, out, c, depth, style) => {
    const mute = style && style.visibility !== "visible";
    for (const kid of kids(el)) {
      if (typeOf(kid) === 3 && mute) continue;
      walk(kid, out, c, depth + 1, style);
    }
  };
  const flat = (el, c, depth, style) => {
    const out = writer(true);
    inside(el, out, c, depth, style);
    return oneLine(out.join(true));
  };
  const spaced = (el, text) => {
    const raw = el.textContent || "";
    return (/^\s/.test(raw) ? " " : "") + text + (/\s$/.test(raw) ? " " : "");
  };
  const inlineCode = (text) => {
    const ticks = "`".repeat(Math.max(0, ...(text.match(/`+/g) || []).map((t) => t.length)) + 1);
    const pad = /^`|`$/.test(text) ? " " : "";
    return ticks + pad + text + pad + ticks;
  };

  const codeText = (el, b) => {
    let out = "";
    let ended = false;
    const add = (text) => {
      if (!text) return;
      if (ended && !text.startsWith("\n")) out += "\n";
      ended = false;
      out += text;
    };
    const go = (node, depth) => {
      if (spent(b) || depth > MAX_DEPTH) return;
      if (typeOf(node) === 3) return add(node.data);
      if (typeOf(node) !== 1) return;
      const tag = tagOf(node);
      if (tag === "br") return add("\n");
      if (SKIP.has(tag) || tag === "button") return;
      const style = styleOf(node);
      if (style.visibility !== "visible" || gone(node, style, new Set(), b)) return;
      if (isConcealed(node, style)) return add(concealed(node));
      // Line numbers next to the code.
      if ((style.userSelect || style.webkitUserSelect) === "none" && /^[\s\d]*$/.test(node.textContent)) return;
      const block = isBlock(style);
      if (block && out && !out.endsWith("\n")) ended = true;
      for (const kid of kids(node)) go(kid, depth + 1);
      if (block && out && !out.endsWith("\n")) ended = true;
    };
    for (const kid of kids(el)) go(kid, 0);
    return out.replace(/^\n/, "").replace(/\s+$/, "");
  };
  const languageOf = (pre) => {
    const code = pre.querySelector("code");
    for (const el of [code, pre, pre.parentElement, pre.parentElement && pre.parentElement.parentElement]) {
      if (!el) continue;
      const named = attr(el, "data-language") || attr(el, "data-lang");
      const found = named || (attr(el, "class").match(/(?:^|\s)(?:language|lang|highlight-source|brush:)[-\s]?([\w+#.-]+)/) || [])[1] || "";
      if (/^[\w+#.-]{1,30}$/.test(found)) return /^(none|text|plaintext|plain)$/.test(found) ? "" : found.toLowerCase();
    }
    return "";
  };
  const codeBlock = (el, out, c) => {
    const text = codeText(el, c.b);
    if (!text) return;
    const fence = "`".repeat(Math.max(2, ...(text.match(/`{3,}/g) || []).map((t) => t.length)) + 1);
    out.block(`${fence}${languageOf(el)}\n${text}\n${fence}`, true);
  };

  // The visible text of an element without links or refs.
  const plain = (node, c) => {
    const out = writer(true);
    walk(node, out, { ...c, links: "none", refs: false, inLink: true, naming: true }, 0, null);
    return oneLine(out.join(true));
  };

  // A form control in short. Values never show: a field only says that it is filled.
  const CONTROL_ROLES = /^(button|tab|switch|checkbox|radio|menuitem|menuitemcheckbox|menuitemradio|combobox|textbox|searchbox|slider|spinbutton)$/;
  const control = (el, c) => {
    const tag = tagOf(el);
    const type = tag === "input" ? String(el.type || "text") : "";
    if (type === "hidden") return "";
    const label = tag === "select" && !attr(el, "aria-label") && el.labels && el.labels[0];
    // The text of a label around a list holds every option too.
    const around = label && label.contains(el) ? kids(label).filter((kid) => !kid.contains(el)).map((kid) => plain(kid, c)).join(" ") : "";
    const isField = /^(input|select|textarea)$/.test(tag);
    const given = clean(attr(el, "aria-label") || attr(el, "title"));
    // Not the text as the page holds it, which would name hidden and masked words.
    const own = isField || attr(el, "aria-labelledby") ? nameOf(el) : given || plain(el, c) || clean(attr(el, "name"));
    const name = clean(around || own).slice(0, 80).replace(/"/g, "'");
    const role = attr(el, "role");
    const said = (key) => attr(el, "aria-" + key) === "true";
    if (/^(checkbox|radio)$/.test(type) || /^(checkbox|radio|switch)$/.test(role)) {
      const on = type ? el.checked : said("checked");
      return `[${on ? "x" : " "}] ${name}${el.disabled ? " (disabled)" : ""}${refMark(el, c)}`;
    }
    const isButton = tag === "button" || /^(submit|button|reset|image)$/.test(type);
    const kind = role && CONTROL_ROLES.test(role) ? role : isButton ? "button" : type ? "input:" + type : tag;
    const state = [];
    if (tag === "select") {
      const option = el.selectedOptions && el.selectedOptions[0];
      if (option && !secretField(el)) state.push(`selected "${clean(option.textContent).slice(0, 80).replace(/"/g, "'")}"`);
      state.push(`${el.options.length} options`);
    }
    if (el.required || said("required")) state.push("required");
    if (!isButton && (tag === "input" || tag === "textarea") && el.value) state.push("filled");
    if (said("invalid")) state.push("invalid");
    if (el.disabled || said("disabled")) state.push("disabled");
    for (const key of ["selected", "expanded", "pressed"]) if (said(key)) state.push(key);
    return `[${kind} "${name}"${state.map((s) => ", " + s).join("")}]${refMark(el, c)}`;
  };

  // The cells of a table with spans filled in. `repeat` puts a wide cell's text into each of its columns.
  const grid = (table, c, depth, repeat) => {
    const rows = [];
    const down = [];
    let heads = 0;
    let size = 0;
    for (const tr of [...table.rows].slice(0, MAX_TABLE_ROWS)) {
      // Wide and tall cells repeat their text, so a small page can ask for a huge table.
      if (size > MAX_TABLE_TEXT) c.b.cut = true;
      if (spent(c.b)) break;
      const style = styleOf(tr);
      if (gone(tr, style, c.left, c.b)) continue;
      const row = [];
      const place = () => {
        while (down[row.length] && down[row.length].left > 0) {
          down[row.length].left--;
          row.push(down[row.length].text);
        }
      };
      let isHead = tr.cells.length > 0;
      for (const cell of tr.cells) {
        const cellStyle = styleOf(cell);
        if (cellStyle.display === "none") continue;
        place();
        const text = isConcealed(cell, cellStyle) ? concealed(cell) : flat(cell, c, depth + 1, cellStyle).slice(0, MAX_CELL);
        if (tagOf(cell) !== "th") isHead = false;
        for (let i = 0; i < Math.max(1, cell.colSpan || 1) && row.length < MAX_COLUMNS; i++) {
          const value = i && !repeat ? "" : text;
          down[row.length] = { left: (cell.rowSpan || 1) - 1, text: value };
          row.push(value);
        }
      }
      place();
      const inHead = tr.parentNode && tagOf(tr.parentNode) === "thead";
      if ((isHead || inHead) && heads === rows.length) heads++;
      rows.push(row);
      size += row.reduce((sum, text) => sum + text.length + 1, 0);
    }
    const width = Math.max(0, ...rows.map((r) => r.length));
    for (const row of rows) while (row.length < width) row.push("");
    return { rows, heads: heads === rows.length ? Math.min(1, heads) : heads, width };
  };
  const isLayout = (table) =>
    /^(presentation|none)$/.test(attr(table, "role")) || !table.rows.length || !!table.querySelector("table,pre,form,h1,h2") || [...table.rows].every((r) => r.cells.length < 2);
  const markdownTable = (table, out, c, depth) => {
    const caption = table.caption && flat(table.caption, c, depth + 1, styleOf(table.caption));
    const { rows, heads, width } = grid(table, c, depth, false);
    if (!width || rows.every((r) => r.every((cell) => !cell))) return;
    const line = (row) => `| ${row.map((cell) => cell.replace(/\|/g, "\\|")).join(" | ")} |`;
    const head = heads ? rows[0] : Array(width).fill("");
    const body = heads ? rows.slice(1) : rows;
    if (caption) out.block(`**${caption}**`, true);
    out.block([line(head), `|${" --- |".repeat(width)}`, ...body.map(line)].join("\n"), true);
  };

  const list = (el, out, c, depth, style) => {
    const items = [];
    let n = tagOf(el) === "ol" ? Number(el.start) || 1 : 0;
    for (const kid of kids(el)) {
      if (typeOf(kid) !== 1 || spent(c.b)) continue;
      const sub = writer();
      if (tagOf(kid) !== "li") {
        walk(kid, sub, c, depth + 1, style);
        if (sub.join(true)) items.push(sub.join(true));
        continue;
      }
      const own = styleOf(kid);
      if (gone(kid, own, c.left, c.b)) continue;
      if (n && kid.hasAttribute("value")) n = Number(kid.value) || n;
      if (isConcealed(kid, own)) sub.line = concealed(kid);
      else inside(kid, sub, c, depth + 1, own);
      const text = sub.join(true);
      if (!text) continue;
      const mark = n ? `${n++}. ` : "- ";
      items.push(mark + text.replace(/\n/g, "\n" + " ".repeat(mark.length)));
    }
    out.block(items.join("\n"), true);
  };

  const link = (el, out, c, depth, style) => {
    const sub = writer(out.flat);
    inside(el, sub, { ...c, inLink: true }, depth, style);
    sub.end();
    const url = c.inLink ? "" : address(el, attr(el, "href") || attr(el, "xlink:href"));
    const label = clean(attr(el, "aria-label") || attr(el, "title"));
    if (!sub.blocks.length && label) sub.blocks.push({ text: label, gap: false });
    // The mark beside a heading that links to itself says nothing.
    if (!sub.blocks.length || (sub.blocks.length === 1 && /^[#¶§🔗]+$/u.test(sub.blocks[0].text))) return;
    const wrap = (text) => {
      const [, lead, rest] = text.match(/^(#{1,6} )?([^]*)$/);
      return (lead || "") + linked(c, oneLine(rest), url) + (c.inLink ? "" : refMark(el, c));
    };
    if (sub.blocks.length === 1 && !sub.blocks[0].gap && !isBlock(style)) {
      out.line += spaced(el, wrap(sub.blocks[0].text));
      return;
    }
    // A card: the link sits on its heading, or on its first line.
    const at = Math.max(0, sub.blocks.findIndex((b) => /^#{1,6} /.test(b.text)));
    const main = sub.blocks[at];
    if (main.text.includes("\n")) sub.blocks.push({ text: wrap(label || "link"), gap: false });
    else main.text = wrap(main.text);
    out.end();
    out.blocks.push(...sub.blocks);
  };

  const image = (el, c) => {
    if (/^(presentation|none)$/.test(attr(el, "role"))) return "";
    const alt = getAttribute(el, "alt");
    if (alt !== null && !clean(alt)) return "";
    const r = el.getBoundingClientRect();
    // Without an alt text only a picture of some size is content, and the missing text is worth seeing.
    if (alt === null && (r.width < 100 || r.height < 100)) return "";
    const url = address(el, el.currentSrc || attr(el, "src"));
    const text = "!" + linked(c, clean(alt).slice(0, 300), url);
    return text.startsWith("![") ? text : `![${text.slice(1)}]`;
  };

  const LANDMARKS = /^(navigation|complementary|banner|contentinfo|search)$/;
  const walk = (node, out, c, depth, parentStyle) => {
    if (spent(c.b)) return;
    if (typeOf(node) === 3) {
      const keep = parentStyle && /^(pre|break-spaces)/.test(parentStyle.whiteSpace);
      out.line += keep && !out.flat ? node.data : node.data.replace(/[ \t\r\n\f]+/g, " ");
      return;
    }
    if (typeOf(node) !== 1) return;
    if (depth > MAX_DEPTH) {
      c.b.cut = true;
      return;
    }
    const tag = tagOf(node);
    if (SKIP.has(tag)) return;
    if (tag === "br") {
      out.line += out.flat ? " " : "\n";
      return;
    }
    const style = styleOf(node);
    if (gone(node, style, c.left, c.b)) return;
    if (isConcealed(node, style)) {
      out.line += ` ${concealed(node)}${refMark(node, c)} `;
      return;
    }
    const role = attr(node, "role");
    if (c.main && (/^(nav|aside|footer)$/.test(tag) || LANDMARKS.test(role))) return;
    const heading = /^h[1-6]$/.test(tag) ? Number(tag[1]) : role === "heading" ? Math.min(6, Math.max(1, Number(attr(node, "aria-level")) || 2)) : 0;
    if (heading) {
      const text = flat(node, c, depth, style);
      if (text) out.block(out.flat ? text : "#".repeat(heading) + " " + text, true);
      return;
    }
    // While a control is named, only its text counts, or naming would never end.
    const isField = /^(input|select|textarea)$/.test(tag);
    if (isField && c.naming) return;
    if (!c.naming && (CONTROL_ROLES.test(role) || tag === "button" || isField)) {
      const text = control(node, c);
      if (!node.isContentEditable && (isField || clean(node.innerText).length <= 80)) {
        out.line += text && ` ${text} `;
        return;
      }
      // More text than a name holds: a card that is a button, or an editor.
      out.block(text, false);
      inside(node, out, c, depth, style);
      out.end();
      return;
    }
    switch (tag) {
      case "hr":
        return out.block("---", true);
      case "a":
        return link(node, out, c, depth, style);
      case "img":
        out.line += image(node, c);
        return;
      case "svg":
      case "canvas": {
        const title = tag === "svg" && node.querySelector("title");
        const label = clean(attr(node, "aria-label") || (title && title.textContent));
        if (label && !c.inLink) out.line += ` ![${label.slice(0, 300)}] `;
        return;
      }
      case "video":
      case "audio":
        out.line += ` [${tag}${clean(attr(node, "aria-label")) && ` "${clean(attr(node, "aria-label"))}"`}] `;
        return;
      case "math":
        // Not the source text kept beside a formula, which nobody sees.
        out.line += ` ${flat(node, c, depth, style)} `;
        return;
      case "iframe":
      case "frame": {
        const r = node.getBoundingClientRect();
        if (r.width <= 1 || r.height <= 1) return;
        const inner = innerDocument(node);
        const sub = writer();
        if (inner) inside(inner.body, sub, c, depth, styleOf(inner.body));
        const text = sub.join();
        if (text) return out.block(`[frame]\n${text}\n[end of frame]`, true);
        const url = address(node, attr(node, "src")).split(/[?#]/)[0];
        return url && !url.startsWith(location.origin + "/") ? out.block(`[frame of another site: ${url}]`, false) : undefined;
      }
      case "pre":
        if (out.flat) break;
        return codeBlock(node, out, c);
      case "code":
      case "kbd":
      case "samp":
      case "tt": {
        if (!out.flat && isBlock(style) && /^pre/.test(style.whiteSpace)) return codeBlock(node, out, c);
        const text = clean(codeText(node, c.b));
        if (text) out.line += spaced(node, inlineCode(text));
        return;
      }
      case "strong":
      case "b":
      case "em":
      case "i":
      case "del":
      case "s": {
        if (isBlock(style) || node.querySelector("p,div,ul,ol,table,pre")) break;
        const text = flat(node, c, depth, style);
        const mark = /^(strong|b)$/.test(tag) ? "**" : /^(em|i)$/.test(tag) ? "*" : "~~";
        if (text) out.line += spaced(node, mark + text + mark);
        return;
      }
      case "ul":
      case "ol":
      case "menu":
        if (out.flat) break;
        return list(node, out, c, depth, style);
      case "dt": {
        const text = flat(node, c, depth, style);
        return text ? out.block(`**${text}**`, false) : undefined;
      }
      case "summary": {
        const text = flat(node, c, depth, style);
        const box = node.parentElement;
        const closed = box && tagOf(box) === "details" && !box.open;
        return out.block(`**${text || "Details"}**${closed ? " (closed)" : ""}${refMark(node, c)}`, true);
      }
      case "blockquote": {
        if (out.flat) break;
        const sub = writer();
        inside(node, sub, c, depth, style);
        return out.block(sub.join().replace(/^/gm, "> ").replace(/^> $/gm, ">"), true);
      }
      case "table":
        if (out.flat || isLayout(node)) break;
        return markdownTable(node, out, c, depth);
      case "label": {
        const field = node.control;
        if (!field || c.naming) break;
        const own = styleOf(field);
        const nested = node.contains(field);
        // The field is named after the label. A styled checkbox hides the real one, so the label stands for it.
        if (nested || own.display === "none" || gone(field, own, new Set(), c.b)) out.line += ` ${control(field, c)} `;
        for (const a of node.querySelectorAll("a[href]")) walk(a, out, c, depth + 1, style);
        return;
      }
    }
    const block = isBlock(style);
    if (!block) {
      const apart = /^inline-/.test(style.display) ? " " : "";
      out.line += apart;
      inside(node, out, c, depth, style);
      out.line += apart;
      return;
    }
    const gap = /^(p|figure|section|article|fieldset)$/.test(tag);
    out.end();
    const first = out.blocks.length;
    inside(node, out, c, depth, style);
    out.end(gap);
    if (gap && out.blocks.length > first) {
      out.blocks[first].gap = true;
      out.blocks[out.blocks.length - 1].gap = true;
    }
  };

  // The element that holds the page's own content, or null.
  const mainPart = () => {
    const b = budget();
    // Sizes are asked for again while sorting.
    const sizes = new Map();
    const size = (el) => {
      if (!sizes.has(el)) sizes.set(el, late(b) ? 0 : clean(el.textContent).length);
      return sizes.get(el);
    };
    const seen = (selector, root = document) => [...root.querySelectorAll(selector)].slice(0, 200).filter((el) => visible(el) && size(el) > 0);
    const main = seen("main,[role=main]").sort((a, b) => size(b) - size(a))[0];
    const articles = seen("article", main || document);
    if (articles.length === 1 && (!main || size(articles[0]) * 2 >= size(main))) return articles[0];
    if (main) return main;
    // No landmark: the element whose own paragraphs hold the most text.
    const score = new Map();
    for (const p of [...document.querySelectorAll("p,pre,blockquote")].slice(0, 5000)) {
      if (late(b)) break;
      const length = size(p);
      if (length < 40 || !visible(p)) continue;
      const parent = p.parentElement;
      if (!parent) continue;
      score.set(parent, (score.get(parent) || 0) + length);
      if (parent.parentElement) score.set(parent.parentElement, (score.get(parent.parentElement) || 0) + length / 2);
    }
    return [...score].sort((a, b) => b[1] - a[1]).map(([el]) => el)[0] || null;
  };

  const render = (root, { main = false, links = "inline", refs = false } = {}) => {
    const c = { b: budget(), left: new Set(), numbers: new Map(), main, links, refs, inLink: false };
    const out = writer();
    walk(root, out, c, 0, null);
    return { text: out.join(), c };
  };
  // Where a part that starts at `from` ends: after a line when there is one, never inside a character.
  const partEnd = (text, from, max) => {
    if (text.length - from <= max) return text.length;
    const line = text.lastIndexOf("\n", from + max);
    if (line > from + max / 2) return line + 1;
    const end = from + max;
    return /[\ud800-\udbff]/.test(text[end - 1]) ? end - 1 : end;
  };

  // What `changes` compares with: the lines of the page at the last look.
  let look = null;
  const linesOf = (text) => text.split("\n").map((l) => l.trim()).filter(Boolean);

  const markdown = ({ target = null, main = false, links = "inline", refs = false, from = 0, max = 20000 } = {}) => {
    const root = target ? find(target) : (main && mainPart()) || document.body || document.documentElement;
    if (!root) return missing(target);
    const { text, c } = render(root, { main: main && !target, links, refs });
    if (!target && !main && links === "inline" && !refs) look = { lines: linesOf(text), url: location.href };
    const start = Math.min(Math.max(0, from), text.length);
    const end = partEnd(text, start, Math.max(1, max));
    let part = text.slice(start, end);
    if (links === "list") {
      const used = new Set([...part.matchAll(/\]\[(\d+)\]/g)].map((m) => Number(m[1])));
      const lines = [...c.numbers].filter(([, n]) => used.has(n)).map(([url, n]) => `[${n}]: ${url}`);
      if (lines.length) part = part.trimEnd() + "\n\n" + lines.join("\n");
    }
    return {
      ok: true,
      url: location.href,
      title: document.title,
      part: target ? "" : main ? (root === document.body ? "page (no main part found)" : "main") : "page",
      text: part,
      next: end < text.length ? end : null,
      total: text.length,
      cut: c.b.cut,
      left: [...c.left],
    };
  };

  const changes = (max = 100) => {
    const { text, c } = render(document.body || document.documentElement);
    const before = look;
    const now = { lines: linesOf(text), url: location.href };
    look = now;
    if (!before) return { ok: true, url: now.url, first: true, lines: now.lines.length };
    // ponytail: counts lines, so a line that only moved is no change. Use a real diff if order ever matters.
    const only = (a, b) => {
      const count = new Map();
      for (const line of b) count.set(line, (count.get(line) || 0) + 1);
      return a.filter((line) => {
        const left = count.get(line) || 0;
        if (left) count.set(line, left - 1);
        return !left;
      });
    };
    const short = (lines) => lines.slice(0, max).map((l) => (l.length > 300 ? l.slice(0, 300) + "…" : l));
    const added = only(now.lines, before.lines);
    const removed = only(before.lines, now.lines);
    const out = { ok: true, url: now.url, added: short(added), removed: short(removed) };
    if (before.url !== now.url) out.from = before.url;
    if (added.length > max || removed.length > max) out.more = `${added.length} added, ${removed.length} removed in all`;
    if (c.b.cut) out.cut = true;
    return out;
  };

  // ---- Find ----

  // Calls `each` with every stretch of text drawn as one block: its pieces, and the heading above it.
  const eachBlock = (root, each) => {
    const b = budget();
    const left = new Set();
    let pieces = [];
    let above = "";
    let inHeading = false;
    let stop = false;
    const flush = () => {
      if (pieces.length) stop = stop || each(pieces, above) === false;
      if (inHeading) above = clean(above + " " + pieces.map((p) => p.text).join("")).slice(0, 80);
      pieces = [];
    };
    const go = (node, depth) => {
      for (const kid of kids(node)) {
        if (stop || depth > MAX_DEPTH || spent(b)) return;
        if (typeOf(kid) === 3) {
          if (styleOf(kid.parentElement || kid.getRootNode().host).visibility === "visible") pieces.push({ el: kid.parentElement || kid.getRootNode().host, text: kid.data });
          continue;
        }
        if (typeOf(kid) !== 1) continue;
        const tag = tagOf(kid);
        if (tag === "br") pieces.push({ el: typeOf(node) === 1 ? node : kid, text: " " });
        if (SKIP.has(tag) || /^(br|select|textarea)$/.test(tag)) continue;
        const style = styleOf(kid);
        if (gone(kid, style, left, b)) continue;
        const named = /^(input|img)$/.test(tag) && clean(attr(kid, "aria-label") || attr(kid, "placeholder") || attr(kid, "alt"));
        const inner = /^i?frame$/.test(tag) && innerDocument(kid);
        const block = isBlock(style) || named || inner;
        if (block) flush();
        if (named) pieces.push({ el: kid, text: named });
        if (isConcealed(kid, style)) continue;
        const heading = /^h[1-6]$/.test(tag);
        if (heading) {
          above = "";
          inHeading = true;
        }
        go(inner ? inner.body : kid, depth + 1);
        if (block) flush();
        if (heading) inHeading = false;
      }
    };
    go(root, 0);
    flush();
    return b.cut;
  };
  const INTERACTIVE = "a[href],button,summary,label,[role=button],[role=link],[role=tab],[role=menuitem],[role=option]";
  const hits = (query, wanted) => {
    const want = clean(query).toLowerCase();
    const found = [];
    let total = 0;
    if (!want) return { found, total, cut: false };
    const cut = eachBlock(document.body || document.documentElement, (pieces, heading) => {
      let text = "";
      const starts = pieces.map((p) => {
        // White space collapses across the pieces, as on screen.
        let piece = p.text.replace(/\s+/g, " ");
        if (/(^| )$/.test(text)) piece = piece.replace(/^ /, "");
        const at = text.length;
        text += piece;
        return at;
      });
      const low = text.toLowerCase();
      for (let at = low.indexOf(want); at >= 0; at = low.indexOf(want, at + want.length)) {
        total++;
        if (found.length >= wanted) continue;
        let i = starts.length - 1;
        while (i > 0 && starts[i] > at) i--;
        const lo = Math.max(0, at - 80);
        const hi = Math.min(text.length, at + want.length + 80);
        found.push({ el: pieces[i].el, heading, text: (lo ? "…" : "") + text.slice(lo, hi).trim() + (hi < text.length ? "…" : "") });
      }
    });
    return { found, total, cut };
  };
  const findText = (query, max = 20) => {
    const { found, total, cut } = hits(query, max);
    const matches = found.map(({ el, heading, text }) => {
      const acts = el.closest(INTERACTIVE) || el;
      return {
        ref: refOf(acts),
        role: roleOf(acts),
        text,
        heading,
        href: tagOf(acts) === "a" ? address(acts, attr(acts, "href")) : "",
        offscreen: !onScreen(acts),
      };
    });
    return { ok: true, url: location.href, total, matches, cut };
  };
  const locate = (query) => (hits(query, 1).found[0] || {}).el || null;

  // ---- Extract ----

  const SECRET_NAME = /csrf|xsrf|token|nonce|secret|api[-_]?key|password/i;
  const extract = (kind, target, max = 200) => {
    const root = target ? find(target) : null;
    if (target && !root) return missing(target);
    const all = (selector) => {
      if (!root) return frames().docs.flatMap((doc) => [...doc.querySelectorAll(selector)]);
      return (root.matches(selector) ? [root] : []).concat([...root.querySelectorAll(selector)]);
    };
    const head = { ok: true, url: location.href, title: document.title };
    const c = { b: budget(), left: new Set(), numbers: new Map(), main: false, links: "none", refs: false, inLink: false };
    if (kind === "tables") {
      const tables = [];
      for (const table of all("table")) {
        if (tables.length >= 50 || spent(c.b)) break;
        if (isLayout(table) || !visible(table)) continue;
        const caption = table.caption ? plain(table.caption, c) : clean(attr(table, "aria-label"));
        const { rows, heads, width } = grid(table, c, 0, true);
        const body = rows.slice(heads);
        const names = Array.from({ length: width }, (_, i) => [...new Set(rows.slice(0, heads).map((r) => r[i]).filter(Boolean))].join(" / "));
        const keyed = names.every(Boolean) && new Set(names).size === width;
        const out = { caption: caption.slice(0, 200), total: body.length };
        if (!keyed && heads) out.columns = names;
        out.rows = body.slice(0, max).map((r) => (keyed ? Object.assign(Object.create(null), ...names.map((name, i) => ({ [name]: r[i] }))) : r));
        tables.push(out);
      }
      return { ...head, tables, cut: c.b.cut };
    }
    if (kind === "links") {
      const seen = new Map();
      for (const a of all("a[href]")) {
        if (late(c.b)) break;
        const url = address(a, attr(a, "href"));
        if (url && !seen.has(url) && visible(a)) seen.set(url, clean(plain(a, c) || attr(a, "aria-label")).slice(0, 200));
      }
      const links = [...seen].slice(0, max).map(([url, text]) => ({ text, url }));
      return { ...head, total: seen.size, links, cut: c.b.cut };
    }
    const meta = [];
    for (const el of document.querySelectorAll("meta[content]")) {
      if (late(c.b)) break;
      const name = attr(el, "name") || attr(el, "property") || attr(el, "itemprop");
      if (name && !SECRET_NAME.test(name) && meta.length < 100) meta.push({ name: name.slice(0, 100), content: attr(el, "content").slice(0, 500) });
    }
    const related = [...document.querySelectorAll("link[rel][href]")]
      .filter((el) => /^(canonical|alternate|next|prev|icon|manifest|author|license)$/i.test(attr(el, "rel")))
      .slice(0, 50)
      .map((el) => ({ rel: attr(el, "rel"), type: attr(el, "type") || attr(el, "hreflang"), url: address(el, attr(el, "href")) }));
    const data = [...document.querySelectorAll('script[type="application/ld+json"]')].slice(0, 20).map((el) => {
      if (late(c.b)) return { error: "not read: out of time" };
      if (el.textContent.length > 50000) return { error: "over 50000 characters" };
      try {
        return JSON.parse(el.textContent);
      } catch (error) {
        return { error: "invalid JSON-LD: " + String(error.message).slice(0, 200) };
      }
    });
    return { ...head, lang: document.documentElement.lang || "", meta, related, jsonLd: data, cut: c.b.cut };
  };

  // ---- Wait until stable ----

  let watching = null;
  // True when the page is loaded, no request runs and its text and elements stayed the same for `quiet` ms.
  // Attributes do not count, or an animation would never end.
  const stable = (quiet = 500) => {
    if (!watching || watching.url !== location.href) {
      if (watching) watching.observer.disconnect();
      const state = { url: location.href, at: Date.now(), docs: new WeakSet() };
      state.observer = new MutationObserver((records) => {
        const layer = document.getElementById("__cozzle_draw");
        if (records.some((r) => !(layer && layer.contains(r.target)) && r.target.id !== "__cozzle_draw")) state.at = Date.now();
      });
      watching = state;
    }
    for (const doc of frames().docs) {
      if (watching.docs.has(doc)) continue;
      watching.docs.add(doc);
      watching.at = Date.now();
      watching.observer.observe(doc, { childList: true, characterData: true, subtree: true });
    }
    if (!idle(quiet) || Date.now() - watching.at < quiet) return false;
    watching.observer.disconnect();
    watching = null;
    return true;
  };

  return { markdown, changes, findText, locate, extract, stable };
}
