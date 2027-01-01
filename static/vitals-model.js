"use strict";
const vitalModel = (() => {
  function effective(history) {
    const replaced = new Set(history.map((r) => r.supersedes_id).filter(Boolean));
    return history.filter((r) => !replaced.has(r.id) && r.status === "signed").sort(byTime);
  }
  function byTime(a, b) {
    return (b.service_date + b.time).localeCompare(a.service_date + a.time) || b.id - a.id;
  }
  function trends(list, key) {
    const keys = key === "pressure" ? ["systolic", "diastolic"] : [key];
    const entries = list
      .filter((r) => keys.every((k) => r.readings[k]))
      .sort(byTime)
      .reverse();
    if (!entries.length) return null;
    const points = entries.map((r) => {
      const phase = Date.parse(`${r.service_date}T${r.time || "00:00"}:00Z`);
      return {
        id: r.id,
        stamp: `${r.service_date} ${r.time || "time unknown"}`,
        phase,
        values: keys.map((k) => r.readings[k].metric_value),
        original: keys.map((k) => r.readings[k].value).join("/") + " " + r.readings[keys[0]].unit,
      };
    });
    const unit = entries[0].readings[keys[0]].metric_unit;
    const all = points.flatMap((p) => p.values);
    let low = Infinity,
      high = -Infinity;
    for (const v of all) {
      low = Math.min(low, v);
      high = Math.max(high, v);
    }
    // Round the axis ticks independently of the stored measurement precision.
    const target = Math.max(
      0.001,
      high === low ? Math.max(0.5, Math.abs(low) * 0.02) : (high - low) / 4,
    );
    const magnitude = 10 ** Math.floor(Math.log10(target));
    const step = ([1, 2, 2.5, 5, 10].find((n) => n * magnitude >= target) || 10) * magnitude;
    const bottom = Math.max(low >= 0 ? 0 : -Infinity, Math.floor(low / step - 0.08) * step);
    const top = Math.ceil(high / step + 0.08) * step;
    const ticks = Math.max(1, Math.round((top - bottom) / step));
    const start = points[0].phase,
      end = points.at(-1).phase;
    const graph = points.map((p, i) => ({
      ...p,
      x:
        start === end
          ? points.length === 1
            ? 0.5
            : i / (points.length - 1)
          : (p.phase - start) / (end - start),
      y: p.values.map((v) => 1 - (v - bottom) / (top - bottom)),
    }));
    return { bottom, top, ticks, unit, keys, low, high, points: graph };
  }
  return Object.freeze({ byTime, effective, trends });
})();
if (typeof module !== "undefined") module.exports = vitalModel;
