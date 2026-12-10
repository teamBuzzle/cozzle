// Checks the label layout of `cozzle browser draw` (wrapLabel and placeLabel in src/browser_runtime.js).
// Run by the Rust test `draw_label_layout` as `node tests/draw_labels.js src/browser_runtime.js`.
const assert = require("assert");
const fs = require("fs");

const source = fs.readFileSync(process.argv[2], "utf8");
const start = source.indexOf("  const LABEL_FONT");
const end = source.indexOf("  const drawings = [];");
assert(start > 0 && end > start, "label helpers not found in browser_runtime.js");
const { wrapLabel, placeLabel, overlaps } = new Function(`${source.slice(start, end)}; return { wrapLabel, placeLabel, overlaps };`)();

// A wide CJK character and a narrow Latin one, like a bold 15px font.
const measure = (s) => [...s].reduce((w, c) => w + (c.codePointAt(0) > 0x2e80 ? 15 : 8), 0);
const within = (r, view) => view.x <= r.x && view.y <= r.y && r.x + r.w <= view.x + view.w && r.y + r.h <= view.y + view.h;

// Wrapping: at spaces when it can, between characters when the text has none, nothing lost.
{
  const text = "로그인 버튼 아래에 있는 고객센터 링크를 눌러 문의 내역을 확인하세요";
  const lines = wrapLabel(text, 120, measure);
  assert(lines.length > 1);
  assert(lines.every((l) => measure(l) <= 120), lines);
  assert.strictEqual(lines.join(" "), text);
  const solid = "띄어쓰기없는아주긴한국어이름표입니다확인해주세요";
  const parts = wrapLabel(solid, 120, measure);
  assert(parts.length > 1 && parts.every((l) => measure(l) <= 120), parts);
  assert.strictEqual(parts.join(""), solid);
  assert.deepStrictEqual(wrapLabel("short", 120, measure), ["short"]);
  assert.deepStrictEqual(wrapLabel("a\nb", 120, measure), ["a", "b"]);
}

const view = { x: 0, y: 0, w: 400, h: 300 };

// A box at the top right: no room above, so below it, pulled left into the window.
{
  const box = { x: 350, y: 5, w: 40, h: 20 };
  const r = placeLabel(200, 30, box, view);
  assert(within(r, view), r);
  assert(!overlaps(r, box), r);
  assert(!r.leader);
}

// The first choice is above the box.
{
  const r = placeLabel(100, 30, { x: 10, y: 100, w: 40, h: 20 }, view);
  assert.deepStrictEqual(r, { x: 10, y: 64, w: 100, h: 30 });
}

// A box filling the window gets its label inside the top left corner.
{
  const r = placeLabel(100, 30, { x: 0, y: 0, w: 400, h: 300 }, view);
  assert.deepStrictEqual(r, { x: 6, y: 6, w: 100, h: 30 });
}

// draw text keeps its spot but stays on screen.
{
  assert.deepStrictEqual(placeLabel(100, 30, { x: 380, y: -10, exact: true }, view), { x: 296, y: 4, w: 100, h: 30 });
}

// Eight boxes close together, as on a busy page: no label covers another label or a box.
{
  const page = { x: 0, y: 0, w: 1200, h: 800 };
  const boxes = Array.from({ length: 8 }, (_, i) => ({ x: 40 + (i % 4) * 150, y: 300 + Math.floor(i / 4) * 70, w: 120, h: 40 }));
  const taken = boxes.slice();
  const labels = boxes.map((box) => {
    const r = placeLabel(140, 30, box, page, taken.filter((t) => t !== box));
    taken.push(r);
    return r;
  });
  for (const [i, r] of labels.entries()) {
    assert(within(r, page), r);
    for (const [j, box] of boxes.entries()) if (i !== j) assert(!overlaps(r, box), `label ${i} covers box ${j}`);
    for (const [j, other] of labels.entries()) if (i !== j) assert(!overlaps(r, other), `labels ${i} and ${j} overlap`);
  }
}

// No free spot anywhere: still on screen, offset from the label below it, tied to its box by a leader line.
{
  const small = { x: 0, y: 0, w: 200, h: 100 };
  const wall = [{ x: 0, y: 0, w: 200, h: 100 }];
  const r = placeLabel(80, 30, { x: 50, y: 40, w: 20, h: 20 }, small, wall);
  assert(r.leader);
  assert(within(r, small), r);
  const next = placeLabel(80, 30, { x: 50, y: 40, w: 20, h: 20 }, small, wall.concat([r]));
  assert(next.leader && (next.x !== r.x || next.y !== r.y), next);
}

console.log("draw labels: ok");
