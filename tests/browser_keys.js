// `cozzle browser type` and `press` send the key events of a real keyboard. Runs the app's own runtime:
//   node tests/browser_keys.js src/browser_runtime.js
// An editor takes a keydown with a navigation keyCode as that key and cancels it (the old "." was 46,
// Delete), so the stub editor does the same.
const assert = require("assert");
const fs = require("fs");
const vm = require("vm");

const runtime = fs.readFileSync(process.argv[2], "utf8")
  .replaceAll("__PAGE_READER__", () => fs.readFileSync(require("path").join(process.argv[2], "../page_reader.js"), "utf8"))
  .replaceAll("__SECRET_FIELD__", "(() => false)");
class KeyboardEvent {
  constructor(type, init) {
    Object.assign(this, init, { type });
  }
}
let events = [];
const doc = {
  out: "", body: {}, documentElement: { style: {} }, querySelectorAll: () => [],
  execCommand: (_command, _ui, text) => { doc.out += text; return true; },
};
const navigation = (code) => (code >= 33 && code <= 40) || code === 45 || code === 46;
doc.activeElement = {
  tagName: "DIV", isContentEditable: true, ownerDocument: doc, innerText: "", getAttribute: () => null,
  dispatchEvent: (e) => { events.push(e); return !(e.type === "keydown" && navigation(e.keyCode)); },
};
const page = { location: { href: "file:///x" }, KeyboardEvent, XMLHttpRequest: function () {}, addEventListener() {}, console, document: doc, performance: {} };
page.XMLHttpRequest.prototype = { open() {}, send() {} };
page.window = doc.defaultView = page;
vm.createContext(page);
vm.runInContext(runtime, page);

const text = "있어요. 관리 화면, a? b! c: d; 'e' \"f\" g-h_i/j (k) [l] {m} n=o+p *q& r%s#t@u$v^w|x~y`z \\ <>";
// The page reader is part of the runtime (tests/page_reader.js checks it in real engines).
assert.strictEqual(typeof page.__cozzle.markdown, "function");
page.__cozzle.type(text);
assert.strictEqual(doc.out, text);

const sent = (run) => {
  events = [];
  run();
  return Object.fromEntries(events.map((e) => [e.type, e]));
};
const dot = sent(() => page.__cozzle.type("."));
assert.deepStrictEqual([dot.keydown.keyCode, dot.keydown.code, dot.keypress.keyCode, dot.keypress.which], [190, "Period", 46, 46]);
const shift = (key) => sent(() => page.__cozzle.press(key)).keydown.shiftKey;
assert.deepStrictEqual(["Ctrl+A", "Meta+Z", "Ctrl+Shift+A", "A", "a", "?"].map(shift), [false, false, true, true, false, true]);
assert.strictEqual(sent(() => page.__cozzle.press("Enter")).keypress.keyCode, 13);
