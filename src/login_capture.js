// Notices a sign-in, sign-up or password change the user makes by hand, for the save-password bar. Runs
// in the same separate script world as login_fill.js, top-level document only: page scripts and `browser
// eval` can neither read what it holds nor reach its message handler.
// Only what the user typed counts: each field remembers the value its last trusted input event left, so
// a value set by script (an agent's `type`/`fill`, a saved-login fill) does not match. A document an
// agent acted on (`__cozzleAgent`) or scripted (`__cozzleScripted`), or a user script ran in
// (`__cozzleInjected`), reports no secrets. A page can still
// make the browser type into its own fields; that shows it nothing new, and the user has to press Save.
(() => {
  // A document left without its stamp (browser.rs `epoch_script`) may come back from the page cache, and
  // must not get a newer one then. A page element can take the name, so only a number counts.
  const epoch = () => (typeof window.__cozzleEpoch === "number" ? window.__cozzleEpoch : 0);
  if (window.top === window) window.addEventListener("pagehide", () => (window.__cozzleEpoch = epoch()));
  if (window.top !== window || window.__cozzleCapture || location.protocol !== "https:") return;
  window.__cozzleCapture = true;
  const handler = window.webkit && window.webkit.messageHandlers && window.webkit.messageHandlers.cozzleLogin;
  if (!handler) return;
  const send = (message) => handler.postMessage(JSON.stringify(message));
  const byAgent = () => !!(window.__cozzleAgent || window.__cozzleScripted || window.__cozzleInjected);

  const typed = new WeakMap();
  // Fields that were password fields once, never taken off: "show password" turns them into text fields,
  // also before the user types. A live collection, so a big page costs one lookup per batch of changes.
  const secrets = new WeakSet();
  const inputsNow = document.getElementsByTagName("input");
  const markPasswords = () => {
    for (const el of inputsNow) if (el.type === "password") secrets.add(el);
  };
  markPasswords();
  new MutationObserver((records) => {
    let isAdded = false;
    for (const r of records) {
      if (r.type === "childList") isAdded ||= r.addedNodes.length > 0;
      else if (/^password$/i.test(r.oldValue || "") || r.target.type === "password") secrets.add(r.target);
    }
    if (isAdded) markPasswords();
  }).observe(document, { childList: true, subtree: true, attributes: true, attributeFilter: ["type"], attributeOldValue: true });

  // What a field is, from its names and label. The lists for codes and passwords have all languages of the
  // app, since those must never end up as a username; the others hold English and Korean words.
  const PASSWORD =
    /pass.?(word|wd|phrase|code)|(^|[^a-z])pass($|[^a-z])|pwd|pw\d?($|[^a-z])|비밀.?번호|비번|암호|패스워드|passwor[dt]|kennwort|contraseña|contrasena|(^|[^a-z])clave|mot.?de.?passe|(^|[^a-z])mdp|senha|パスワード|暗証|密码|密碼|口令/i;
  // Text next to a password that is none itself.
  const ABOUT_PASSWORD = /hint|question|answer|힌트|질문|답변|reset|find|찾기|mail|메일/i;
  const CODE =
    /otp|mtan|2fa|mfa|one.?time|cvc|cvv|csc|card.?(no($|[^a-z])|num|pin|pw|code)|card[ _]?pass|(sms|confirmation).?code|(credit|debit|bank|gift).?card|(^|[^a-z])pin($|[^a-z])|pin.?(code|no|num)|security.?code|verif\w*.?code|captcha|(인증|확인|승인).?(번호|코드)|일회용|출금|카드|결제|간편|계좌|핀.?번호|보안.?(코드|문자)|暗証|取引.?パス|動的|ワンタイム|使い捨て|一回限り|確認.?コード|カード|セキュリティ.?コード|認証.?(コード|番号)|验证码|驗證碼|校验码|校驗碼|一次性|动态|短信|動態|交易密|支付.?密|取款|银行卡|銀行卡|信用卡|安全码|tarjeta|c[oó]digo(?!.?(de|do).?(usu|cliente))|un.solo.uso|din[áa]mica|pr[üu]f(nummer|ziffer)|einmal-?(pass|kenn|code|pin)|geheimzahl|(sicherheits|best[äa]tigungs)code|(^|[^a-z])tan($|[^a-z])|(kredit|debit|bank|giro|(^|[^a-z]))karten?($|n|[^a-z])|code.(de.(s[ée]curit|v[ée]rif)|secret|confid)|usage.unique|(^|[^a-z])carte($|[^a-z])|uso.[úu]nico|descart[áa]vel|cart[ãa]o/i;
  const CONFIRM =
    /confirm|again|repeat|re.?(type|enter)|verify|(pass\w*|pwd?)[-_]?(2|re|chk|check|ck|cf)($|[^a-z])|확인|재입력|다시|한번.?더/i;
  const CURRENT = /current|(^|[^a-z])old|old.?(pass|pw)|existing|현재|기존|이전/i;
  const NOT_ACCOUNT =
    /name($|[^a-z])|nick|이름|성명|닉네임|별명|birth|생년|생일|addr|주소|street|zip|post.?code|우편|code|코드|인증.?번호|coupon|쿠폰|promo|추천|refer|recommend|invit|초대|search|검색|(^|[^a-z])q(uery)?($|[^a-z])|계좌|account.?n(o|um)|company|회사|상호/i;
  const PHONE = /phone|mobile|(^|[^a-z])tel($|[^a-z])|휴대|전화|핸드폰|연락처/i;
  const ID = /아이디|계정|login|account|(user|member|mem|mb|cust).?id|(^|[^a-z])([a-z]{1,3}_)?id($|[^a-z])/i;
  const EMAIL = /e-?mail|메일/i;
  const CANCEL = /^(취소|닫기|이전|뒤로|cancel|close|back|dismiss)/i;

  const words = (el) =>
    [el.name, el.id, el.getAttribute("aria-label"), el.placeholder, el.labels && el.labels[0] && el.labels[0].innerText]
      .map((w) => (w || "").slice(0, 80))
      .join(" ");
  // "Email address" is no postal address and "user name" no person's name.
  const accountWords = (el) =>
    words(el)
      .replace(/(e-?mail|이메일).?(addr(ess)?|주소)/gi, " email ")
      .replace(/(user|login|account).?name/gi, " userid ");
  const visible = (el) => {
    if (!el.isConnected) return false;
    const rect = el.getBoundingClientRect();
    const style = getComputedStyle(el);
    return (rect.width > 0 || rect.height > 0) && style.visibility !== "hidden" && style.display !== "none";
  };
  const saysCode = (el) => /one-time-code|(^|\s)cc-/.test(el.autocomplete) || CODE.test(words(el));
  // A card's number has many names. An address in a "login-card-email" field is no card.
  const saysCard = (el) => !el.value.includes("@") && /card|카드/i.test(words(el));
  const isCode = (el) =>
    saysCode(el) ||
    el.inputMode === "numeric" ||
    (el.maxLength > 0 && el.maxLength <= 6);
  const saysPassword = (el) => /password/.test(el.autocomplete) || PASSWORD.test(words(el));
  // A password field that is a text field from the start.
  const isShownPassword = (el) => /^(text|)$/.test(el.type) && saysPassword(el) && !ABOUT_PASSWORD.test(words(el));
  const isPassword = (el) =>
    (el.type === "password" || secrets.has(el) || isShownPassword(el)) && !isCode(el);
  const isNewField = (el) => /new-password/.test(el.autocomplete);
  const isCurrent = (el) => !isNewField(el) && (/current-password/.test(el.autocomplete) || CURRENT.test(words(el)));

  // Text fields with a value that could hold an account. Never a password shown as text.
  const accountFields = (inputs) =>
    inputs.filter(
      (i) => /^(text|email|tel|)$/.test(i.type) && !secrets.has(i) && !saysPassword(i) &&
        (i.value.includes("@") || !saysCode(i)) && i.value.trim()
    );
  // The field that surely holds the account: marked as username, then an id, then an email address.
  const accountField = (fields, password) => {
    const isBefore = (i) => !password || i.compareDocumentPosition(password) & Node.DOCUMENT_POSITION_FOLLOWING;
    const nearest = (list) => list.filter(isBefore).pop() || list[0];
    const known = fields.filter((i) => !NOT_ACCOUNT.test(accountWords(i)) && !saysCard(i));
    const isEmail = (i) => i.type === "email" || /email/.test(i.autocomplete) || EMAIL.test(words(i));
    return (
      fields.find((i) => /username/.test(i.autocomplete)) ||
      nearest(known.filter((i) => ID.test(accountWords(i)) && !PHONE.test(words(i)))) ||
      // Half of an address split over two fields is no account.
      nearest(known.filter((i) => isEmail(i) && i.value.includes("@")))
    );
  };
  const username = (inputs, password, isNew) => {
    const fields = accountFields(inputs);
    const field =
      accountField(fields, password) ||
      inputs.find(
        (i) =>
          i.type === "hidden" &&
          i.value &&
          (/username/.test(i.autocomplete) || (i.value.includes("@") && /e-?mail|user|login/i.test(i.name + " " + i.id)))
      ) ||
      // A sign-in form with one unnamed field: that is the account, a phone number too.
      (!isNew && fields.length === 1 && !NOT_ACCOUNT.test(accountWords(fields[0])) && !saysCard(fields[0]) && fields[0]);
    const name = field ? field.value.trim() : "";
    // Last guard: a password that still looked like an account is never shown or saved as one.
    const isSecret = (i) => i.value.trim() === name && (i.type === "password" || secrets.has(i) || isPassword(i));
    return inputs.some(isSecret) ? "" : name;
  };

  // After a submit on a page that stays: waits for a careful sign that it worked.
  const POLL_MS = 500;
  const POLLS = 120;
  const SETTLED = 3;
  // The bar moves the page down, so it waits until the user pauses typing.
  const QUIET_MS = 2000;
  let lastTyped = -QUIET_MS;
  let timer = 0;
  let watched = [];
  const stopWatch = () => {
    clearInterval(timer);
    watched = [];
  };
  const showsError = () =>
    [...document.querySelectorAll('[aria-invalid="true"],[role="alert"],[class*="error" i],[class*="invalid" i]')].some(
      (el) => visible(el) && (el.getAttribute("aria-invalid") === "true" || (el.innerText || "").trim())
    );
  const worked = (isNew) => {
    const left = [...document.querySelectorAll("input")].filter((i) => isPassword(i) && visible(i));
    // The fields are gone, and the page did not just build the same form again.
    if (watched.every((i) => !visible(i))) return left.length < watched.length;
    // Emptied in place. A refused sign-in does that too, so only for a new password and without an error.
    return isNew && watched.every((i) => visible(i) && !i.value) && !showsError();
  };
  const watch = (fields, isNew) => {
    stopWatch();
    watched = fields;
    let polls = 0;
    let good = 0;
    timer = setInterval(() => {
      good = worked(isNew) ? good + 1 : 0;
      const done = good >= SETTLED && performance.now() - lastTyped >= QUIET_MS;
      // What an agent did to the page since is no sign that the submit worked.
      if (done) send({ kind: byAgent() ? "unclear" : "worked" });
      if (done || ++polls === POLLS) stopWatch();
    }, POLL_MS);
  };

  // The password that counts after this submit, or null when the fields do not agree.
  const chosen = (inputs, filled) => {
    let current = filled.filter(isCurrent);
    // Some sign-up forms mark both fields as the current password.
    if (current.length > 1) current = [];
    // Three fields without names: current, new, confirmation.
    if (!current.length && filled.length === 3) current = [filled[0]];
    const fresh = filled.filter((i) => !current.includes(i));
    const main = fresh[0] || current[0];
    const missing = inputs.some(
      (i) => isPassword(i) && !i.value && visible(i) && (isNewField(i) || CONFIRM.test(words(i)))
    );
    const differs = (i) => i.value !== main.value;
    const onlyConfirms = current.length && fresh.length === 1 && CONFIRM.test(words(main)) && differs(current[0]);
    if (missing || onlyConfirms || fresh.length > 2 || fresh.some(differs)) return null;
    if ((fresh.length ? fresh : current).some((i) => typed.get(i) !== i.value)) return null;
    return { field: main, isNew: fresh.length === 2 || isNewField(main), isChange: !!current.length && fresh.length > 0 };
  };

  const report = (form) => {
    const inputs = [...document.querySelectorAll("input")].filter((i) => !form || i.form === form);
    const filled = inputs.filter((i) => isPassword(i) && i.value && visible(i));
    if (!filled.length) {
      // A step before the password: remember the account the user typed.
      const account = accountField(accountFields(inputs).filter((i) => typed.get(i) === i.value));
      if (account) send(byAgent() ? { kind: "username" } : { kind: "username", username: account.value.trim() });
      return;
    }
    if (byAgent()) return send({ kind: "submitted", agent: true });
    stopWatch();
    const password = chosen(inputs, filled);
    // The user's newest try takes the place of an older one, also when there is nothing to save.
    if (!password) return send({ kind: "unclear" });
    const isNew = password.isNew || password.isChange;
    send({
      kind: "submitted",
      username: username(inputs, password.field, isNew),
      password: password.field.value,
      isNew,
      isChange: password.isChange,
      // Only passwords on the form: a reset, not a sign-up whose account was not found.
      bare: !accountFields(inputs).length,
      epoch: epoch(),
    });
    watch(filled, isNew);
  };

  document.addEventListener(
    "input",
    (e) => {
      const el = e.target;
      if (!(el instanceof HTMLInputElement)) return;
      if (el.type === "password") secrets.add(el);
      if (!e.isTrusted) return typed.delete(el);
      lastTyped = performance.now();
      typed.set(el, el.value);
      // Typing again in the submitted fields: that submit did not work.
      if (watched.includes(el)) stopWatch();
    },
    true
  );
  // A refused sign-up often comes back as a new page with its form filled in again, but for the passwords.
  document.addEventListener("DOMContentLoaded", () => {
    const inputs = [...document.querySelectorAll("input")];
    const passwords = inputs.filter((i) => isPassword(i) && visible(i));
    if (passwords.length < 2 && !passwords.some(isNewField)) return;
    const account = accountField(accountFields(inputs.filter((i) => i.form === passwords[0].form)), passwords[0]);
    if (account) send({ kind: "sentback", username: account.value.trim() });
  });
  document.addEventListener("submit", (e) => e.isTrusted && report(e.target), true);
  document.addEventListener(
    "keydown",
    (e) => e.isTrusted && e.key === "Enter" && e.target instanceof HTMLInputElement && report(e.target.form),
    true
  );
  const BUTTON =
    'button,input[type=submit],input[type=button],input[type=image],[role=button],a:not([href]),a[href^="#"],a[href^="javascript:" i]';
  document.addEventListener(
    "click",
    (e) => {
      const button = e.isTrusted && e.target instanceof Element && e.target.closest(BUTTON);
      if (!button) return;
      const label = (button.getAttribute("aria-label") || button.innerText || button.value || "").trim();
      if (!CANCEL.test(label)) return report(button.form || button.closest("form"));
      // Closing the form after a refused submit makes its fields leave as well.
      const box = button.closest("form,dialog,[role=dialog]");
      if (box && watched.some((i) => box.contains(i))) {
        stopWatch();
        send({ kind: "unclear" });
      }
    },
    true
  );
})();
