"use strict";
const { test } = require("node:test"),
  assert = require("node:assert/strict"),
  m = require("../static/planned-model.js");
const today = "2027-01-12";
const sample = (id, changes = {}) => ({
  q: {
    id,
    priority: id === 2 ? "asap" : "normal",
    provider: "Morgan",
    secondary_provider: id === 3 ? "Sam" : "",
    status: id === 3 ? "unscheduled" : "planned",
    operatory: "Room 1",
    reason: "Staff",
  },
  patient_id: id === 3 ? 7 : 4,
  name: id === 3 ? "Sam" : "Jamie",
  title: id === 3 ? "" : "Series",
  next: id !== 2,
  position: id === 3 ? 0 : id,
  target: id === 3 ? "" : "2027-01-1" + id,
  created: "2026-12-1" + id,
  home: id === 3 ? 10 : null,
  homeName: "Demo",
  office: "Office",
  warnings: id === 2 ? ["Prior visit"] : [],
  codes: id === 2 ? ["ABC123", "CDE456"] : ["XYZ"],
  ...changes,
});
const rows = [sample(3), sample(2), sample(1)];
const ids = (f) => m.subset(rows, f, today).map((v) => v.q.id);
test("planned visits keep pending sequence order, compare inclusive dates, and leave undated rows out of target ranges", () => {
  assert.deepEqual(ids({ state: "next" }), [1, 3]);
  assert.deepEqual(ids({ state: "blocked" }), [2]);
  assert.deepEqual(ids({ state: "past" }), [1]);
  assert.deepEqual(ids({ to: "2027-01-12", basis: "target" }), [1, 2]);
  assert.deepEqual(ids({ from: "2026-12-13", basis: "created" }), [3]);
  assert.deepEqual(ids({ sort: "priority" }), [2, 1, 3]);
  assert.deepEqual(ids({ state: "review" }), [2]);
  assert.equal(rows[0].q.id, 3);
  assert.match(m.explain({ from: "2027-01-12", to: "2027-01-11" }), /start/);
});
test("planned filters match secondary providers, code bounds and home offices and restrict code columns on export", () => {
  assert.deepEqual(ids({ provider: "Sam", home: "10" }), [3]);
  assert.deepEqual(ids({ provider: "Morgan", home: "none" }), [1, 2]);
  assert.deepEqual(ids({ minimum: "abc123", maximum: "ABC123" }), [2]);
  assert.deepEqual(ids({ minimum: "BBB", maximum: "CCC" }), []);
  assert.deepEqual(ids({ search: "  xyz " }), [1, 3]);
  assert.deepEqual(ids({ search: "series", state: "asap" }), [2]);
  assert.match(m.explain({ minimum: "ZZZ", maximum: "ABC" }), /procedure/);
  for (const enabled of [true, false]) {
    const csv = m.csv(rows, enabled);
    assert.ok(csv.every((r) => r.length === csv[0].length));
    assert.equal(JSON.stringify(csv).includes("ABC123"), enabled);
  }
});
