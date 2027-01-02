"use strict";
const perioGraphicModel = (() => {
  const M = typeof module === "object" && module.exports ? require("./perio-model.js") : perioModel;
  const metrics = {
    probing_depth_mm: "Probing depth",
    gingival_margin_mm: "Gingival margin",
    cal: "Attachment level",
    mgj_mm: "Mucogingival junction",
  };
  const flags = {
    bleeding: "Bleeding",
    plaque: "Plaque",
    suppuration: "Suppuration",
    calculus: "Calculus",
  };
  function value(e, pos, metric) {
    if (!e || M.inactive(M.find(e, pos.tooth))) return null;
    const s = M.at(e, pos.tooth, pos.site);
    if (metric === "cal") return M.cal(e, s);
    if (metric === M.keys[1] && e.margin_convention !== "coronal_positive") return null;
    return s?.[metric] ?? null;
  }
  function earlier(e, base) {
    return (
      base &&
      base.patient_id === e.patient_id &&
      base.status === "final" &&
      base.id !== e.id &&
      (base.exam_date < e.exam_date || (base.exam_date === e.exam_date && base.id < e.id))
    );
  }
  const sections = [
    { key: "ub", heading: "Upper · Buccal", upper: true, lingual: false },
    { key: "ul", heading: "Upper · Lingual", upper: true, lingual: true },
    { key: "ll", heading: "Lower · Lingual", upper: false, lingual: true },
    { key: "lb", heading: "Lower · Buccal", upper: false, lingual: false },
  ];
  // Both faces show the patient's right on the left. M.order takes the
  // lingual return trip in the opposite direction from the buccal pass.
  function positions(part) {
    const start = (part.upper ? 0 : 96) + (part.lingual ? 48 : 0),
      result = M.order.slice(start, start + 48);
    return part.upper === part.lingual ? result.reverse() : result;
  }
  function state(tooth) {
    return !tooth
      ? "Uncharted"
      : tooth.missing
        ? "Missing"
        : tooth.skip_reason
          ? "Skipped"
          : tooth.implant
            ? "Implant"
            : "Present";
  }
  // Measurements are relative to the zero line. Positive margin is
  // coronal, while depth and attachment values increase toward the root.
  function domain(values, metric) {
    const nums = values.filter(Number.isFinite);
    const hi = Math.max(metric === "gingival_margin_mm" ? 4 : 9, ...nums);
    const lo = Math.min(metric === "gingival_margin_mm" ? -8 : 0, ...nums);
    const interval = hi - lo > 25 ? 5 : hi - lo > 9 ? 2 : 1;
    const min = Math.floor(lo / interval) * interval,
      max = Math.ceil(hi / interval) * interval;
    const ticks = [];
    for (let n = min; n <= max; n += interval) ticks.push(n);
    return { min, max, ticks };
  }
  function ordinate(n, metric, axis, upper) {
    const span = axis.max - axis.min;
    const ratio = (n - axis.min) / span;
    const towardsTop = upper !== (metric === "gingival_margin_mm");
    return 14 + (towardsTop ? 1 - ratio : ratio) * 96;
  }
  function chart(exams, metric, flag) {
    const e = exams[0];
    if (
      !e?.patient_id ||
      exams.length > 3 ||
      exams.slice(1).some((x) => !earlier(e, x)) ||
      new Set(exams.map((x) => x.id)).size !== exams.length
    )
      throw Error("Choose distinct earlier final exams for this patient.");
    if (!Object.hasOwn(metrics, metric) || !Object.hasOwn(flags, flag))
      throw Error("Choose a chart measurement and a site flag.");
    const rows = sections.map((part) => {
      const sites = positions(part).map((p, i) => ({
        ...p,
        status: state(M.find(e, p.tooth)),
        x: i * 20 + 10,
        readings: exams.map((x) => value(x, p, metric)),
        flags: exams.map((x) => value(x, p, flag)),
      }));
      return { ...part, sites };
    });
    const axis = domain(
      rows.flatMap((r) => r.sites.flatMap((x) => x.readings)),
      metric,
    );
    for (const row of rows) {
      row.zero = ordinate(0, metric, axis, row.upper);
      row.tickPoints = axis.ticks.map((n) => ({ n, y: ordinate(n, metric, axis, row.upper) }));
      // A break in recorded sites always starts a new segment.
      row.series = exams.map((_, exam) => {
        let line = null;
        const segments = [];
        for (const site of row.sites) {
          const n = site.readings[exam];
          if (n == null) {
            line = null;
            continue;
          }
          if (!line) {
            line = [];
            segments.push(line);
          }
          line.push({ x: site.x, y: ordinate(n, metric, axis, row.upper), n });
        }
        return segments;
      });
    }
    const summary = exams.map((e, i) => {
      const through = rows.flatMap((r) => r.sites);
      const read = through.filter((p) => p.readings[i] != null);
      const common = read.filter((p) => p.readings[0] != null);
      return {
        readings: read.length,
        paired: common.length,
        changed: common.filter((p) => p.readings[0] !== p.readings[i]).length,
        trueFlags: through.filter((p) => p.flags[i] === true).length,
        recordedFlags: through.filter((p) => p.flags[i] != null).length,
      };
    });
    return { metric, flag, axis, rows, summary };
  }
  return { value, earlier, chart, positions, state, sections, metrics, flags, domain, ordinate };
})();
if (typeof module === "object" && module.exports) module.exports = perioGraphicModel;
