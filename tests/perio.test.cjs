"use strict";
const test = require("node:test"),
  assert = require("node:assert/strict"),
  m = require("../static/perio-model.js");
const exam = (data = {}) => ({
  patient_id: 4,
  id: 7,
  status: "draft",
  teeth: [],
  margin_convention: "coronal_positive",
  ...data,
});
const first = { tooth: "1", site: "DB" };
test("Entry path covers each named site exactly once even when travel reverses", () => {
  assert.equal(m.order.length, 192);
  assert.equal(new Set(m.order.map((p) => p.tooth + p.site)).size, 192);
  assert.deepEqual(m.order[0], first);
  assert.equal(m.step(exam(), first, -1), null);
  assert.equal(m.step(exam(), m.order.at(-1), 1), null);
  assert.deepEqual(m.step(exam(), m.order[47], 1), { tooth: "16", site: "DL" });
  assert.deepEqual(m.step(exam(), m.order[95], 1), { tooth: "17", site: "DB" });
  const skipped = exam({
    teeth: [
      { tooth: "2", missing: true },
      { tooth: "3", skip_reason: "Deferred" },
    ],
  });
  assert.deepEqual(m.step(skipped, m.order[2], 1), { tooth: "4", site: "DB" });
  assert.deepEqual(m.step(skipped, m.order[9], -1), m.order[2]);
  assert.equal(
    m.step(exam({ teeth: m.numbers.map((tooth) => ({ tooth, missing: true })) }), first, 1, true),
    null,
  );
});
test("Derived measurements require both values and an explicit margin reference", () => {
  const site = { probing_depth_mm: 0, gingival_margin_mm: -2 };
  assert.equal(m.cal(exam(), site), 2);
  assert.equal(m.cal(exam(), { ...site, gingival_margin_mm: 1 }), -1);
  assert.equal(m.cal(exam(), { ...site, probing_depth_mm: null }), null);
  assert.equal(m.cal(exam({ margin_convention: null }), site), null);
  assert.equal(m.delta(0, 2), 2);
  assert.equal(m.delta(null, 2), null);
  assert.equal(m.delta(false, true), null);
});
test("Flag percentages exclude unknown responses and count no separately from blank", () => {
  const t = m.empty(7);
  t.sites[0].bleeding = false;
  t.sites[1].bleeding = true;
  t.sites[0].probing_depth_mm = 0;
  t.sites[1].gingival_margin_mm = 1;
  t.sites[1].plaque = false;
  const stats = m.summary(
    exam({ teeth: [t, { tooth: "8", missing: true }, { tooth: "10", skip_reason: "Visit" }] }),
  );
  assert.deepEqual(stats.stats.bleeding, { sum: 1, count: 2 });
  assert.deepEqual(stats.stats.plaque, { sum: 0, count: 1 });
  assert.deepEqual(stats.stats.cal, { sum: 0, count: 0 });
  assert.equal(stats.available, 180);
  assert.equal(stats.stats.probing_depth_mm.count, 1);
  assert.equal(stats.full, 0);
});
test("Entry preserves prior measurements, rejects invalid and excluded sites, never edits a final", () => {
  const e = exam({ teeth: [m.empty(1)] });
  for (const v of [-1, 2.5, 21, "9", false]) assert.throws(() => m.entry(e, first, m.keys[0], v));
  assert.throws(() => m.entry(e, first, "suppuration", 1));
  assert.throws(() => m.entry({ ...e, status: "final" }, first, m.keys[0], 3));
  assert.throws(() =>
    m.entry(exam({ teeth: [{ tooth: "1", missing: true }] }), first, m.keys[0], 3),
  );
  const copy = m.entry(e, first, "gingival_margin_mm", -20);
  assert.equal(m.at(e, "1", "DB").gingival_margin_mm, null);
  const after = m.entry(exam({ teeth: [copy] }), first, "calculus", false);
  const s = m.at(exam({ teeth: [after] }), "1", "DB");
  assert.equal(s.calculus, false);
  assert.equal(s.gingival_margin_mm, -20);
});
test("Series compares named sites across different tooth and site order, and CSV preserves omissions", () => {
  const a = m.entry(exam(), first, m.keys[0], 1);
  a.sites.reverse();
  const z = m.entry(exam(), first, m.keys[0], 0);
  const baseline = exam({ teeth: [a, m.empty(3)] });
  const current = exam({ teeth: [{ tooth: "2", missing: true, sites: [] }, z] });
  const lines = m.series(current, baseline);
  assert.equal(lines.find((l) => l.tooth === "1" && l.site === "DB").changes.probing_depth_mm, -1);
  assert.equal(lines.find((l) => l.tooth === "3").changes.probing_depth_mm, null);
  assert.throws(() => m.series(current, { ...baseline, patient_id: 5 }));
  const csv = m.csv([current]);
  assert.equal(csv.length, 8);
  assert.equal(csv[1][9], "Yes");
  assert.equal(csv.find((l) => l[14] === "DB")[15], "0");
});
