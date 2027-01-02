"use strict";
const { test } = require("node:test");
const assert = require("node:assert/strict");
const M = require("../static/tooth-numbering.js");
const standard =
  "1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19 20 21 22 23 24 25 26 27 28 29 30 31 32 A B C D E F G H I J K L M N O P Q R S T".split(
    " ",
  );
const chart = {
  fdi: "18 17 16 15 14 13 12 11 21 22 23 24 25 26 27 28 38 37 36 35 34 33 32 31 41 42 43 44 45 46 47 48 55 54 53 52 51 61 62 63 64 65 75 74 73 72 71 81 82 83 84 85",
  palmer:
    "UR8 UR7 UR6 UR5 UR4 UR3 UR2 UR1 UL1 UL2 UL3 UL4 UL5 UL6 UL7 UL8 LL8 LL7 LL6 LL5 LL4 LL3 LL2 LL1 LR1 LR2 LR3 LR4 LR5 LR6 LR7 LR8 URE URD URC URB URA ULA ULB ULC ULD ULE LLE LLD LLC LLB LLA LRA LRB LRC LRD LRE",
  haderup:
    "8+ 7+ 6+ 5+ 4+ 3+ 2+ 1+ +1 +2 +3 +4 +5 +6 +7 +8 −8 −7 −6 −5 −4 −3 −2 −1 1− 2− 3− 4− 5− 6− 7− 8− 05+ 04+ 03+ 02+ 01+ +01 +02 +03 +04 +05 −05 −04 −03 −02 −01 01− 02− 03− 04− 05−",
};
for (const [key, sequence] of Object.entries(chart)) {
  test(`all permanent and primary ${key} labels map to the correct Universal identity and back`, () => {
    const ids = sequence.split(" ");
    assert.equal(M.entries.length, 52);
    assert.deepEqual(
      standard.map((t) => M.convert(t, key)),
      ids,
    );
    assert.deepEqual(
      ids.map((t) => M.parse(key, " " + t.toLowerCase().replaceAll("−", "-") + " ")),
      standard,
    );
    assert.equal(new Set(ids).size, 52);
  });
}
test("never infer a tooth from an ambiguous number, extra identity or unrecognized system", () => {
  assert.equal(M.parse("fdi", "51"), "E");
  assert.equal(M.parse("universal", "51"), "51");
  assert.equal(M.parse("fdi", "11"), "8");
  assert.equal(M.parse("universal", "11"), "11");
  for (const t of [
    ...Array.from({ length: 32 }, (_, i) => String(i + 51)),
    ...standard.slice(32).map((k) => k + "S"),
  ]) {
    assert.equal(M.parse("universal", t), t);
    assert.equal(M.describe(t), null);
    for (const s of Object.keys(chart)) assert.equal(M.convert(t, s), null);
  }
  for (const [key, value] of [
    ["universal", "00"],
    ["fdi", "19"],
    ["haderup", "+06"],
    ["fdi", "86"],
    ["palmer", "ULF"],
    ["haderup", "0+"],
    ["palmer", "15"],
    ["universal", "T3"],
    ["constructor", "7"],
    ["fdi", 51],
    ["", "11"],
    ["haderup", "1"],
    ["palmer", "LL0"],
  ])
    assert.equal(M.parse(key, value), null);
});
