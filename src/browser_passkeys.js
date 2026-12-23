// 패스키(WebAuthn) 문지기. 모든 프레임에 페이지 스크립트보다 먼저 심는다.
// 패스키 요청 자체는 운영체제 웹뷰가 처리하고, 여기서는 들여보낼지만 정한다.
// - 서명된 릴리스가 아니면(엔타이틀먼트 없음) 바로 NotAllowedError로 거절하고 cozzle에 알린다.
//   그냥 두면 웹뷰가 오래 머뭇거리다 실패하거나 페이지가 이유를 모른다.
// - 에이전트(cozzle browser …)는 패스키 요청을 일으키거나 그 결과를 읽지 못한다.
//   사용자가 직접 누르거나 친 뒤에만 들여보내고, 에이전트가 스크립트를 돌린 문서는 끝까지 막는다.
(() => {
  const creds = navigator.credentials;
  // An element can have any of these names, and `window.name` finds it. Only an own, fixed function is the gate.
  const gate = Object.getOwnPropertyDescriptor(window, "__cozzleAgent");
  if (!creds || (gate && !gate.configurable && typeof gate.value === "function")) return;
  const AVAILABLE = "__COZZLE_PASSKEYS__" === "1";
  // 사용자가 누른 뒤 사이트가 서버에서 요청값을 받아 오는 시간까지 넉넉히 본다.
  const INPUT_WINDOW_MS = 10000;
  // 페이지가 바꿔치기하기 전에 쓸 함수를 붙잡아 둔다.
  const define = Object.defineProperty;
  const derive = Object.create;
  const toObject = Object;
  const apply = Reflect.apply;
  const stringify = JSON.stringify;
  const now = performance.now.bind(performance);
  const Ex = DOMException;
  const reject = Promise.reject.bind(Promise);
  const resolve = Promise.resolve.bind(Promise);
  // Not through `CredentialsContainer`: that name is not there yet when the Chromium helper runs this.
  const proto = Object.getPrototypeOf(creds);
  const realCreate = proto.create;
  const realGet = proto.get;

  let input = -Infinity;
  let acted = -Infinity;
  let scripted = false;
  let ipcPost;
  const notify = (reason) => {
    try {
      // The address is for Linux, where linked pages share a channel (browser_world_gtk.rs).
      if (ipcPost) ipcPost(stringify({ kind: "passkey", reason, href: location.href }));
    } catch (_) {}
  };
  // Also when an agent acted in a document of the same origin that this one is framed in or was opened by.
  const agentBlocked = () => {
    if (scripted || acted > input) return true;
    for (const other of [window.top, window.opener]) {
      try {
        if (other && other !== window && other.__cozzleAgentBlocked && other.__cozzleAgentBlocked()) return true;
      } catch (_) {}
    }
    return false;
  };
  const refuse = () => reject(new Ex("The operation either timed out or was not allowed.", "NotAllowedError"));

  const guard = (real) =>
    function (options) {
      if (toObject(options) !== options) return apply(real, this, arguments);
      // Each option is read once, and the engine gets what was read.
      const publicKey = options.publicKey;
      const mediation = options.mediation;
      const read = derive(options, { publicKey: { value: publicKey }, mediation: { value: mediation } });
      if (publicKey === undefined) return apply(real, this, [read]);
      // 다른 프레임의 함수를 빌려 이 문지기를 건너뛰지 못하게 한다.
      if (this !== creds) return refuse();
      const conditional = mediation === "conditional";
      if (!AVAILABLE) {
        // 자동 완성 요청은 페이지가 열릴 때마다 오므로 알리지 않는다.
        if (!conditional) notify("unsigned");
        return refuse();
      }
      if (agentBlocked()) {
        if (!conditional) notify("agent");
        return refuse();
      }
      // 자동 완성(conditional)은 사용자가 운영체제 목록에서 직접 골라야 진행되므로 입력을 따지지 않는다.
      if (!conditional && now() - input > INPUT_WINDOW_MS) return refuse();
      return apply(real, this, [read]);
    };
  // Before the notice and the input tracking: when one of those fails, requests are still refused.
  define(proto, "create", { value: guard(realCreate), writable: true, configurable: true });
  define(proto, "get", { value: guard(realGet), writable: true, configurable: true });

  // No secret: a page can fake this notice anyway, and it only shows the blocked-passkey bar.
  // macOS has a page world handler that accepts nothing else (browser_world.rs).
  try {
    const handlers = window.webkit && window.webkit.messageHandlers;
    const handler = handlers && handlers.cozzlePasskey;
    ipcPost = handler ? handler.postMessage.bind(handler) : window.ipc && window.ipc.postMessage.bind(window.ipc);
  } catch (_) {} // An element with that name: refuse without the notice.

  // Events that page scripts make (`isTrusted` is false) do not count as the user's input.
  for (const type of ["pointerdown", "keydown"]) {
    apply(EventTarget.prototype.addEventListener, window, [type, (e) => { if (e.isTrusted) input = now(); }, true]);
  }
  // The app calls this right before an agent's command. Fixed, so that a page cannot remove or change it. It only
  // blocks, so a page may call it.
  define(window, "__cozzleAgent", {
    value: (script) => {
      acted = now();
      if (script) scripted = true;
    },
  });
  define(window, "__cozzleAgentBlocked", { value: () => scripted || acted > input });

  // 서명되지 않은 빌드에서는 패스키가 없다고 답해 사이트가 패스키 단추·자동 완성을 내놓지 않게 한다.
  const PKC = window.PublicKeyCredential;
  if (!AVAILABLE && PKC) {
    for (const name of ["isUserVerifyingPlatformAuthenticatorAvailable", "isConditionalMediationAvailable"]) {
      if (typeof PKC[name] === "function") define(PKC, name, { value: () => resolve(false), writable: true, configurable: true });
    }
    if (typeof PKC.getClientCapabilities === "function") {
      define(PKC, "getClientCapabilities", { value: () => resolve({}), writable: true, configurable: true });
    }
  }
})();
