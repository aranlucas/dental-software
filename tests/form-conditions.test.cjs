"use strict";
const { test } = require("node:test");
const assert = require("node:assert/strict");
const { fields, shown } = require("../static/form-conditions.js");
const all = [
  { key: "first" },
  { key: "branch", show_if: { field: "first", values: ["One", "Three"] } },
  { key: "leaf", show_if: { field: "branch", values: [false] } },
  { key: "always" },
];
test("an optional unanswered checkbox or hidden parent never implies an explicit no", () => {
  const use = (answers) => Array.from(shown(all, answers));
  assert.deepEqual(use({ first: "One", branch: false }), ["first", "branch", "leaf", "always"]);
  assert.deepEqual(use({ first: "Three" }), ["first", "branch", "always"]);
  assert.deepEqual(use({ first: "Three", branch: "false" }), ["first", "branch", "always"]);
  assert.deepEqual(use({ first: "Two", branch: false }), ["first", "always"]);
  assert.deepEqual(use(Object.create({ first: "One" })), ["first", "always"]);
});
test("extension properties on earlier immutable templates cannot hide original answers", () => {
  assert.equal(shown(fields({ fields: all }), {}).size, 4);
  assert.equal(shown(fields({ fields: all, conditions_version: 1 }), {}).size, 2);
  assert.ok(all[1].show_if);
});
