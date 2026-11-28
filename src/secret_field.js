// 값을 에이전트에게 보이지 않을 입력 칸인지. 비밀번호, 일회용 코드(autocomplete=one-time-code),
// 이름·라벨이 인증 코드처럼 보이는 칸, 숫자 하나씩 나눈 코드 칸.
(el) =>
  el.type === "password" ||
  /one-time-code/.test(el.autocomplete || "") ||
  /otp|totp|2fa|mfa|one.?time|passcode|verification|auth.?code|security.?code|인증/i.test(
    [el.name, el.id, el.getAttribute && el.getAttribute("aria-label"), el.placeholder].join(" ")
  ) ||
  (el.maxLength === 1 && /^(text|tel|number|password|)$/.test(el.type || ""))
