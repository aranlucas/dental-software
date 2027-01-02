"use strict";
const t = require("node:test"),
  assert = require("node:assert/strict"),
  G = require("../static/perio-graphic-model.js"),
  M = require("../static/perio-model.js");
const ex = (id, values = [1, 2, 3]) => {
  const tooth = M.empty(1);
  for (const [i, s] of ["DB", "B", "MB"].entries())
    Object.assign(
      tooth.sites.find((p) => p.site === s),
      {
        probing_depth_mm: values[i],
        gingival_margin_mm: -1,
        bleeding: i === 0 ? false : i === 1 ? null : true,
      },
    );
  return {
    patient_id: 7,
    id,
    status: "final",
    margin_convention: "coronal_positive",
    exam_date: "2026-04-0" + id,
    teeth: [tooth],
  };
};
t("all four graphic rows align the same patient sides and include every unique site", () => {
  const rows = G.sections.map((p) => G.positions(p));
  assert.equal(new Set(rows.flat().map((x) => x.tooth + "." + x.site)).size, 192);
  assert.deepEqual(
    rows.map((a) => a[0]),
    [
      { tooth: "1", site: "DB" },
      { tooth: "1", site: "DL" },
      { tooth: "32", site: "DL" },
      { tooth: "32", site: "DB" },
    ],
  );
  assert.deepEqual(
    rows.map((a) => a.at(-1)),
    [
      { tooth: "16", site: "DB" },
      { tooth: "16", site: "DL" },
      { tooth: "17", site: "DL" },
      { tooth: "17", site: "DB" },
    ],
  );
  assert.deepEqual(
    rows[2].slice(21, 27).map((p) => p.site),
    ["DL", "L", "ML", "ML", "L", "DL"],
  );
});
t("break paths at blank measurements, count false flags, and compare only matched sites", () => {
  const chart = G.chart(
    [ex(3, [0, null, 20]), ex(2), ex(1, [0, null, null])],
    "probing_depth_mm",
    "bleeding",
  );
  assert.deepEqual(chart.summary[0], {
    readings: 2,
    paired: 2,
    changed: 0,
    trueFlags: 1,
    recordedFlags: 2,
  });
  assert.equal(chart.summary[1].changed, 2);
  assert.equal(chart.summary[2].paired, 1);
  assert.equal(chart.summary[2].changed, 0);
  assert.equal(chart.rows[0].series[0].length, 2);
  assert.equal(chart.rows[0].series[1].length, 1);
  assert.deepEqual(
    chart.rows[0].sites.slice(0, 3).map((s) => s.flags[0]),
    [false, null, true],
  );
  assert.equal(chart.rows[0].series[0][0][0].y, chart.rows[0].zero);
  assert.ok(chart.rows[0].series[0][1][0].y < chart.rows[0].zero);
});
t(
  "margin and attachment plots retain signs, suppress unknown conventions and never link across inactive teeth",
  () => {
    const a = ex(3, [20, 0, 3]),
      b = ex(2),
      c = ex(1);
    delete b.margin_convention;
    c.teeth[0].missing = true;
    a.teeth[0].sites.find((s) => s.site === "DB").gingival_margin_mm = -20;
    a.teeth[0].sites.find((s) => s.site === "B").gingival_margin_mm = 20;
    const v = G.chart([a, b, c], "cal", "plaque");
    assert.deepEqual(v.rows[0].sites[0].readings, [40, null, null]);
    assert.equal(v.rows[0].sites[1].readings[0], -20);
    assert.equal(v.summary[1].paired, 0);
    assert.equal(v.summary[2].readings, 0);
    assert.equal(v.axis.min, -20);
    assert.equal(v.axis.max, 40);
    const gm = G.chart([a, b], "gingival_margin_mm", "bleeding");
    assert.equal(gm.summary[1].readings, 0);
    assert.ok(gm.rows[0].series[0][0][0].y < gm.rows[0].zero);
    assert.ok(G.ordinate(-20, "gingival_margin_mm", gm.axis, false) > gm.rows[2].zero);
  },
);
t("only earlier signed examinations of the current patient can become comparison layers", () => {
  const a = ex(3),
    b = ex(2);
  for (const invalid of [{ ...b, patient_id: 88 }, { ...b, status: "draft" }, ex(4), a])
    assert.throws(() => G.chart([a, invalid], "cal", "plaque"));
  assert.throws(() => G.chart([a, b, b], "cal", "plaque"));
  assert.throws(() => G.chart([a], "invalid", "bleeding"));
});
