"use strict";
const test = require("node:test"),
  assert = require("node:assert/strict"),
  vm = require("node:vm"),
  { readFileSync } = require("node:fs");
const sandbox = { window: {} };
vm.runInNewContext(readFileSync("static/calendar-model.js", "utf8"), sandbox);
const { days, lanes, shift, delta, move, slice, snap } = sandbox.window.enamelCalendarModel;
test("week starts on Monday across month and year boundaries", () => {
  assert.deepEqual(Array.from(days("2028-01-01", true)), [
    "2027-12-27",
    "2027-12-28",
    "2027-12-29",
    "2027-12-30",
    "2027-12-31",
    "2028-01-01",
    "2028-01-02",
  ]);
  assert.deepEqual(Array.from(days("2028-02-29", false)), ["2028-02-29"]);
});
test("wall time does not skip a row during a clock change and an end at midnight is exclusive", () => {
  const a = { start: "2027-03-13T23:30", end: "2027-03-14T03:30" };
  assert.equal(shift(a.start, 240), a.end);
  assert.equal(delta(a.end, a.start), 240);
  assert.equal(slice(a, "2027-03-13").end, 1440);
  assert.equal(slice(a, "2027-03-14").end, 210);
  assert.equal(slice({ ...a, end: "2027-03-14T00:00:00" }, "2027-03-14"), null);
});
test("calendar layout reuses finished lanes and does not shrink disjoint visits", () => {
  const list = [
    [2, 10],
    [6, 8],
    [3, 5],
    [8, 10],
    [11, 15],
  ].map(([start, end], id) => ({ start, end, a: { id } }));
  const output = lanes(list);
  assert.deepEqual(
    Array.from(output, (x) => [x.column, x.total]),
    [
      [0, 2],
      [1, 2],
      [1, 2],
      [1, 2],
      [0, 1],
    ],
  );
  assert.equal(list[0].column, undefined);
});
test("moving across midnight retains duration and changes only chosen resources", () => {
  const v = { start: "2027-01-01T09:00", end: "2027-01-01T10:00", provider: "A", operatory: "A1" };
  const draft = move(v, "2028-02-29", 1410, { operatory: "B2" });
  assert.equal(draft.end, "2028-03-01T00:30");
  assert.equal(draft.provider, "A");
  assert.equal(draft.operatory, "B2");
  assert.equal(snap(1422, 15, 480, 1080), 1065);
  assert.throws(() => move(v, "2028-02-29", 1440, {}));
  assert.equal(move(v, "2027-01-01", 540, {}, 90).end, "2027-01-01T10:30");
});
