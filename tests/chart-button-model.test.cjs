"use strict";
const { test } = require("node:test"),
  assert = require("node:assert/strict");
const { expand, issues, shelf } = require("../static/chart-button-model.js");
const f = { kind: "finding", finding: "fracture" },
  line = { kind: "procedure", code: "X", fee_cents: 100 },
  teeth = [
    { tooth: "A", surfaces: "M" },
    { tooth: "4", surfaces: "OD" },
  ];
test("a mixed button groups per-tooth lines, includes whole-mouth lines once and links the correct findings", () => {
  const lines = [f, { ...line, placement: "mouth" }, { ...line, placement: "tooth" }],
    before = structuredClone(lines);
  const actual = expand(lines, teeth, 2);
  assert.equal(actual.length, 5);
  assert.deepEqual(actual[1], { ...line, tooth: "", surfaces: "" });
  assert.equal(actual[2].finding_line, 2);
  assert.equal(actual[4].finding_line, 5);
  assert.deepEqual(lines, before);
  assert.equal(
    actual.some((l) => "placement" in l),
    false,
  );
  assert.equal(actual[4].surfaces, "OD");
  assert.throws(() => expand(lines, [], 1), /Select/);
  assert.throws(() => expand(lines, teeth, 96), /100/);
});
test("legacy default follows the selection while explicit tooth-only procedures require one", () => {
  assert.deepEqual(expand([line], []), [{ ...line, tooth: "", surfaces: "" }]);
  assert.equal(expand([line], teeth).length, 2);
  assert.throws(() => expand([{ ...line, placement: "tooth" }], []), /Select/);
  assert.deepEqual(expand([{ ...line, placement: "mouth" }], teeth), expand([line], []));
});
test("shelf sorts shared favorites first and flags inactive or revised catalog versions", () => {
  const buttons = [
    { id: 1, status: "active", category: "A" },
    { id: 2, status: "active", favorite: true, category: "B" },
    { id: 3, status: "archived", favorite: true, category: "B" },
  ];
  assert.deepEqual(
    shelf(buttons, "", false).map((v) => v.id),
    [2, 1],
  );
  assert.deepEqual(shelf(buttons, "A", true), []);
  assert.deepEqual(shelf(buttons, "B", true), [buttons[1]]);
  const item = { lines: [line, { ...line, catalog_version_id: 3 }, f] };
  assert.equal(issues(item, [{ code: "X", active: true, id: 3 }]).length, 0);
  for (const v of [[], [{ code: "X", active: false, id: 3 }], [{ code: "X", active: true, id: 4 }]])
    assert.equal(issues(item, v)[0].i, 1);
});
