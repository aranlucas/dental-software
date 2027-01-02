"use strict";
// One source for entry, comparison, printing and export. An unrecorded
// measurement is distinct from zero. A flag can be unrecorded, no or yes.
const perioModel = (() => {
  const keys = [
    "probing_depth_mm",
    "gingival_margin_mm",
    "bleeding",
    "suppuration",
    "plaque",
    "calculus",
    "mgj_mm",
    "furcation_grade",
  ];
  const flags = keys.slice(2, 6);
  const allowed = (pos, key) => key !== "mgj_mm" || +pos.tooth > 16 || pos.site.endsWith("B");
  const names = [
    "Depth",
    "Margin",
    "Bleeding",
    "Suppuration",
    "Plaque",
    "Calculus",
    "MGJ",
    "Site grade",
  ];
  const sites = ["MB", "B", "DB", "ML", "L", "DL"];
  const numbers = Array.from({ length: 32 }, (_, i) => String(i + 1));
  const empty = (number) => ({
    tooth: String(number),
    mobility: null,
    furcation: null,
    missing: false,
    implant: false,
    sites: sites.map((site) => ({ site, ...Object.fromEntries(keys.map((k) => [k, null])) })),
  });
  const inactive = (t) => !!(t?.missing || t?.skip_reason);
  const find = (e, n) => e?.teeth.find((t) => t.tooth === String(n));
  const at = (e, n, site) => find(e, n)?.sites.find((s) => s.site === site);
  const cal = (exam, site) =>
    exam?.margin_convention === "coronal_positive" &&
    site?.probing_depth_mm != null &&
    site?.gingival_margin_mm != null
      ? site.probing_depth_mm - site.gingival_margin_mm
      : null;
  const number = (n) => typeof n === "number";
  const delta = (a, z) => (number(a) && number(z) ? z - a : null);
  const name = (n) => (n == null ? "—" : typeof n === "boolean" ? (n ? "Yes" : "No") : String(n));
  function summary(exam) {
    const stats = Object.fromEntries([...keys, "cal"].map((k) => [k, { count: 0, sum: 0 }]));
    let missing = 0,
      skipped = 0,
      present = 0,
      full = 0,
      implants = 0;
    for (const t of exam.teeth) {
      if (t.missing) {
        missing++;
        continue;
      }
      if (t.skip_reason) {
        skipped++;
        continue;
      }
      present++;
      if (t.implant) implants++;
      if (t.sites.length === 6 && t.sites.every((s) => number(s.probing_depth_mm))) full++;
      for (const s of t.sites) {
        for (const [key, stat] of Object.entries(stats)) {
          const v = key === "cal" ? cal(exam, s) : s[key];
          if (v == null) continue;
          stat.count++;
          stat.sum += Number(v);
        }
      }
    }
    return {
      stats,
      missing,
      skipped,
      present,
      full,
      implants,
      available: (32 - missing - skipped) * 6,
    };
  }

  // Organize the actual recorded values by Universal tooth ranges.
  // These descriptive rows are independent from all screening scores.
  function sextants(exam) {
    return [
      ["Upper right", 1, 5],
      ["Upper anterior", 6, 11],
      ["Upper left", 12, 16],
      ["Lower right", 28, 32],
      ["Lower anterior", 22, 27],
      ["Lower left", 17, 21],
    ].map(([label, first, last]) => {
      const teeth = numbers
        .slice(first - 1, last)
        .map((n) => find(exam, n))
        .filter((t) => !inactive(t));
      const sites = teeth.flatMap((t) => t?.sites || []);
      const recorded = sites.map((s) => s.probing_depth_mm).filter(number);
      const flags = sites.filter((s) => typeof s.bleeding === "boolean");
      return {
        label,
        first,
        last,
        eligible: 6 * teeth.length,
        count: recorded.length,
        low: recorded.length ? Math.min(...recorded) : null,
        high: recorded.length ? Math.max(...recorded) : null,
        mean: recorded.length ? recorded.reduce((sum, x) => sum + x, 0) / recorded.length : null,
        flags: flags.length,
        bleeding: flags.filter((s) => s.bleeding).length,
      };
    });
  }
  function series(exam, base) {
    if (!exam?.patient_id || (base && exam.patient_id !== base.patient_id))
      throw Error("Compare exams for one patient.");
    const lines = [];
    for (const n of numbers) {
      const t = find(exam, n),
        u = find(base, n);
      if (!t && !u) continue;
      for (const site of sites) {
        const before = at(base, n, site),
          after = at(exam, n, site),
          changes = {};
        if (!before && !after) continue;
        for (const k of keys) {
          const a = before?.[k],
            z = after?.[k];
          changes[k] =
            k === "gingival_margin_mm" &&
            (!exam.margin_convention || base?.margin_convention !== exam.margin_convention)
              ? null
              : delta(a, z);
        }
        changes.cal = delta(cal(base, before), cal(exam, after));
        lines.push({ tooth: n, site, before, after, changes });
      }
    }
    return lines;
  }
  // Each face in clinical entry order, followed by the opposite face
  // traversed in reverse. The ordering is separate from the stored site IDs.
  const sequence = ["B", "L"].map((face) =>
    numbers.flatMap((n) => {
      const order = face === "B" ? ["DB", "B", "MB"] : ["DL", "L", "ML"];
      const reverse = (Number(n) - 1) % 16 > 7;
      return (reverse ? order.toReversed() : order).map((site) => ({ tooth: n, site }));
    }),
  );
  const order = [];
  for (const start of [0, 48]) {
    order.push(
      ...sequence[0].slice(start, start + 48),
      ...sequence[1].slice(start, start + 48).reverse(),
    );
  }
  function step(e, position, amount, loop = false, key) {
    const i = order.findIndex((p) => p.tooth === position.tooth && p.site === position.site);
    if (i < 0 || ![1, -1].includes(amount)) return null;
    for (let j = 1; j <= order.length; j++) {
      const index = i + j * amount;
      if (!loop && (index < 0 || index >= order.length)) return null;
      const pos = order[(index + order.length) % order.length];
      if (!inactive(find(e, pos.tooth)) && allowed(pos, key)) return pos;
    }
    return null;
  }
  function entry(e, pos, key, value) {
    if (
      e.status !== "draft" ||
      !numbers.includes(pos.tooth) ||
      !sites.includes(pos.site) ||
      !keys.includes(key)
    )
      throw Error("Select a site on a draft exam.");
    const t = find(e, pos.tooth) || empty(pos.tooth);
    if (inactive(t)) throw Error("Choose a present tooth.");
    if (!allowed(pos, key))
      throw Error("MGJ is available on upper buccal and lower buccal or lingual sites.");
    if (
      value !== null &&
      (flags.includes(key)
        ? typeof value !== "boolean"
        : !Number.isInteger(value) ||
          value < (key === "gingival_margin_mm" ? -20 : 0) ||
          value > (key === "furcation_grade" ? 3 : 20))
    )
      throw Error("Value outside the recorded range.");
    const updated = structuredClone(t);
    updated.sites.find((s) => s.site === pos.site)[key] = value;
    return updated;
  }
  function csv(exams) {
    const header = [
      "Patient",
      "Exam",
      "Date",
      "Status",
      "Revision",
      "Provider",
      "Corrects",
      "GM convention",
      "Tooth",
      "Missing",
      "Skip reason",
      "Implant",
      "Mobility",
      "Furcation",
      "Site",
      ...names,
      "CAL",
    ];
    const result = [header];
    for (const e of exams) {
      for (const t of e.teeth) {
        for (const s of t.sites.length ? t.sites : [null]) {
          result.push([
            e.patient_id,
            e.id,
            e.exam_date,
            e.status,
            e.revision,
            e.provider,
            e.corrects_id || "",
            e.margin_convention || "",
            t.tooth,
            name(t.missing),
            t.skip_reason || "",
            name(t.implant),
            name(t.mobility),
            name(t.furcation),
            s?.site || "",
            ...keys.map((k) => name(s?.[k])),
            name(cal(e, s)),
          ]);
        }
      }
    }
    return result;
  }
  return {
    keys,
    names,
    flags,
    allowed,
    sites,
    numbers,
    empty,
    find,
    at,
    inactive,
    cal,
    delta,
    name,
    summary,
    sextants,
    series,
    order,
    step,
    entry,
    csv,
  };
})();
if (typeof module === "object" && module.exports) module.exports = perioModel;
