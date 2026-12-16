// WebMCP `document.modelContext`(W3C Web Machine Learning CG 초안, 2026-11-24판).
// 모든 프레임의 페이지 세계에 페이지 스크립트보다 먼저 심는다. 사이트가 이것을 보고 도구를 등록한다.
// 도구 함수는 페이지에 그대로 두고, cozzle 런타임(browser_runtime.js)이 `__cozzleTools`로 목록을 읽고 부른다.
// 여기에는 비밀값이 없다. 페이지가 `__cozzleTools`를 직접 불러도 자기 도구를 부르는 것뿐이고,
// 앱은 여기서 온 이름·설명·결과를 모두 믿지 않는 값으로 다룬다(src/webmcp.rs).
(() => {
  if (!window.isSecureContext || window.__cozzleTools) return;
  const define = Object.defineProperty;
  const stringify = JSON.stringify;
  const parse = JSON.parse;
  const Ex = DOMException;
  // 명세의 이름 규칙: 1~128자, ASCII 영숫자와 _ - .
  const NAME = /^[A-Za-z0-9_.-]{1,128}$/;
  // waitForToolsUntil 약속이 끝나지 않아도 이만큼 지나면 준비된 것으로 본다(명세는 구현이 정한다).
  const READY_MS = 10000;
  // 결과 글 최대 길이. 페이지가 큰 결과로 앱을 채우지 못하게 여기서 먼저 자른다.
  // 에이전트에게는 앱이 더 짧게 보이고 전체는 파일로 둔다(webmcp.rs의 MAX_FULL과 같다).
  const MAX_RESULT = 8 * 1024 * 1024;
  const MAX_TOOLS = 200;
  const tools = new Map();
  const waiting = new Set();
  const calls = new Map();
  const handles = new WeakMap();
  let nextCall = 1;

  const context = new EventTarget();
  const later = (fn) => Promise.resolve().then(fn);
  const fire = (type, toolName) => {
    const event = new Event(type);
    if (toolName !== undefined) define(event, "toolName", { value: toolName });
    context.dispatchEvent(event);
  };
  for (const type of ["toolchange", "toolactivated", "toolcancel"]) {
    let handler = null;
    context.addEventListener(type, (e) => {
      if (typeof handler === "function") handler.call(context, e);
    });
    define(context, "on" + type, {
      get: () => handler,
      set: (value) => {
        handler = typeof value === "function" ? value : null;
      },
      enumerable: true,
    });
  }
  // Tells the app that the list changed, so the address bar badge reads it again. It carries no data
  // and a page can fake it, which only makes the app read this page's own list once more.
  const handlers = window.webkit && window.webkit.messageHandlers;
  const handler = handlers && handlers.cozzlePasskey;
  const ipcPost = handler ? handler.postMessage.bind(handler) : window.ipc && window.ipc.postMessage.bind(window.ipc);
  // Tools of a frame from another origin are never listed, so such a frame (ads) stays silent.
  let listed = false;
  try {
    listed = !!window.top.document;
  } catch (_) {}
  const tellNow = () => {
    try {
      if (listed && ipcPost) ipcPost('{"kind":"tools"}');
    } catch (_) {}
  };
  let telling = false;
  const tell = () => {
    if (telling) return;
    telling = true;
    later(() => {
      telling = false;
      tellNow();
    });
  };
  const changed = () => {
    later(() => fire("toolchange"));
    tell();
  };

  // Schema problems the app shows as `warnings` (registerTool rejections here, form issues in
  // webmcp_form.rs). Capped and de-duplicated.
  const MAX_ISSUES = 50;
  const issues = [];
  const note = (issue) => {
    const key = stringify(issue);
    if (issues.length < MAX_ISSUES && !issues.some((i) => stringify(i) === key)) issues.push(issue);
  };
  // The spec's "serialize a tool schema": an object that serializes to a JSON object (or array),
  // kept as JSON text so later changes to the page's object do not matter.
  const schemaText = (schema, which) => {
    if (schema === undefined) return undefined;
    if (schema === null || typeof schema !== "object") throw new TypeError(`invalid ${which}: must be an object`);
    const text = stringify(schema);
    if (text === undefined) throw new TypeError(`invalid ${which}: toJSON() returns undefined`);
    const value = parse(text);
    if (value === null || typeof value !== "object") throw new TypeError(`invalid ${which}: does not serialize to a JSON object`);
    return text;
  };
  const registerTool = async (tool, options = {}) => {
    if (!tool || typeof tool !== "object") throw new TypeError("registerTool needs a tool dictionary");
    if (typeof tool.execute !== "function") throw new TypeError("tool.execute must be a function");
    const name = String(tool.name ?? "");
    const description = String(tool.description ?? "");
    if (tools.has(name)) throw new Ex(`A tool named "${name}" is already registered`, "InvalidStateError");
    if (!NAME.test(name)) throw new Ex(`Invalid tool name "${name}"`, "InvalidStateError");
    if (!description) throw new Ex("Tool description must not be empty", "InvalidStateError");
    let inputSchema, outputSchema;
    try {
      inputSchema = schemaText(tool.inputSchema, "input schema");
      outputSchema = schemaText(tool.outputSchema, "output schema");
    } catch (error) {
      let message;
      try {
        message = String(error && error.message !== undefined ? error.message : error);
      } catch (_) {
        message = "invalid schema";
      }
      note({ severity: "error", code: "invalid-schema", tool: name, message: message.slice(0, 300) });
      throw error;
    }
    // 스키마 직렬화(toJSON)가 같은 이름을 먼저 등록했을 수 있다.
    if (tools.has(name)) throw new Ex(`A tool named "${name}" is already registered`, "InvalidStateError");
    const signal = options && options.signal;
    if (signal && signal.aborted) throw signal.reason;
    const a = tool.annotations;
    const def = {
      name,
      title: tool.title === undefined ? "" : String(tool.title),
      description,
      inputSchema,
      outputSchema,
      annotations: a
        ? {
            readOnlyHint: !!a.readOnlyHint,
            untrustedContentHint: !!a.untrustedContentHint,
            consequentialHint: !!a.consequentialHint,
            debugging: !!a.debugging,
          }
        : null,
      execute: tool.execute,
    };
    tools.set(name, def);
    if (signal) {
      signal.addEventListener(
        "abort",
        () => {
          if (tools.get(name) !== def) return;
          tools.delete(name);
          changed();
        },
        { once: true }
      );
    }
    changed();
  };
  // 도구를 돌린다. 결과는 명세처럼 JSON 글로 바꾼다. 끝나면 `done(글, 오류)`를 부른다.
  const run = (def, input, done) => {
    const controller = new AbortController();
    const call = { def, controller, needsUser: false, asked: false, done };
    // 두 번째 인자는 명세의 {signal}에, 예전 초안의 client.requestUserInteraction(콜백)을 더한 것이다.
    const options = {
      signal: controller.signal,
      requestUserInteraction: async (callback) => {
        call.needsUser = true;
        call.asked = true;
        try {
          return typeof callback === "function" ? await callback() : undefined;
        } finally {
          call.needsUser = false;
        }
      },
    };
    let promise;
    try {
      promise = Promise.resolve(def.execute.call(undefined, input, options));
    } catch (error) {
      promise = Promise.reject(error);
    }
    promise.then(
      (value) => {
        if (call.cancelled) return;
        let text;
        try {
          // 아무것도 돌려주지 않은 도구는 null로 본다.
          text = value === undefined ? "null" : stringify(value);
        } catch (_) {}
        if (text === undefined) done(null, "결과를 JSON으로 바꿀 수 없습니다(unserializable result)");
        else done(text, null);
      },
      (reason) => {
        if (call.cancelled) return;
        let message;
        try {
          message = String(reason && reason.message !== undefined ? reason.message : reason);
        } catch (_) {
          message = "(알 수 없는 오류)";
        }
        done(null, message.slice(0, 2000) || "도구가 거절했습니다(tool rejected)");
      }
    );
    fire("toolactivated", def.name);
    return call;
  };


  // Declarative tools: `<form toolname tooldescription>`. Here only the facts the schema needs are
  // collected; the app derives the schema and the issues (webmcp_form.rs) and checks the input.
  const MAX_FORMS = 50;
  const MAX_CONTROLS = 200;
  const MAX_PROBLEMS = 5;
  // Total JSON size of the forms sent to the app; later forms are dropped past it.
  const MAX_FORMS_BYTES = 256 * 1024;
  const LABELABLE = "button,input,meter,output,progress,select,textarea";
  const createElement = Document.prototype.createElement;
  const setter = (proto, key) => Object.getOwnPropertyDescriptor(proto, key).set;
  const setInputValue = setter(HTMLInputElement.prototype, "value");
  const setTextValue = setter(HTMLTextAreaElement.prototype, "value");
  const setSelectValue = setter(HTMLSelectElement.prototype, "value");
  const setChecked = setter(HTMLInputElement.prototype, "checked");
  const setSelected = setter(HTMLOptionElement.prototype, "selected");
  const requestSubmit = HTMLFormElement.prototype.requestSubmit;
  const checkValidity = HTMLFormElement.prototype.checkValidity;
  let patternFlags = "v";
  try {
    new RegExp("", "v");
  } catch (_) {
    patternFlags = "u";
  }
  const clip = (value, max = 2000) => (value === null || value === undefined ? null : String(value).slice(0, max));
  const describe = (el) => {
    const attr = ["name", "toolname"].find((a) => el.getAttribute(a));
    const which = el.id ? "#" + el.id : attr ? `[${attr}="${el.getAttribute(attr)}"]` : "";
    return clip(el.localName + which, 200);
  };
  const labelText = (el) => {
    const parts = [...(el.labels || [])].map((label) => {
      const copy = label.cloneNode(true);
      for (const inner of copy.querySelectorAll(LABELABLE)) inner.remove();
      return copy.textContent.trim();
    });
    return parts.join("; ") || null;
  };
  // Controls that can be parameters: enabled, not read-only, not custom elements.
  const formControls = (form) =>
    [...form.elements].filter(
      (el) => el.localName !== "object" && !el.localName.includes("-") && !el.matches(":disabled") && !el.hasAttribute("readonly")
    );
  const isSubmit = (el) => (el.localName === "button" || el.localName === "input") && (el.type === "submit" || el.type === "image");
  const declared = (form) => form.hasAttribute("toolname") || form.hasAttribute("tooldescription");
  const collectForm = (form) => {
    const fieldsets = [];
    const fieldsetIndex = new Map();
    const controls = formControls(form)
      .slice(0, MAX_CONTROLS)
      .map((el) => {
        const chain = [];
        for (let node = el.parentElement; node && node !== form; node = node.parentElement) {
          if (node.localName !== "fieldset") continue;
          if (!fieldsetIndex.has(node)) {
            fieldsetIndex.set(node, fieldsets.length);
            fieldsets.push(clip(node.getAttribute("toolparamdescription")));
          }
          chain.push(fieldsetIndex.get(node));
        }
        const pattern = el.localName === "input" ? el.getAttribute("pattern") : null;
        let patternError = null;
        if (pattern !== null) {
          try {
            new RegExp(pattern, patternFlags);
          } catch (error) {
            patternError = clip(error.message, 300);
          }
        }
        return {
          tag: el.localName,
          type: clip(el.type, 40),
          name: clip((el.getAttribute("name") || "").trim(), 200),
          required: el.required === true,
          multiple: el.multiple === true,
          paramDescription: clip(el.getAttribute("toolparamdescription")),
          label: clip(labelText(el)),
          ariaDescription: clip(el.getAttribute("aria-description")),
          pattern: clip(pattern),
          patternError,
          min: clip(el.getAttribute("min"), 100),
          max: clip(el.getAttribute("max"), 100),
          step: clip(el.getAttribute("step"), 100),
          value: clip(el.getAttribute("value"), 200),
          options:
            el.localName === "select"
              ? [...el.options].slice(0, 200).map((o) => ({ value: clip(o.value, 200), text: clip(o.textContent, 200) }))
              : undefined,
          fieldsets: chain,
          element: describe(el),
        };
      });
    return {
      name: clip(form.getAttribute("toolname"), 200),
      description: clip(form.getAttribute("tooldescription"), 4000),
      title: clip(form.getAttribute("tooltitle"), 400),
      autosubmit: form.hasAttribute("toolautosubmit"),
      element: describe(form),
      controls,
      fieldsets,
    };
  };
  const collectForms = () => {
    const out = [];
    let bytes = 0;
    for (const form of [...document.querySelectorAll("form")].filter(declared).slice(0, MAX_FORMS)) {
      const facts = collectForm(form);
      bytes += stringify(facts).length;
      if (bytes > MAX_FORMS_BYTES) break;
      out.push(facts);
    }
    return out;
  };
  // Form tools come and go with the DOM and fire no event. One check per burst of changes compares
  // only the form attributes, so an ordinary page costs one selector query.
  const FORM_CHECK_MS = 200;
  const FORM_ATTRS = ["toolname", "tooldescription", "tooltitle"];
  let formTools = "[]";
  let formTimer = 0;
  const checkForms = () => {
    formTimer = 0;
    const forms = [...document.querySelectorAll("form[toolname]")].slice(0, MAX_FORMS);
    const now = stringify(forms.map((form) => FORM_ATTRS.map((a) => clip(form.getAttribute(a), 400))));
    if (now === formTools) return;
    formTools = now;
    tell();
  };
  if (listed) {
    new MutationObserver(() => {
      if (!formTimer) formTimer = setTimeout(checkForms, FORM_CHECK_MS);
    }).observe(document, { childList: true, subtree: true, attributes: true, attributeFilter: FORM_ATTRS });
    // A page back from the history cache runs no script again, and a removed frame takes its tools along.
    window.addEventListener("pageshow", (e) => {
      if (e.persisted) tellNow();
    });
    window.addEventListener("pagehide", () => {
      if (window.top !== window && (tools.size || formTools !== "[]")) tellNow();
    });
  }
  const formNamed = (name) =>
    [...document.querySelectorAll("form")].find((f) => f.getAttribute("toolname") === name && f.hasAttribute("tooldescription"));

  // How the browser reads an input value: strings, numbers and booleans as text.
  const asText = (value) => {
    if (typeof value === "string") return value;
    if (typeof value === "number" && Number.isFinite(value)) return String(value);
    if (typeof value === "boolean") return String(value);
    return null;
  };
  const asBool = (value) => {
    if (typeof value === "boolean") return value;
    if (Number.isInteger(value)) return value !== 0;
    if (typeof value === "string") {
      const lower = value.toLowerCase();
      if (lower === "true" || value === "1") return true;
      if (lower === "false" || value === "0") return false;
    }
    return null;
  };
  // An input keeps a value only when it is valid for its type (a date input drops "tomorrow").
  const keeps = (type, text) => {
    const probe = createElement.call(document, "input");
    probe.type = type;
    setInputValue.call(probe, text);
    return probe.value !== "";
  };
  const notify = (el) => {
    el.dispatchEvent(new Event("input", { bubbles: true, composed: true }));
    el.dispatchEvent(new Event("change", { bubbles: true }));
  };
  const TEXT_TYPES = new Set(["text", "email", "search", "tel", "url", "password", "date", "datetime-local", "month", "week", "time", "color"]);
  // A list of distinct values, each one of `allowed`; null otherwise.
  const pickFrom = (allowed, value) => {
    if (!Array.isArray(value)) return null;
    const picked = new Set();
    for (const item of value) {
      const text = asText(item);
      if (text === null || !allowed.includes(text) || picked.has(text)) return null;
      picked.add(text);
    }
    return picked;
  };
  // A function that fills one parameter's controls with `value`, or null when the value does not fit.
  const filler = (group, value) => {
    const all = (type) => group.every((el) => el.localName === "input" && el.type === type);
    const first = group[0];
    if (all("checkbox") && group.length === 1) {
      const on = asBool(value);
      return on === null ? null : () => (setChecked.call(first, on), notify(first));
    }
    if (all("checkbox")) {
      const picked = pickFrom(group.map((el) => el.value), value);
      return picked && (() => group.forEach((el) => (setChecked.call(el, picked.has(el.value)), notify(el))));
    }
    if (all("radio")) {
      const text = asText(value);
      const match = group.filter((el) => el.value === text);
      return text === null || !match.length ? null : () => match.forEach((el) => (setChecked.call(el, true), notify(el)));
    }
    if (group.length !== 1) return null;
    if (first.localName === "select") {
      const values = [...first.options].map((o) => o.value);
      if (first.multiple) {
        const picked = pickFrom(values, value);
        return picked && (() => ([...first.options].forEach((o) => setSelected.call(o, picked.has(o.value))), notify(first)));
      }
      const text = asText(value);
      return text === null || !values.includes(text) ? null : () => (setSelectValue.call(first, text), notify(first));
    }
    const text = asText(value);
    if (text === null) return null;
    if (first.localName === "textarea") return () => (setTextValue.call(first, text), notify(first));
    if (first.localName !== "input") return null;
    const type = first.type;
    const isText = TEXT_TYPES.has(type) || (type === "hidden" && !!first.getAttribute("toolparamdescription"));
    const isNumber = type === "number" || type === "range";
    const fits = isText ? text === "" || keeps(type, text) : isNumber && text !== "" && keeps(type, text);
    return fits ? () => (setInputValue.call(first, text), notify(first)) : null;
  };
  const failed = (error) => ({ ok: false, error });
  const finished = (state) => ({ ok: true, finished: state });
  // Fills the form like the browser does. Without `toolautosubmit` it focuses the submit button and
  // leaves the submit to the user; with it, it submits and, when the page answers through
  // `SubmitEvent.respondWith()`, waits for that answer as the result.
  const startForm = (form, name, input) => {
    const controls = formControls(form);
    const autosubmit = form.hasAttribute("toolautosubmit");
    const submitter = controls.find(isSubmit) || null;
    if (!submitter && !autosubmit) return failed("No submit button was found, but for a form without `toolautosubmit`, there must be a submit button");
    const groups = new Map();
    for (const el of controls) {
      const key = (el.getAttribute("name") || "").trim();
      if (!groups.has(key)) groups.set(key, []);
      groups.get(key).push(el);
    }
    // Check every value before changing anything, so a bad one leaves the form as it was.
    const fills = [];
    for (const [key, value] of Object.entries(input)) {
      const group = groups.get(key);
      if (!group) return failed(`Input contains a parameter "${key}" but there is no such parameter for the tool`);
      const fill = filler(group, value);
      const text = asText(value);
      if (!fill) return failed(text === null ? `Invalid value for parameter ${key}` : `Invalid value "${text}" for parameter ${key}`);
      fills.push(fill);
    }
    for (const fill of fills) fill();
    fire("toolactivated", name);
    if (!autosubmit) {
      submitter.focus();
      return finished({ state: "done", result: "null", form: { submitted: false } });
    }
    const validate = !form.noValidate && !(submitter && submitter.formNoValidate);
    if (validate && !checkValidity.call(form)) {
      // Names and messages are page text: report them as a tool error, which the app marks as
      // untrusted, and keep them short.
      const problems = [...form.elements]
        .filter((el) => el.willValidate && !el.checkValidity())
        .slice(0, MAX_PROBLEMS)
        .map((el) => `${clip((el.getAttribute("name") || "").trim(), 100)}: ${clip(el.validationMessage, 200)}. `);
      return finished({ state: "error", error: clip("Form validation failed: " + problems.join(""), 1000) });
    }
    let event = null;
    let response = null;
    const mark = (e) => {
      if (e.target !== form || event) return;
      event = e;
      define(e, "agentInvoked", { value: true });
      define(e, "respondWith", {
        value: (promise) => {
          if (!e.defaultPrevented) throw new Ex("Call preventDefault() before respondWith()", "InvalidStateError");
          response = Promise.resolve(promise);
        },
      });
    };
    window.addEventListener("submit", mark, true);
    try {
      requestSubmit.call(form, submitter || undefined);
    } finally {
      window.removeEventListener("submit", mark, true);
    }
    if (!event) return failed("The form was not submitted");
    if (!event.defaultPrevented) return finished({ state: "done", result: "null", form: { submitted: true } });
    if (!response) return failed("The site has a programming error: it called preventDefault() on the 'submit' event, without also calling respondWith() with the tool result");
    const id = nextCall++;
    const call = { def: { name }, controller: new AbortController(), needsUser: false, asked: false };
    calls.set(id, call);
    const end = (state) => {
      if (calls.get(id) === call) call.finished = { ...state, form: { submitted: true } };
    };
    response.then(
      (value) => {
        let text;
        try {
          // Objects go back as JSON, anything else as its text (JSON string).
          text = value !== null && typeof value === "object" ? stringify(value) : stringify(String(value));
        } catch (_) {}
        if (text === undefined) return end({ state: "error", error: "respondWith promise resolved with a value that could not be serialized" });
        end({ state: "done", result: text.length > MAX_RESULT ? text.slice(0, MAX_RESULT) : text, truncated: text.length > MAX_RESULT });
      },
      () => end({ state: "error", error: "respondWith promise was rejected" })
    );
    return { ok: true, call: id };
  };

  context.registerTool = registerTool;
  context.waitForToolsUntil = (promise) => {
    const settle = () => waiting.delete(promise);
    waiting.add(promise);
    Promise.resolve(promise).then(settle, settle);
    setTimeout(settle, READY_MS);
  };
  // 페이지 안의 에이전트용. 이 문서에 등록된 도구만 돌려준다(다른 프레임 도구는 찾지 않는다).
  context.getTools = async () =>
    [...tools.values()].map((def) => {
      const tool = Object.freeze({
        name: def.name,
        title: def.title,
        description: def.description,
        inputSchema: def.inputSchema === undefined ? null : parse(def.inputSchema),
        outputSchema: def.outputSchema === undefined ? null : parse(def.outputSchema),
        annotations: def.annotations && { ...def.annotations },
        origin: window.origin,
        source: window,
      });
      handles.set(tool, def);
      return tool;
    });
  context.executeTool = (tool, input = {}, options = {}) =>
    new Promise((resolve, reject) => {
      const def = handles.get(tool);
      if (!def || tools.get(def.name) !== def) return reject(new Ex("Tool not found", "NotFoundError"));
      let copy;
      try {
        copy = parse(stringify(input));
      } catch (_) {
        return reject(new Ex("Invalid input", "DataError"));
      }
      if (!copy || typeof copy !== "object") return reject(new Ex("Invalid input", "DataError"));
      const call = run(def, copy, (text, error) => (error === null ? resolve(text) : reject(new Ex(error, "OperationError"))));
      const signal = options && options.signal;
      if (signal) {
        signal.addEventListener("abort", () => {
          call.cancelled = true;
          call.controller.abort();
          fire("toolcancel", def.name);
          reject(signal.reason);
        }, { once: true });
      }
    });
  // 예전 초안(navigator.modelContext) 이름. 지금 명세에는 없지만 그 초안으로 만든 사이트도 도구를 보이게 둔다.
  context.provideContext = (dict = {}) => {
    tools.clear();
    for (const tool of (dict && dict.tools) || []) {
      // 이름 규칙 위반은 예전 초안처럼 곧바로 던진다.
      if (!tool || !NAME.test(String(tool.name ?? ""))) throw new Ex("Invalid tool name", "InvalidStateError");
      registerTool(tool).catch(() => {});
    }
    changed();
  };
  context.clearContext = () => {
    tools.clear();
    changed();
  };
  context.unregisterTool = (name) => {
    if (tools.delete(String(name))) changed();
  };

  define(Document.prototype, "modelContext", {
    get() {
      return this === document ? context : undefined;
    },
    enumerable: true,
    configurable: true,
  });
  if (window.Navigator) {
    define(Navigator.prototype, "modelContext", { get: () => context, enumerable: true, configurable: true });
  }

  // cozzle 런타임이 부르는 곳. 바꾸거나 지우지 못하게 고정한다.
  define(window, "__cozzleTools", {
    value: Object.freeze({
      list: () => ({
        ready: waiting.size === 0,
        // 앱으로 넘기는 크기를 줄이려고 먼저 자른다. 앱(webmcp.rs)이 더 짧게 다시 자르고,
        // 스키마가 16 KB를 넘으면 잘린 글을 스키마로 쓰지 않는다.
        tools: [...tools.values()].slice(0, MAX_TOOLS).map((def) => ({
          name: def.name,
          title: def.title.slice(0, 400),
          description: def.description.slice(0, 4000),
          inputSchema: def.inputSchema === undefined ? null : def.inputSchema.slice(0, 16 * 1024 + 1),
          annotations: def.annotations,
        })),
        forms: collectForms(),
        issues: issues.slice(),
      }),
      start: (name, inputText) => {
        const def = tools.get(String(name));
        const form = def ? null : formNamed(String(name));
        if (!def && !form) return { ok: false, error: `이 페이지에 "${name}" 도구가 없습니다. \`cozzle browser tools\`로 다시 보세요` };
        let input;
        try {
          input = parse(inputText);
        } catch (_) {}
        if (!input || typeof input !== "object" || Array.isArray(input)) return { ok: false, error: "입력은 JSON 객체여야 합니다(invalid input)" };
        if (form) return startForm(form, String(name), input);
        const id = nextCall++;
        const call = run(def, input, (text, error) => {
          const entry = calls.get(id);
          if (!entry) return;
          entry.finished =
            error === null
              ? { state: "done", result: text.length > MAX_RESULT ? text.slice(0, MAX_RESULT) : text, truncated: text.length > MAX_RESULT }
              : { state: "error", error };
        });
        calls.set(id, call);
        return { ok: true, call: id };
      },
      poll: (id) => {
        const call = calls.get(id);
        if (!call) return { state: "gone" };
        if (!call.finished) return { state: "running", needsUser: call.needsUser, asked: call.asked };
        calls.delete(id);
        return { ...call.finished, asked: call.asked };
      },
      cancel: (id) => {
        const call = calls.get(id);
        if (!call) return false;
        calls.delete(id);
        call.cancelled = true;
        call.controller.abort();
        fire("toolcancel", call.def.name);
        return true;
      },
    }),
  });
})();
