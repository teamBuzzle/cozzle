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
