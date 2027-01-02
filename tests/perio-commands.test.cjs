"use strict";
const test = require("node:test"),
  assert = require("node:assert/strict"),
  M = require("../static/perio-model.js"),
  C = require("../static/perio-commands.js");
const initial = () => ({
  work: { status: "draft", teeth: [], patient_id: 1, id: 7, revision: 1 },
  pos: M.order[0],
  key: M.keys[0],
});
const at = (s, n, site, key = M.keys[0]) => M.at(s.work, String(n), site)?.[key];
const run = (s, ...phrases) => phrases.reduce((prev, q) => C.input(prev, q).next, s);
test("review a phrase as one change, bypass skipped teeth and follow chart side order from tooth 1 to 32", () => {
  const s = initial();
  s.work.teeth.push(
    { ...M.empty(2), skip_reason: "deferred", sites: [] },
    { ...M.empty(3), missing: true, sites: [] },
  );
  const r = C.input(s, "Depth two, three, twelve, 0.");
  assert.equal(r.changes.length, 4);
  assert.deepEqual(r.next.pos, { tooth: "4", site: "B" });
  assert.equal(at(r.next, 1, "DB"), 2);
  assert.equal(at(r.next, 1, "B"), 3);
  assert.equal(at(r.next, 1, "MB"), 12);
  assert.equal(at(r.next, 4, "DB"), 0);
  assert.equal(at(s, 1, "DB"), undefined);
  assert.throws(() => run(s, "tooth 2"));
  assert.throws(() => run(s, "tooth three"));
  const lingual = run(s, "select tooth twenty-nine lingual", "probing depth 2 1 3");
  assert.equal(at(lingual, 29, "DL"), 2);
  assert.equal(at(lingual, 29, "ML"), 3);
  assert.deepEqual(lingual.pos, { tooth: "28", site: "DL" });
  assert.equal(run(s, "go to tooth thirty two", "site mesial buccal").pos.site, "MB");
  assert.equal(run(s, "next tooth").pos.tooth, "4");
  assert.equal(run(r.next, "previous tooth").pos.tooth, "1");
});
test("keep zero, an explicit negative, a clear and an unrecorded flag distinct", () => {
  const init = initial(),
    flag = run(init, "mark bleeding", "no plaque", "mobility 0", "furcation two");
  assert.equal(at(flag, 1, "DB", "plaque"), false);
  assert.equal(at(flag, 1, "DB", "bleeding"), true);
  assert.equal(M.find(flag.work, 1).mobility, 0);
  assert.equal(M.find(flag.work, 1).furcation, 2);
  const s = run(
    flag,
    "margin minus three negative one 0",
    "tooth 1",
    "bleeding no yes no",
    "tooth 1",
    "clear plaque",
    "furcation clear",
  );
  assert.deepEqual(
    ["DB", "B", "MB"].map((site) => at(s, 1, site, M.keys[1])),
    [-3, -1, 0],
  );
  assert.deepEqual(
    ["DB", "B", "MB"].map((site) => at(s, 1, site, "bleeding")),
    [false, true, false],
  );
  assert.equal(at(s, 1, "DB", "plaque"), null);
  assert.equal(C.difference(init.work, s.work).length, 7);
  assert.ok(
    C.difference(flag.work, s.work).some(
      (r) => r.before === false && r.key === "plaque" && r.after === null,
    ),
  );
  assert.equal(C.input(s, "stop listening").action, "pause");
  assert.equal(C.input(s, "read back").action, "read");
  assert.equal(C.input(s, "undo last").action, "undo");
});
test("ignore no words and refuse an entire unsafe or ambiguous group without partial edits", () => {
  const s = run(initial(), "3 4 3");
  const snapshot = structuredClone(s);
  for (const q of [
    "",
    "2 maybe 3",
    "2 2 21",
    "3.5",
    "3,5",
    "222",
    "clear all",
    "two three plus",
    "two hundred five",
    "tooth 33",
    "tooth 1 2",
    "tooth 0",
    "tooth 5 back",
    "tooth",
    "-3",
    "depth 2 minus 1",
    "margin -21",
    "negative",
    "bleeding 1",
    "no mobility",
    "mobility 4",
    "furcation minus 1",
    "yes",
    "save",
    "sign exam",
    "three ".repeat(13),
    "bleeding yes and no",
  ]) {
    assert.throws(() => C.input(s, q), q);
    assert.deepEqual(s, snapshot);
  }
  assert.throws(() => run({ ...s, work: { ...s.work, status: "signed" } }, "4"));
});
test("retain all 192 readings, stop at the last site and never wrap implicitly", () => {
  const start = initial(),
    phrase = "3 4 3 3 2 3 3 4 3 3 2 3",
    s = run(start, ...Array(16).fill(phrase));
  assert.equal(M.summary(s.work).stats.probing_depth_mm.count, 192);
  assert.equal(s.ended, true);
  assert.deepEqual(s.pos, M.order.at(-1));
  assert.throws(() => run(s, "0"));
  const back = run(s, "previous");
  assert.equal(back.ended, false);
  assert.throws(() => run(back, "3 4"));
  assert.equal(C.difference(start.work, s.work).length, 192);
  const replaced = run(back, "4");
  const diff = C.difference(s.work, replaced.work);
  assert.equal(diff.length, 1);
  assert.equal(diff[0].before, 3);
  assert.equal(diff[0].after, 4);
});
test("junction and site grades follow their own bounds and differ from tooth-level furcation", () => {
  const s = run(initial(), "tooth 16 DB", "m g j zero 20");
  assert.equal(at(s, 16, "DB", "mgj_mm"), 0);
  assert.equal(at(s, 17, "DB", "mgj_mm"), 20);
  assert.deepEqual(s.pos, { tooth: "17", site: "B" });
  assert.throws(() => run(s, "tooth 16 lingual"));
  const r = run(s, "junction five", "site grade two", "furcation one", "site furcation 0");
  assert.equal(M.find(r.work, 17).furcation, null);
  assert.equal(M.find(r.work, 18).furcation, 1);
  assert.equal(at(r, 17, "MB", "furcation_grade"), 2);
  assert.equal(at(r, 18, "DB", "furcation_grade"), 0);
  assert.equal(at(r, 17, "B", "mgj_mm"), 5);
  assert.throws(() => run(r, "mark grade"));
  assert.throws(() => run(r, "mark mgj"));
  assert.throws(() => run(r, "grade yes"));
  assert.throws(() => run(s, "grade 1 4"));
  assert.equal(at(s, 17, "B", "furcation_grade"), null);
  assert.equal(C.title("furcation_grade"), "Site grade");
  assert.equal(C.difference(initial().work, r.work).length, 6);
  const lingual = run(s, "depth", "tooth 16 lingual");
  assert.throws(() => run(lingual, "junction"));
  assert.throws(() => run(lingual, "mucogingival junction zero"));
});
