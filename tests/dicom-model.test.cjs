"use strict";
const assert = require("node:assert/strict");
const test = require("node:test");
const { linear, read, stretch, paint } = require("../static/dicom-model.js");
test("DICOM LINEAR maps the complete 8-bit interval and supports width-one thresholds", () => {
  for (let i = 0; i < 256; i++) assert.equal(linear(i, 128, 256), i);
  assert.deepEqual(
    [95, 96, 100.5, 105, 106].map((x) => linear(x, 101, 11)),
    [0, 13, 128, 242, 255],
  );
  assert.deepEqual(
    [4, 5, 6].map((x) => linear(x, 5.5, 1)),
    [0, 0, 255],
  );
  assert.deepEqual(stretch(7, 10), { center: 9, width: 4 });
  assert.deepEqual(stretch(10, 10), { center: 10.5, width: 1 });
});
test("stored sample depth, little-endian masking, observed interval and polarity are independent", () => {
  const shape = { rows: 1, columns: 3, bits_stored: 12, bits_allocated: 16 };
  const data = new Uint8Array([0, 240, 0, 8, 255, 15]).buffer;
  const view = read(shape, data);
  assert.deepEqual(Array.from(view.samples), [0, 2048, 4095]);
  assert.equal(view.low, 0);
  assert.equal(view.high, 4095);
  assert.deepEqual(
    [0, 128, 255].map((i) => view.bins[i]),
    [1, 1, 1],
  );
  const out = new Uint8ClampedArray(12);
  const w = { center: 2048, width: 4096, invert: false };
  paint(view, true, w, out);
  assert.deepEqual(Array.from(out), [255, 255, 255, 255, 127, 127, 127, 255, 0, 0, 0, 255]);
  paint(view, true, { ...w, invert: true }, out);
  assert.deepEqual(Array.from(out), [0, 0, 0, 255, 128, 128, 128, 255, 255, 255, 255, 255]);
  const full = read(
    { rows: 1, columns: 2, bits_stored: 16, bits_allocated: 16 },
    new Uint8Array([0, 0, 255, 255]).buffer,
  );
  assert.equal(full.high, 65535);
  assert.throws(() => paint(view, true, { ...w, width: 0 }, out));
  assert.throws(() => paint(view, true, { ...w, center: NaN }, out));
  assert.throws(() => paint(view, true, w, new Uint8ClampedArray(4)));
  assert.throws(() => read({ ...shape, rows: 2 }, data));
  assert.throws(() => read({ ...shape, bits_stored: 17 }, data));
  assert.throws(() => read({ ...shape, bits_allocated: 32 }, data));
});
