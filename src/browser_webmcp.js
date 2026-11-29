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
  const changed = () => later(() => fire("toolchange"));

  // 명세의 "도구 스키마 직렬화": 객체만 받고 JSON 글로 적어 둔다(등록 뒤 페이지가 객체를 바꿔도 그대로).
  const schemaText = (schema) => {
    if (schema === undefined) return undefined;
    if (schema === null || typeof schema !== "object") throw new TypeError("schema must be an object");
    return stringify(schema);
  };
  const registerTool = async (tool, options = {}) => {
    if (!tool || typeof tool !== "object") throw new TypeError("registerTool needs a tool dictionary");
    if (typeof tool.execute !== "function") throw new TypeError("tool.execute must be a function");
    const name = String(tool.name ?? "");
    const description = String(tool.description ?? "");
    if (tools.has(name)) throw new Ex(`A tool named "${name}" is already registered`, "InvalidStateError");
    if (!NAME.test(name)) throw new Ex(`Invalid tool name "${name}"`, "InvalidStateError");
    if (!description) throw new Ex("Tool description must not be empty", "InvalidStateError");
    const inputSchema = schemaText(tool.inputSchema);
    const outputSchema = schemaText(tool.outputSchema);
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
      }),
      start: (name, inputText) => {
        const def = tools.get(String(name));
        if (!def) return { ok: false, error: `이 페이지에 "${name}" 도구가 없습니다. \`cozzle browser tools\`로 다시 보세요` };
        let input;
        try {
          input = parse(inputText);
        } catch (_) {}
        if (!input || typeof input !== "object") return { ok: false, error: "입력은 JSON 객체여야 합니다(invalid input)" };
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
