"use strict";
// A group's distinct patients and ratio denominators are calculated from
// its component facts. Summing the office ratios would overweight small sites.
const enamelRegions = ((M) => {
  const measures = {
    production: ["Net production", "money"],
    collections: ["Net collections", "money"],
    completed: ["Completed visits", "count"],
    patients: ["Patients seen", "count"],
    first: ["First visits", "count"],
    perVisit: ["Production per visit", "money"],
    collectionRate: ["Collections / production", "percent"],
    forecast: ["Booked fees", "money"],
    scheduled: ["Open visits", "count"],
    broken: ["Broken visits", "count"],
    cancelled: ["Cancelled visits", "count"],
    pending: ["Awaiting confirmation", "count"],
    utilization: ["Chair utilization", "percent"],
    open: ["Published hours", "hours"],
    used: ["Used hours", "hours"],
    available: ["Unused hours", "hours"],
    outside: ["Outside hours", "hours"],
    perHour: ["Production per open hour", "money"],
    productionGoal: ["Production goal", "money"],
    collectionsGoal: ["Collection goal", "money"],
    visitsGoal: ["Visit goal", "count"],
  };
  function active(rows) {
    const replaced = new Set(rows.map((r) => r.previous_id));
    return rows.filter((r) => r.active && !replaced.has(r.id));
  }
  const ratio = (n, d, m = 1) => (d > 0 ? (n * m) / d : null);
  const nullable = (n) => (n === null ? null : Math.round(n));
  const round = (v) => Number(v.toFixed(2));
  function calculate(facts, chairs, goals, allProviders) {
    const s = M.sum(facts),
      patients = new Set(facts.filter((v) => v.completed).map((v) => v.patient)).size;
    const occupancy = { used: 0, open: 0, outside: 0 };
    for (const r of chairs) {
      for (const key of Object.keys(occupancy)) {
        if (
          !Number.isSafeInteger(r[key]) ||
          r[key] < 0 ||
          !Number.isSafeInteger(occupancy[key] + r[key])
        )
          throw Error("Check the room capacity totals.");
        occupancy[key] += r[key];
      }
    }
    const { used, open, outside } = occupancy;
    const goal = (k) =>
      goals.length && goals.every((g) => !g.missing.length && g[k] > 0)
        ? goals.reduce((total, g) => total + g[k], 0)
        : null;
    return {
      ...s,
      pending: s.unconfirmed,
      patients,
      perVisit: nullable(ratio(s.production, s.completed)),
      collectionRate: ratio(s.collections, s.production, 100),
      utilization: allProviders ? ratio(used, open, 100) : null,
      available: allProviders ? open - used : null,
      used: allProviders ? used : null,
      open: allProviders ? open : null,
      outside: allProviders ? outside : null,
      perHour: allProviders ? nullable(ratio(s.production, open, 3600)) : null,
      productionGoal: goal("production"),
      collectionsGoal: goal("collections"),
      visitsGoal: goal("completed"),
    };
  }
  function comparison(state, scope, chData, location, roomSite) {
    const { from, to, provider, ids, compare } = scope;
    M.check(from, to);
    const previous = M.prior(from, to, compare);
    if (previous) M.check(...previous);
    const offices = new Map(
      (state.office_sites || []).map((s) => [
        s.id,
        { id: s.id, name: s.name, code: s.code, active: !!s.active },
      ]),
    );
    offices.set(0, { id: 0, code: "", name: "Unassigned", active: true });
    const chosen = ids ? new Set(ids) : new Set(offices.keys());
    if (!chosen.size || [...chosen].some((id) => !offices.has(id)))
      throw Error("Select available offices before comparing them.");
    const records = M.sources(state, location).filter((r) => !provider || r.provider === provider);
    if (records.some((r) => !offices.has(r.site)))
      throw Error("A source references an unknown office. Refresh the practice.");
    const targets = new Map();
    for (const term of state.performance_goals || []) {
      const id = term.scope.site_id;
      if (!chosen.has(id) || term.scope.provider !== (provider || "")) continue;
      if (!targets.has(id)) targets.set(id, new Map());
      targets.get(id).set(term.month, term);
    }
    function goalFor(id, a, z) {
      const byMonth = targets.get(id) || new Map();
      const terms = [...byMonth.values()];
      const result = M.targets(terms, { site_id: id, provider: provider || "" }, a, z);
      for (const entry of terms) {
        if (entry.month > z || M.shift(entry.month, 1) <= a) continue;
        for (const k of ["production", "collections", "completed"]) {
          if (!entry[k === "completed" ? k : k + "_cents"]) result[k] = null;
        }
      }
      return result;
    }
    function range(span, index) {
      const [a, z] = span;
      const all = M.period(records, a, z).filter((f) => chosen.has(f.site));
      const slots = (chData[index] || [])
        .map((r) => ({ ...r, site: roomSite(r.room, r.day) || 0 }))
        .filter((r) => chosen.has(r.site));
      const grouped = (items) => {
        const result = new Map();
        for (const item of items) {
          if (!result.has(item.site)) result.set(item.site, []);
          result.get(item.site).push(item);
        }
        return result;
      };
      const byOffice = grouped(all),
        chairs = grouped(slots);
      const goals = new Map([...chosen].map((id) => [id, goalFor(id, a, z)]));
      // Empty, unassigned activity should not suppress real office targets.
      const goalIds = [...chosen].filter(
        (id) => id !== 0 || byOffice.has(0) || chairs.has(0) || chosen.size === 1,
      );
      const total = calculate(
        all,
        slots,
        goalIds.map((id) => goals.get(id)),
        !provider,
      );
      const results = new Map();
      for (const id of chosen) {
        const facts = byOffice.get(id) || [],
          occupancy = chairs.get(id) || [],
          goal = goals.get(id);
        results.set(id, {
          facts,
          occupancy,
          goal,
          total: calculate(facts, occupancy, [goal], !provider),
        });
      }
      return { total, results, all };
    }
    const current = range([from, to], 0),
      prior = previous ? range(previous, 1) : null;
    const rows = [...chosen].map((id) => {
      const now = current.results.get(id),
        before = prior?.results.get(id);
      return { ...offices.get(id), now, prior: before };
    });
    return {
      rows,
      span: [from, to],
      previous,
      total: current.total,
      prior: prior?.total,
      records: current.all,
    };
  }
  function order(rows, metric, ascending = false) {
    return rows.slice().sort((a, b) => {
      const left = a.now.total[metric],
        right = b.now.total[metric];
      if (left === null && right !== null) return 1;
      if (right === null && left !== null) return -1;
      return (ascending ? 1 : -1) * (left - right) || a.name.localeCompare(b.name) || a.id - b.id;
    });
  }
  const delta = (n, p) => (Number.isFinite(n) && Number.isFinite(p) ? n - p : null);
  const exportValue = (key, v) =>
    Number.isFinite(v)
      ? measures[key][1] === "hours"
        ? round(v / 3600)
        : measures[key][1] === "money"
          ? round(v / 100)
          : round(v)
      : "";
  return { active, comparison, measures, order, delta, exportValue };
})(typeof module === "object" && module.exports ? require("./metrics.js") : enamelMetrics);
if (typeof module === "object" && module.exports) module.exports = enamelRegions;
