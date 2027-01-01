"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const { effective, trends } = require("../static/vitals-model.js");
const set = (id, day, value = 70, unit = "kg", metric = value) => ({
  id,
  status: "signed",
  service_date: day,
  time: "13:01",
  readings: { weight: { value: String(value), unit, metric_value: metric, metric_unit: "kg" } },
});
test("vital sign graphs exclude replaced readings and voided history", () => {
  const first = set(1, "2026-07-02"),
    corrected = { ...set(2, "2026-07-02", 71), supersedes_id: 1 },
    later = set(3, "2026-09-01");
  assert.deepEqual(
    effective([first, later, corrected]).map((r) => r.id),
    [3, 2],
  );
  const removed = { id: 4, status: "void", supersedes_id: 2 };
  assert.deepEqual(effective([corrected, removed, first, later]), [later]);
  assert.equal(trends(effective([first, corrected, removed]), "weight"), null);
});
test("trends place readings along elapsed local calendar time with the original value available", () => {
  const list = [
    set(2, "2027-01-02", 90),
    set(1, "2027-01-01", 100, "lb", 45.359237),
    set(3, "2027-01-11", 85),
  ];
  const series = trends(list, "weight");
  assert.equal(series.unit, "kg");
  assert.deepEqual(
    series.points.map((p) => p.x),
    [0, 0.1, 1],
  );
  assert.equal(series.points[0].original, "100 lb");
  assert.equal(series.low, 45.359237);
  assert.equal(series.high, 90);
  assert.equal(list[0].id, 2);
  assert.equal(trends(list, "pressure"), null);
});
test("single and constant observations stay finite, paired blood pressures use one vertical scale", () => {
  const reading = set(1, "2027-01-01", 0);
  assert.equal(trends([reading], "weight").points[0].x, 0.5);
  assert.deepEqual(
    trends([reading, { ...reading, id: 2 }], "weight").points.map((p) => p.y),
    [[1], [1]],
  );
  for (const [key, value] of [
    ["systolic", 111],
    ["diastolic", 72],
  ])
    reading.readings[key] = {
      value: `${value}`,
      unit: "mmHg",
      metric_value: value,
      metric_unit: "mmHg",
    };
  const series = trends([reading], "pressure");
  assert.equal(series.points[0].original, "111/72 mmHg");
  assert.ok(series.points[0].y[0] < series.points[0].y[1]);
});
