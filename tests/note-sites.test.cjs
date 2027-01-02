"use strict";
const test = require("node:test"),
  assert = require("node:assert/strict"),
  M = require("../static/note-sites-model.js");
test("expand mixed dentition in input order, deduplicating direct chart links and respecting reverse selection", () => {
  assert.deepEqual(M.parse("6-8 1 #2 5–3, 2, 7, c-a"), [
    "6",
    "7",
    "8",
    "1",
    "2",
    "5",
    "4",
    "3",
    "C",
    "B",
    "A",
  ]);
  assert.deepEqual(M.parse("TS-RS,51 - 52 J"), ["TS", "SS", "RS", "51", "52", "J"]);
  assert.deepEqual(M.parse(" "), []);
  for (const value of [
    "0",
    "33",
    "3#4",
    "01",
    "U",
    "T-Z",
    "AS-3",
    "A-AS",
    "S-SS",
    "6-",
    "1-2-3",
    "8.A",
    "，",
    "ß",
    "81, 🙂",
    "82-52z",
  ])
    assert.throws(() => M.parse(value), value);
});
test("find notes by an exact tooth or linked procedure, date and either provider with explicit opt-in for general entries", () => {
  const n = {
    tooth_numbers: ["1", "A"],
    secondary_provider: "Example",
    service_date: "2027-01-01",
    context: { services: [{ tooth: "3" }, { tooth: "1" }, { tooth: "" }] },
  };
  assert.deepEqual(M.associated(n), ["1", "A", "3"]);
  const f = { date: n.service_date, provider: "Example", teeth: ["3"] };
  assert.equal(M.matches(n, f), true);
  assert.equal(M.matches(n, { ...f, date: "2027-01-02" }), false);
  assert.equal(M.matches(n, { ...f, teeth: ["13"] }), false);
  assert.equal(M.matches(n, { ...f, provider: "Another" }), false);
  assert.equal(M.matches({}, { teeth: ["13"] }), false);
  assert.equal(M.matches({}, { teeth: ["13"], includeGeneral: true }), true);
  assert.equal(M.matches(n, { ...f, teeth: ["B", "A"] }), true);
});
