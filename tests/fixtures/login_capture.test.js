// Form shapes for src/login_capture.js, run by the unit test `captures_the_login_of_each_form_shape`:
//   node tests/fixtures/login_capture.test.js src/login_capture.js
// A small stand-in for the page: only what the script touches.
const vm = require("vm");
const assert = require("assert");
const source = require("fs").readFileSync(process.argv[2], "utf8");

class Element {
  constructor(o = {}) {
    Object.assign(this, { attributes: {}, shown: true, isConnected: true, form: null, box: null, innerText: "" }, o);
  }
  getAttribute(name) {
    return this.attributes[name] ?? null;
  }
  getBoundingClientRect() {
    return this.shown ? { width: 100, height: 20 } : { width: 0, height: 0 };
  }
  // Buttons only: the selector list of the script, or the box the button is in.
  closest(selector) {
    if (selector === "form") return this.form;
    if (selector.startsWith("form,")) return this.form || this.box;
    return this.isButton ? this : null;
  }
}
class HTMLInputElement extends Element {
  constructor(o) {
    super({ type: "text", name: "", id: "", placeholder: "", autocomplete: "", inputMode: "", maxLength: -1, value: "", ...o });
  }
  compareDocumentPosition(other) {
    return this.order < other.order ? 4 : 2;
  }
}

/** A page with `fields`; `v` is what the user types, `value` what is already there. */
function page(fields, { agent = false, protocol = "https:", hasForm = true } = {}) {
  const listeners = {};
  const sent = [];
  const errors = [];
  let observer = null;
  let tick = null;
  let now = 0;
  const form = hasForm ? { contains: (i) => i.form === form } : null;
  const make = (f, order) => Object.assign(new HTMLInputElement(f), { order, form: "form" in f ? f.form : form });
  const inputs = fields.map(make);
  const window = { webkit: { messageHandlers: { cozzleLogin: { postMessage: (m) => sent.push(JSON.parse(m)) } } } };
  Object.assign(window, {
    window,
    top: window,
    addEventListener: (type, f) => (listeners[type] = f),
    location: { protocol },
    Element,
    HTMLInputElement,
    Node: { DOCUMENT_POSITION_FOLLOWING: 4 },
    getComputedStyle: () => ({ visibility: "visible", display: "block" }),
    setInterval: (f) => ((tick = f), 1),
    clearInterval: () => (tick = null),
    performance: { now: () => now },
    MutationObserver: class {
      constructor(f) {
        observer = f;
      }
      observe() {}
    },
    document: {
      getElementsByTagName: () => inputs.filter((i) => i.isConnected),
      addEventListener: (type, f) => (listeners[type] = f),
      querySelectorAll: (s) => (s === "input" ? inputs.filter((i) => i.isConnected) : errors),
    },
  });
  if (agent) window.__cozzleAgent = true;
  vm.runInContext(source, vm.createContext(window));
  const fire = (type, target, more) => listeners[type]?.({ isTrusted: true, target, ...more });
  const self = {
    window,
    inputs,
    errors,
    sent,
    type(i, value, isTrusted = true) {
      inputs[i].value = value;
      fire("input", inputs[i], { isTrusted });
    },
    load: () => fire("DOMContentLoaded"),
    leave: () => fire("pagehide"),
    submit: (isTrusted = true) => fire("submit", form, { isTrusted }),
    click: (innerText, more) => fire("click", new Element({ isButton: true, innerText, form, ...more })),
    add(f) {
      inputs.push(make(f, inputs.length));
      observer([{ type: "childList", addedNodes: [inputs.at(-1)] }]);
    },
    // "Show password" and back.
    toggle(i, type) {
      const oldValue = inputs[i].type;
      inputs[i].type = type;
      observer([{ type: "attributes", target: inputs[i], oldValue }]);
    },
    wait: (polls) => {
      for (let n = 0; n < polls; n++) (now += 500), tick?.();
    },
    kinds: () => sent.map((m) => m.kind).join(),
  };
  fields.forEach((f, i) => f.v !== undefined && self.type(i, f.v));
  return self;
}

const submitted = (fields, options) => {
  const p = page(fields, options);
  p.submit();
  return p.sent.at(-1);
};
const pw = (v, o) => ({ type: "password", v, ...o });
const text = (name, v, o) => ({ name, v, ...o });

// [shape, fields, account, password, flags]
const NEW = { isNew: true, isChange: false, bare: false };
const OLD = { isNew: false, isChange: false, bare: false };
const CHANGE = { isNew: true, isChange: true, bare: true };
const RESET = { isNew: true, isChange: false, bare: true };
const offered = [
  ["sign-in", [text("email", "a@b.c", { type: "email" }), pw("p")], "a@b.c", "p", OLD],
  ["sign-in with an unnamed field", [text("field1", "me"), pw("p")], "me", "p", OLD],
  ["sign-in by phone number", [text("phone", "010", { type: "tel" }), pw("p")], "010", "p", OLD],
  ["sign-up with a confirmation", [text("email", "a@b.c"), pw("p", { name: "password" }), pw("p", { name: "password2" })], "a@b.c", "p", NEW],
  ["sign-up with one field", [text("email", "a@b.c"), pw("p", { autocomplete: "new-password" })], "a@b.c", "p", NEW],
  ["id wins over email", [text("email", "a@b.c"), text("userId", "me"), pw("p"), pw("p")], "me", "p", NEW],
  ["email after the password", [text("firstName", "Al"), pw("p"), pw("p"), text("email", "a@b.c")], "a@b.c", "p", NEW],
  ["email address is no postal address", [text("x", "a@b.c", { placeholder: "Email address" }), text("address", "Road 1"), pw("p"), pw("p")], "a@b.c", "p", NEW],
  ["marked username", [text("a", "me", { autocomplete: "username" }), text("email", "a@b.c"), pw("p"), pw("p")], "me", "p", NEW],
  [
    "Korean sign-up",
    [
      text("mb_id", "hong", { placeholder: "아이디" }),
      pw("비번1!", { placeholder: "비밀번호" }),
      pw("비번1!", { placeholder: "비밀번호 확인" }),
      text("mb_name", "홍길동", { placeholder: "이름" }),
      text("mb_email", "hong@a.kr", { placeholder: "이메일" }),
      text("mb_hp", "01012345678", { placeholder: "휴대폰 번호", type: "tel" }),
      text("cert", "123456", { placeholder: "인증번호", type: "password" }),
      text("recommend", "kim", { placeholder: "추천인 아이디" }),
    ],
    "hong", "비번1!", NEW,
  ],
  ["only labels", [text("a", "hong", { labels: [{ innerText: "아이디" }] }), text("b", "홍길동", { labels: [{ innerText: "이름" }] }), pw("p"), pw("p")], "hong", "p", NEW],
  // Name and phone are never the account: the bar asks for it.
  ["no account on the form", [text("name", "홍길동"), text("phone", "010", { type: "tel" }), pw("p"), pw("p")], "", "p", NEW],
  ["half of a split email address", [text("email1", "hong"), text("email2", "a.kr"), pw("p"), pw("p")], "", "p", NEW],
  ["read-only email on the password step", [text("email", undefined, { value: "a@b.c", readOnly: true }), pw("p"), pw("p")], "a@b.c", "p", NEW],
  ["hidden email on the password step", [{ type: "hidden", name: "email", value: "a@b.c" }, pw("p"), pw("p")], "a@b.c", "p", { ...NEW, bare: true }],
  ["hidden number is no account", [{ type: "hidden", name: "user_id", value: "8123" }, pw("p"), pw("p")], "", "p", RESET],
  ["reset by link", [pw("n"), pw("n")], "", "n", RESET],
  ["change without names", [pw("c"), pw("n"), pw("n")], "", "n", CHANGE],
  ["change, current last", [pw("n"), pw("n"), pw("c", { name: "current_password" })], "", "n", CHANGE],
  ["change, Korean", [pw("c", { placeholder: "현재 비밀번호" }), pw("n", { placeholder: "새 비밀번호" }), pw("n", { placeholder: "새 비밀번호 확인" })], "", "n", CHANGE],
  ["change without a confirmation", [pw("c", { autocomplete: "current-password" }), pw("n", { autocomplete: "new-password" })], "", "n", CHANGE],
  ["both fields marked current", [text("id", "me"), pw("p", { autocomplete: "current-password" }), pw("p", { autocomplete: "current-password" })], "me", "p", NEW],
  ["current password filled by the app", [pw(undefined, { value: "c", autocomplete: "current-password" }), pw("n"), pw("n")], "", "n", CHANGE],
];
for (const [shape, fields, username, password, flags] of offered)
  assert.deepStrictEqual(submitted(fields), { kind: "submitted", username, password, ...flags, epoch: 0 }, shape);

const refused = [
  ["confirmation differs", [text("id", "me"), pw("p"), pw("q")]],
  ["confirmation empty", [text("id", "me"), pw("p"), pw(undefined, { placeholder: "비밀번호 확인" })]],
  ["new passwords differ", [pw("c"), pw("n"), pw("m")]],
  ["new password still empty", [pw("c", { autocomplete: "current-password" }), pw(undefined, { autocomplete: "new-password" })]],
  ["marked current, confirmation differs", [text("id", "me"), pw("p", { autocomplete: "current-password" }), pw("q", { name: "passwordConfirm" })]],
  ["four passwords", [pw("a"), pw("a"), pw("a"), pw("a")]],
  ["set by a script", [text("id", "me"), pw(undefined, { value: "p" })]],
];
for (const [shape, fields] of refused) assert.deepStrictEqual(submitted(fields), { kind: "unclear" }, shape);

// Codes, PINs and card fields are no passwords, so nothing at all is sent.
const codes = [
  { autocomplete: "one-time-code" }, { autocomplete: "cc-csc" }, { name: "cvc" }, { name: "otp" }, { name: "pin" },
  { placeholder: "인증번호" }, { placeholder: "결제 비밀번호" }, { placeholder: "간편비밀번호" }, { name: "cardPassword" },
  { inputMode: "numeric" }, { maxLength: 6 }, { maxLength: 4 },
  ...["暗証番号", "セキュリティコード", "验证码", "支付密码", "取款密码", "银行卡密码", "Código de seguridad", "Contraseña de la tarjeta",
    "Prüfnummer", "Code de sécurité", "Senha do cartão"].map((placeholder) => ({ placeholder })),
];
for (const code of codes) assert.strictEqual(submitted([pw("1234", code)]), undefined, JSON.stringify(code));

// An agent or a script on the document: no secrets, also for the step before the password.
assert.deepStrictEqual(submitted([text("id", "me"), pw("p")], { agent: true }), { kind: "submitted", agent: true });
assert.deepStrictEqual(submitted([text("email", "a@b.c")], { agent: true }), { kind: "username" });
assert.strictEqual(submitted([text("id", "me"), pw("p")], { protocol: "http:" }), undefined);
{
  const p = page([text("id", "me"), pw("p")]);
  p.submit(false);
  assert.strictEqual(p.sent.length, 0, "a submit event made by the page");
  p.type(1, "other", false);
  p.submit();
  assert.deepStrictEqual(p.sent.at(-1), { kind: "unclear" }, "a value set with a made-up event");
}

// The step before the password: only a typed id or email, never a name, search or phone field.
assert.deepStrictEqual(submitted([text("email", " a@b.c ", { type: "email" })]), { kind: "username", username: "a@b.c" });
for (const field of [text("q", "shoes"), text("name", "Al"), text("phone", "010"), text("email", undefined, { value: "a@b.c" })])
  assert.strictEqual(submitted([field]), undefined, field.name);

// Nor is a code, whatever else its name says.
for (const code of [
  text("login_pin", "482913"), text("login_otc", "482913", { autocomplete: "one-time-code" }),
  text("account_id", "4111111111111111", { autocomplete: "cc-number" }),
]) {
  assert.strictEqual(submitted([code]), undefined, code.name);
  assert.strictEqual(submitted([text("login_id", "me"), code, pw("p")]).username, "me", code.name);
}
for (const label of [
  "ワンタイムパスワード", "確認コード", "Einmalpasswort", "Geheimzahl", "Sicherheitscode", "Bestätigungscode", "TAN", "Kartennummer",
  "一次性密码", "动态密码", "交易密码", "校验码", "일회용 비밀번호", "출금 비밀번호", "Contraseña de un solo uso", "Clave dinámica",
  "Mot de passe à usage unique", "Code de vérification", "Code secret", "Numéro de carte", "Senha de uso único", "Gift card", "cardNumber",
  "Card password", "Debitkarte", "短信密码", "取引パスワード", "動的パスワード", "mTAN", "Prüfziffer", "확인번호", "승인번호", "SMS code", "Confirmation code",
]) {
  for (const code of [text("f1", "482913", { placeholder: label }), pw("482913", { placeholder: label })]) {
    assert.strictEqual(submitted([code]), undefined, label);
    const both = submitted([text("login_id", "me"), code, pw("p")]);
    assert.deepStrictEqual([both.username, both.password], ["me", "p"], label);
  }
}
for (const card of [text("card_id", "4111"), text("f1", "4111", { placeholder: "Card" })])
  assert.strictEqual(submitted([card, pw("p")]).username, "", card.name);
// Names that only look like a code's.
for (const account of [
  text("signup-card-email", "me@a.test"), text("id", "me", { placeholder: "carter@example.com" }),
  text("id", "me@a.test", { placeholder: "ricardo@example.com" }), text("id", "me", { placeholder: "支付宝账号" }),
  text("id", "me", { placeholder: "Código de usuário" }),
]) {
  const m = submitted([account, pw("p", { name: "signup-card-password" }), pw("p", { name: "signup-card-password-confirm" })]);
  assert.deepStrictEqual([m.username, m.password, m.isNew], [account.v, "p", true], `${account.name} ${account.placeholder}`);
}
assert.strictEqual(submitted([text("id", "me"), pw("p"), pw("p", { placeholder: "Passwort noch einmal eingeben" })]).password, "p");
// A user script ran here: no secrets. Otherwise the submit carries the stamp of its own document.
{
  const p = page([text("id", "me"), pw("p")]);
  p.submit();
  assert.strictEqual(p.sent.at(-1).epoch, 0, "no stamp yet");
  p.window.__cozzleEpoch = 3;
  p.submit();
  assert.strictEqual(p.sent.at(-1).epoch, 3);
  p.leave();
  assert.strictEqual(p.window.__cozzleEpoch, 3);
  p.window.__cozzleInjected = true;
  p.submit();
  assert.deepStrictEqual(p.sent.at(-1), { kind: "submitted", agent: true });
}
// Left before its stamp, also when a page element has that name: never a newer stamp after a return.
for (const before of [undefined, {}]) {
  const p = page([]);
  p.window.__cozzleEpoch = before;
  p.leave();
  assert.strictEqual(p.window.__cozzleEpoch, 0);
}
// An agent changed the page after the submit.
{
  const p = page([text("id", "me"), pw("p"), pw("p")]);
  p.submit();
  p.window.__cozzleAgent = true;
  p.inputs.forEach((i) => (i.isConnected = false));
  p.wait(5);
  assert.strictEqual(p.kinds(), "submitted,unclear");
}

// A password shown as text stays a password, and is never taken for the account.
{
  const p = page([text("a", "x"), text("b", "y"), pw("p")]);
  p.inputs[2].type = "text";
  p.submit();
  assert.deepStrictEqual([p.sent[0].username, p.sent[0].password], ["", "p"]);
}

// Every order of showing and typing: the field stays the password, also without any name to tell by.
const told = (p) => (p.submit(), [p.sent.at(-1).username, p.sent.at(-1).password]);
const shown = [
  ["before typing", (p) => (p.toggle(1, "text"), p.type(1, "s3cret"), p.toggle(2, "text"), p.type(2, "s3cret"))],
  ["while typing", (p) => (p.type(1, "s3"), p.toggle(1, "text"), p.type(1, "s3cret"), p.type(2, "s3cret"))],
  ["only the confirmation", (p) => (p.type(1, "s3cret"), p.toggle(2, "text"), p.type(2, "s3cret"))],
  ["and hidden again", (p) => (p.toggle(1, "text"), p.type(1, "s3cret"), p.toggle(1, "password"), p.type(2, "s3cret"))],
];
for (const [name, act] of shown)
  for (const [first, account] of [[text("id", "me"), "me"], [text("field", "x"), ""]]) {
    const p = page([first, pw(undefined), pw(undefined)]);
    act(p);
    assert.deepStrictEqual(told(p), [account, "s3cret"], "shown " + name);
  }
{
  // Added later, shown before typing.
  const p = page([text("id", "me")]);
  p.add(pw(undefined));
  p.toggle(1, "text");
  p.type(1, "s3cret");
  assert.deepStrictEqual(told(p), ["me", "s3cret"]);
}
{
  // Made a password field by a script, then shown.
  const p = page([text("id", "me"), text("f")]);
  p.toggle(1, "password");
  p.toggle(1, "text");
  p.type(1, "s3cret");
  assert.deepStrictEqual(told(p), ["me", "s3cret"]);
}
// Text fields from the start: the words tell.
for (const words of [
  { name: "login_password" }, { name: "userPwd" }, { id: "login_pw" }, { autocomplete: "new-password" },
  { placeholder: "비밀번호" }, { placeholder: "암호" }, { labels: [{ innerText: "패스워드" }] }, { placeholder: "パスワード" },
  { placeholder: "密码" }, { placeholder: "Passwort" }, { placeholder: "Contraseña" }, { placeholder: "Mot de passe" }, { placeholder: "Senha" },
]) {
  const p = page([text("id", "me"), { v: "s3cret", ...words }]);
  assert.deepStrictEqual(told(p), ["me", "s3cret"], JSON.stringify(words));
  const alone = submitted([{ name: "login", v: "s3cret", ...words }]);
  assert.ok(!alone || !alone.username, "never the account: " + JSON.stringify(words));
}
// A hint is neither the password nor the account.
assert.deepStrictEqual(told(page([text("id", "me"), pw("p"), text("password_hint", "dog")])), ["me", "p"]);
// A copy of the password in a field that looks like the account.
assert.deepStrictEqual(told(page([text("login", "s3cret"), pw("s3cret")])), ["", "s3cret"]);

// Another form on the page is not part of the submit.
{
  const p = page([text("id", "me"), pw("p"), pw("x", { form: {} })]);
  p.submit();
  assert.deepStrictEqual([p.sent[0].username, p.sent[0].password], ["me", "p"]);
}

// Pages that stay. Each case starts from a submitted sign-up (or sign-in) and changes the page.
const signUp = () => page([text("id", "me"), pw("p"), pw("p")]);
const signIn = () => page([text("id", "me"), pw("p")]);
const leave = (p) => p.inputs.forEach((i) => (i.isConnected = false));
const stay = [
  ["the form left", signUp, leave, "submitted,worked"],
  ["the dialog is hidden", signUp, (p) => p.inputs.forEach((i) => (i.shown = false)), "submitted,worked"],
  ["a sign-in form follows", signUp, (p) => (leave(p), p.add(pw(undefined))), "submitted,worked"],
  ["the same form was built again", signUp, (p) => (leave(p), p.add(pw(undefined)), p.add(pw(undefined))), "submitted"],
  ["a refused sign-in empties its field", signIn, (p) => (p.inputs[1].value = ""), "submitted"],
  ["the sign-in form left", signIn, leave, "submitted,worked"],
  ["a new password was emptied", signUp, (p) => p.inputs.forEach((i) => (i.value = "")), "submitted,worked"],
  [
    "emptied with an error",
    signUp,
    (p) => (p.inputs.forEach((i) => (i.value = "")), p.errors.push(new Element({ innerText: "이미 있는 아이디입니다" }))),
    "submitted",
  ],
  ["nothing changed", signUp, () => {}, "submitted"],
  ["the user types again", signUp, (p) => (p.type(1, "pp"), leave(p)), "submitted"],
  ["the user closes the form", signUp, (p) => (p.click("취소"), leave(p)), "submitted,unclear"],
];
for (const [name, start, change, kinds] of stay) {
  const p = start();
  p.submit();
  change(p);
  p.wait(200);
  assert.strictEqual(p.kinds(), kinds, name);
}
// The form is gone for a moment only, while the page sends it.
{
  const p = signUp();
  p.submit();
  p.inputs.forEach((i) => (i.shown = false));
  p.wait(2);
  p.inputs.forEach((i) => (i.shown = true));
  p.wait(200);
  assert.strictEqual(p.kinds(), "submitted");
}
// A code step after the sign-up sends nothing that would take the offer away.
{
  const p = signUp();
  p.submit();
  leave(p);
  p.wait(5);
  p.add(text("code", undefined, { placeholder: "인증번호" }));
  p.type(3, "123456");
  p.click("확인");
  assert.strictEqual(p.kinds(), "submitted,worked");
}
// Without a <form>, a click on the button counts, also when it is a link.
{
  const p = page([text("id", "me"), pw("p"), pw("p")], { hasForm: false });
  p.click("가입하기");
  assert.strictEqual(p.sent[0].password, "p");
}
// The bar moves the page, so it waits while the user types in the next step.
{
  const p = signUp();
  p.submit();
  leave(p);
  p.add(text("nickname"));
  for (let n = 0; n < 10; n++) p.type(3, "a".repeat(n + 1)), p.wait(1);
  assert.strictEqual(p.kinds(), "submitted");
  p.wait(4);
  assert.strictEqual(p.kinds(), "submitted,worked");
}
// A new page with the sign-up form filled in again: the site refused it.
const filledIn = (o) => text("mb_id", undefined, { value: "hong", ...o });
for (const [name, fields, sent] of [
  ["sent back", [filledIn(), pw(undefined), pw(undefined)], [{ kind: "sentback", username: "hong" }]],
  ["an empty sign-up form", [filledIn({ value: "" }), pw(undefined), pw(undefined)], []],
  ["the sign-in page after a sign-up", [filledIn(), pw(undefined)], []],
]) {
  const p = page(fields);
  p.load();
  assert.deepStrictEqual(p.sent, sent, name);
}
