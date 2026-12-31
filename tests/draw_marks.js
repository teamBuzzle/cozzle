// The page side of removing marks: which ones `draw clear` takes away, and where the rest are.
//   node tests/draw_marks.js src/browser_runtime.js
const assert = require("assert");
const fs = require("fs");
const vm = require("vm");

const runtime = fs.readFileSync(process.argv[2], "utf8")
  .replaceAll("__PAGE_READER__", () => fs.readFileSync(require("path").join(process.argv[2], "../page_reader.js"), "utf8"))
  .replaceAll("__SECRET_FIELD__", "(() => false)");
const doc = { body: {}, documentElement: { style: {} }, querySelectorAll: () => [], getElementById: () => null, addEventListener() {} };
const page = { location: { href: "file:///x" }, XMLHttpRequest: function () {}, addEventListener() {}, console, document: doc, performance: {}, scrollX: 10, scrollY: 100 };
page.XMLHttpRequest.prototype = { open() {}, send() {} };
page.window = doc.defaultView = page;
vm.createContext(page);
vm.runInContext(runtime, page);
// Out of view, so nothing is painted.
const draw = (spec) => JSON.parse(JSON.stringify(page.__cozzle.draw({ hidden: true, ...spec })));
const marks = () => JSON.parse(JSON.stringify(page.__cozzle.marks()));

const box = draw({ shape: "rect", x: 30, y: 200, w: 50, h: 40, mark: 1 });
assert.deepStrictEqual(box.at, { x: 20, y: 100, w: 50, h: 40 });
draw({ shape: "arrow", x1: 10, y1: 100, x2: 60, y2: 180, mark: 2 });
draw({ shape: "text", x: 15, y: 105, text: "here", mark: 3 });
assert.deepStrictEqual(marks(), [
  { mark: 1, x: 20, y: 100, w: 50, h: 40 },
  { mark: 2, x: 50, y: 80, w: 0, h: 0 },
  { mark: 3, x: 5, y: 5, w: 0, h: 0 },
]);

draw({ shape: "clear", mark: 2 });
assert.deepStrictEqual(marks().map((m) => m.mark), [1, 3]);
draw({ shape: "clear", mark: null });
assert.deepStrictEqual(marks(), []);
page.__cozzle.redraw([{ shape: "rect", x: 10, y: 100, w: 5, h: 5, mark: 7 }]);
assert.deepStrictEqual(marks(), [{ mark: 7, x: 0, y: 0, w: 5, h: 5 }]);
