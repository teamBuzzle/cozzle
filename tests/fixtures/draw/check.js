// 대상과 마지막으로 그린 상자를 웹뷰 화면 기준 CSS 픽셀로 재고, 둘의 가장 큰 차이를 돌려준다.
const frame = document.getElementById("frame");
const box = (el) => {
  const r = el.getBoundingClientRect();
  if (el.ownerDocument === document) return r;
  const f = frame.getBoundingClientRect();
  const s = getComputedStyle(frame);
  const x = f.left + frame.clientLeft + parseFloat(s.paddingLeft);
  const y = f.top + frame.clientTop + parseFloat(s.paddingTop);
  return { left: r.left + x, top: r.top + y, width: r.width, height: r.height };
};
const target = (sel) => document.querySelector(sel) || frame.contentDocument.querySelector(sel);
const drawn = () => {
  const shapes = [...document.querySelectorAll("#__cozzle_layer rect[fill=none]")];
  return shapes[shapes.length - 1].getBoundingClientRect();
};
const worst = (d, t) =>
  Math.max(Math.abs(d.left - t.left), Math.abs(d.top - t.top), Math.abs(d.width - t.width), Math.abs(d.height - t.height)).toFixed(2);
// 상자(box)는 대상보다 pad만큼 크게 그린다.
window.diff = (sel, pad) => {
  const t = box(target(sel));
  return worst(drawn(), { left: t.left - pad, top: t.top - pad, width: t.width + 2 * pad, height: t.height + 2 * pad });
};
// 좌표로 그린 상자는 문서 기준 (x, y)가 화면에서 (x - scrollX, y - scrollY)에 있어야 한다.
window.diffAt = (x, y, w, h) => worst(drawn(), { left: x - scrollX, top: y - scrollY, width: w, height: h });
// How far (px) the last label sticks out of the visible area, or its text out of its background.
window.labelOut = () => {
  const text = [...document.querySelectorAll("#__cozzle_layer text")].pop();
  const bg = text.previousSibling.getBoundingClientRect();
  const t = text.getBoundingClientRect();
  const w = document.documentElement.clientWidth;
  return Math.max(0, -bg.left, -bg.top, bg.right - w, bg.bottom - innerHeight, bg.left - t.left, t.right - bg.right, bg.top - t.top, t.bottom - bg.bottom).toFixed(2);
};
// How far (px) the labels overlap each other or a box that is not theirs, or stick out of the window.
window.labelsClash = () => {
  const layer = document.getElementById("__cozzle_layer");
  const boxes = [...layer.querySelectorAll("rect[fill=none]")].map((r) => r.getBoundingClientRect());
  const labels = [...layer.querySelectorAll("text")].map((t) => t.previousSibling.getBoundingClientRect());
  const depth = (a, b) => Math.max(0, Math.min(a.right - b.left, b.right - a.left, a.bottom - b.top, b.bottom - a.top));
  const w = document.documentElement.clientWidth;
  let worst = 0;
  labels.forEach((a, i) => {
    worst = Math.max(worst, -a.left, -a.top, a.right - w, a.bottom - innerHeight);
    labels.forEach((b, j) => i < j && (worst = Math.max(worst, depth(a, b))));
    boxes.forEach((b, j) => i !== j && (worst = Math.max(worst, depth(a, b))));
  });
  return worst.toFixed(2);
};
