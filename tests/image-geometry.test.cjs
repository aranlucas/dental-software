"use strict";
const test = require("node:test"),
  assert = require("node:assert/strict"),
  G = require("../static/image-geometry.js");
const view = { width: 472, height: 561 },
  source = { width: 1600, height: 900 };
const near = (a, b) => assert.ok(Math.abs(a - b) < 0.0000001, `${a} differs from ${b}`);
const match = (a, b) => {
  near(a.x, b.x);
  near(a.y, b.y);
};
test("source points survive every rotation, reflection, zoom and pan", () => {
  for (const rotation of [0, 90, 180, 270])
    for (const mirror of [true, false])
      for (const zoom of [1, 2.5, 8]) {
        const opts = { rotation, mirror, zoom, cx: 0.25, cy: 0.62 };
        const map = G.mapping(view, source, opts);
        for (const p of [
          { x: 0, y: 0 },
          { x: 0.5, y: 0.8 },
          { x: 1, y: 1 },
        ])
          match(map.reverse(map.apply(p)), p);
        match(map.apply({ x: 0.25, y: 0.62 }), { x: 236, y: 280.5 });
      }
  assert.equal(G.mapping(view, source, G.neutral()).reverse({ x: 236, y: 1 }), null);
});
test("zoom keeps the anchor under the pointer, and a drag moves a source point exactly", () => {
  const anchor = { x: 150, y: 240 },
    end = { x: 160, y: 260 };
  for (const rotation of [0, 90, 180, 270]) {
    const map = G.mapping(view, source, { ...G.neutral(), rotation, mirror: true });
    const place = map.reverse(anchor),
      zoom = map.zoomAt(anchor, 3),
      high = G.mapping(view, source, zoom);
    match(high.apply(place), anchor);
    match(G.mapping(view, source, high.center(anchor, end)).apply(place), end);
    assert.equal(high.zoomAt(anchor, 20).zoom, 8);
  }
});
test("length and angle use the aspect of the original and calibration applies only when set", () => {
  const a = { x: 0.1, y: 0.2 },
    b = { x: 0.4, y: 0.2 },
    c = { x: 0.4, y: 0.6 },
    size = { width: 100, height: 200 };
  const path = { kind: "path", points: [a, b, c] };
  assert.equal(G.label(G.value(path, size)), "110.0 px");
  assert.equal(G.label(G.value(path, size, { length_mm: 6, points: [a, b] })), "22.00 mm");
  assert.equal(G.label(G.value({ kind: "angle", points: [a, b, c] }, size)), "90.0°");
  assert.equal(G.value({ kind: "angle", points: [a, a, c] }, size), null);
  assert.throws(() => G.value(path, size, { points: [a, a], length_mm: 3 }));
});
