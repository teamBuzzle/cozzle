// 저장한 로그인 정보를 페이지 폼에 채운다. 앱이 페이지와 떨어진 별도 스크립트 세계(WKContentWorld)에서
// 맨 위 문서에만 돌린다. 이 세계의 함수·프로토타입은 페이지 스크립트나 에이전트의 `browser eval`이
// 보거나 바꿔치기할 수 없다(DOM만 함께 본다). 결과에는 비밀값을 넣지 않는다.
// ARGS: { origin, mode: "login"|"otp", username, password, code, submit }
((a) => {
  // 이 세계의 전역은 문서마다 새로 생긴다. __cozzleScripted는 에이전트가 이 문서에 eval을 돌렸다는 표시,
  // __cozzleFilled는 이 문서에 로그인 정보를 채웠다는 표시다(앱이 이것으로 eval·html 등을 막는다).
  const done = (value) => {
    if (value.ok) window.__cozzleFilled = true;
    return JSON.stringify(value);
  };
  if (window.top !== window || location.origin !== a.origin)
    return done({ ok: false, error: "페이지가 다른 사이트로 바뀌어 채우지 않았습니다" });
  if (a.mode !== "probe" && window.__cozzleScripted)
    return done({ ok: false, error: "에이전트가 `browser eval`로 손댄 페이지라 로그인 정보를 채우지 않았습니다. `cozzle browser reload`로 다시 연 뒤, 그 페이지에 eval·html을 돌리기 전에 `cozzle browser login`을 먼저 부르세요" });
  // Code of a user script, or of an extension that went after this document began, may still run here.
  const epoch = window.__cozzleEpoch;
  if (a.mode !== "probe" && (window.__cozzleInjected || (typeof epoch === "number" ? epoch : 0) < a.gone))
    return done({ ok: false, error: a.reload });
  const visible = (el) => {
    const r = el.getBoundingClientRect();
    const s = getComputedStyle(el);
    return (r.width > 0 || r.height > 0) && s.visibility !== "hidden" && s.display !== "none";
  };
  const name = (el) => [el.name, el.id, el.getAttribute("aria-label"), el.placeholder, el.labels && el.labels[0] && el.labels[0].innerText].join(" ");
  // 이 세계의 원래 setter로 값을 넣고 input·change를 알린다. 페이지 프레임워크도 바뀐 값을 알아챈다.
  const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value").set;
  const put = (el, value) => {
    el.focus();
    setter.call(el, value);
    el.dispatchEvent(new Event("input", { bubbles: true }));
    el.dispatchEvent(new Event("change", { bubbles: true }));
  };
  const submit = (el) => {
    const form = el.form;
    if (!form) {
      for (const type of ["keydown", "keyup"]) el.dispatchEvent(new KeyboardEvent(type, { key: "Enter", code: "Enter", keyCode: 13, bubbles: true }));
      return "enter";
    }
    const button = form.querySelector("button[type=submit],input[type=submit],button:not([type])");
    if (button) button.click();
    else if (form.requestSubmit) form.requestSubmit();
    else form.submit();
    return "submit";
  };
  const inputs = [...document.querySelectorAll("input")].filter((i) => visible(i) && !i.disabled && !i.readOnly);
  const fields = inputs.filter((i) => /^(text|tel|number|password|)$/.test(i.type));
  const single =
    fields.find((i) => i.autocomplete === "one-time-code") ||
    fields.find((i) => /otp|totp|2fa|mfa|one.?time|verification|auth.?code|security.?code|인증/i.test(name(i)) && i.maxLength !== 1);
  const boxes = fields.filter((i) => i.maxLength === 1);
  const password = inputs.find((i) => i.type === "password" && !/new-password/.test(i.autocomplete) && i.autocomplete !== "one-time-code");
  // 여러 단계 로그인이 다음 화면을 기다릴 때 칸이 있는지만 본다. 값은 읽지 않고 채움 표시도 남기지 않는다.
  if (a.mode === "probe") return JSON.stringify({ ok: true, password: !!password, otp: !!single || boxes.length >= 4 });
  if (a.mode === "otp") {
    let last;
    if (single) {
      put(single, a.code);
      last = single;
    } else if (boxes.length >= a.code.length) {
      boxes.slice(0, a.code.length).forEach((box, i) => put(box, a.code[i]));
      last = boxes[a.code.length - 1];
    } else return done({ ok: false, error: "2단계 인증 코드 칸을 찾지 못했습니다. 코드 입력 화면인지 snapshot으로 확인하세요" });
    const out = { ok: true, filled: single ? "single" : "boxes" };
    if (a.submit) out.submitted = submit(last);
    return done(out);
  }
  if (a.mode === "password") {
    if (!password) return done({ ok: false, error: "다음 화면에서 비밀번호 칸을 찾지 못했습니다. snapshot으로 화면을 확인하세요" });
    put(password, a.password);
    const out = { ok: true, filled: ["password"] };
    if (a.submit) out.submitted = submit(password);
    return done(out);
  }
  const userish = (i) => /^(text|email|tel)$/.test(i.type);
  const scope = password && password.form ? inputs.filter((i) => i.form === password.form) : inputs;
  const before = password ? scope.filter((i) => i.compareDocumentPosition(password) & Node.DOCUMENT_POSITION_FOLLOWING) : scope;
  const user =
    scope.find((i) => userish(i) && /username|email/.test(i.autocomplete)) ||
    before.filter(userish).filter((i) => /user|login|email|mail|id|account|아이디|이메일/i.test(name(i))).pop() ||
    before.filter(userish).pop();
  if (!user && !password) return done({ ok: false, error: "이 페이지에서 아이디·비밀번호 칸을 찾지 못했습니다. 로그인 단추를 눌러 폼을 연 뒤 다시 하세요" });
  const out = { ok: true, filled: [] };
  if (user) {
    put(user, a.username);
    out.filled.push("username");
  }
  if (password) {
    put(password, a.password);
    out.filled.push("password");
  } else out.next = true;
  if (a.submit) out.submitted = submit(password || user);
  return done(out);
})(__ARGS__)
