"use strict";
const test = require("node:test"),
  assert = require("node:assert/strict");
const M = require("../static/perio-model.js"),
  P = require("../static/perio-path-model.js"),
  C = require("../static/perio-commands.js");
const work = (teeth = []) => ({ patient_id: 1, id: 5, status: "draft", teeth });
const setup = (extra = {}, from = 1, to = 32) => P.make({ ...P.presets[1], ...extra }, from, to);
const code = (s) => `${s.pos.tooth}.${s.pos.site}.${P.label(s.key)}`;
test("personal paths keep anatomical site names while reversing passes and grouping fields", () => {
  const chart = setup();
  assert.deepEqual(
    chart.steps.filter((_, i) => i % 2 === 0).map((s) => s.pos),
    M.order,
  );
  assert.equal(new Set(chart.steps.map(code)).size, 384);
  for (const group of Object.keys(P.names)) {
    const all = setup({ group, keys: M.keys });
    assert.equal(all.steps.length, 192 * 8 - 48);
    assert.equal(new Set(all.steps.map(code)).size, all.steps.length);
  }
  const sample = (group) => setup({ passes: ["ub-", "ul+"], group }, 8, 9).steps.map(code);
  assert.deepEqual(sample("site").slice(0, 4), [
    "9.DB.Depth",
    "9.DB.Margin",
    "9.B.Depth",
    "9.B.Margin",
  ]);
  assert.deepEqual(sample("tooth").slice(0, 5), [
    "9.DB.Depth",
    "9.B.Depth",
    "9.MB.Depth",
    "9.DB.Margin",
    "9.B.Margin",
  ]);
  assert.deepEqual(sample("surface").slice(5, 7), ["8.DB.Depth", "9.DB.Margin"]);
  assert.deepEqual(sample("round").slice(5, 8), ["8.DB.Depth", "8.DL.Depth", "8.L.Depth"]);
  assert.equal(setup({ sites: "outer" }).steps.length, 256);
  assert.equal(setup({ sites: "center" }).steps.length, 128);
  for (const args of [
    [{}, 32, 2],
    [{}, 0, 1],
    [{ passes: ["ul-"], keys: ["mgj_mm"] }],
    [{ passes: ["ub+"] }, 19, 23],
  ])
    assert.throws(() => setup(...args));
});
test("pause at the end, skip existing zero and false, review backwards, react to changes of tooth status", () => {
  const t = M.empty(1);
  Object.assign(
    t.sites.find((x) => x.site === "B"),
    { probing_depth_mm: 0, bleeding: false },
  );
  const w = work([
    t,
    { ...M.empty(2), implant: true },
    { tooth: "3", missing: true, sites: [] },
    { tooth: "4", skip_reason: "test", sites: [] },
  ]);
  const g = setup(
    {
      passes: ["ub+"],
      sites: "center",
      exclude_implants: true,
      keys: ["probing_depth_mm", "bleeding"],
    },
    1,
    5,
  );
  let s = { work: w, ...P.start(w, g) };
  assert.equal(code(s), "5.B.Depth");
  assert.equal(P.status(s).remaining, 2);
  assert.equal(P.status(s).total, 4);
  assert.equal(code(P.advance(s, -1)), "1.B.Bleeding");
  assert.throws(() => P.tooth(s, "3"));
  assert.throws(() => P.select(s, { tooth: "2", site: "B" }, "bleeding"));
  s = { ...s, ...P.next(s) };
  assert.equal(code(s), "5.B.Bleeding");
  s = { ...s, ...P.next(s) };
  assert.ok(s.ended);
  assert.equal(P.advance(s, 1), null);
  assert.equal(code(P.advance(s, -1)), code(s));
  const added = { ...s, work: work([t]) };
  assert.equal(P.status(added).total, 10);
  assert.equal(code(P.start(added.work, g)), "2.B.Depth");
  const done = setup({ ...g.path }, 1, 1);
  assert.throws(() => P.start(w, done), /filled/);
  assert.equal(P.status({ work: w, ...P.start(w, done, false) }).remaining, 0);
  const prior = { ...s, ended: false, work: work([t, { tooth: "5", missing: true, sites: [] }]) };
  assert.equal(code(P.advance(prior, -1)), "4.B.Bleeding");
});
test("guided voice phrases keep labels explicit, reject a partial group and protect a finished path", () => {
  const w = work(),
    guide = setup({ passes: ["ub+"], sites: "center" }, 1, 2);
  const start = { work: w, ...P.start(w, guide) };
  assert.throws(() => C.input(start, "three two"), /values/i);
  assert.throws(() => C.input(start, "margin two"), /Depth/);
  assert.throws(() => C.input(start, "values 3 minus 1 4 minus 21"));
  assert.equal(start.work.teeth.length, 0);
  const one = C.input(start, "values three minus one").next;
  assert.equal(code(one), "2.B.Depth");
  assert.equal(M.at(one.work, "1", "B").probing_depth_mm, 3);
  assert.equal(M.at(one.work, "1", "B").gingival_margin_mm, -1);
  assert.throws(() => C.input(one, "values 2 0 1"), /final/i);
  assert.throws(() => C.input(one, "tooth 3"));
  const end = C.input(one, "values 2 0").next;
  assert.equal(end.ended, true);
  assert.equal(P.status(end).remaining, 0);
  assert.throws(() => C.input(end, "values 2"));
  const prior = C.input(end, "previous").next;
  assert.equal(code(prior), "2.B.Margin");
  assert.equal(code(C.input(prior, "previous").next), "2.B.Depth");
  const flagPath = setup(
    { passes: ["ub+"], keys: ["bleeding", "suppuration"], sites: "center" },
    1,
    1,
  );
  const flags = C.input({ work: w, ...P.start(w, flagPath) }, "values yes no").next;
  assert.equal(flags.ended, true);
  assert.equal(M.at(flags.work, "1", "B").suppuration, false);
});
