"use strict";
// Build the report from the staff member's permitted snapshot. Match every
// event to both the visit and its patient so an account can never drift to
// another appointment during grouping.
const checkoutReport = (() => {
  const paymentOutcomes = {
    received: "Patient payment recorded",
    no_balance: "No outstanding balance",
    benefits: "Awaiting benefits",
    installments: "Installment arrangement",
    later: "Collect later",
    declined: "Patient declined",
    not_due: "Payment not due today",
  };

  const steps = ["phone", "email", "visit", "recare"];
  const ordered = (items) => [...items].sort((a, z) => a.id - z.id);
  function history(list) {
    const result = new Map();
    for (const row of ordered(list)) {
      if (!result.has(row.appointment_id)) result.set(row.appointment_id, []);
      result.get(row.appointment_id).push(row);
    }
    return (a) => (result.get(a.id) || []).filter((e) => e.patient_id === a.patient_id);
  }
  function elapsed(start, end) {
    if (!start || !end) return null;
    const ms = Date.parse(end) - Date.parse(start);
    return Number.isFinite(ms) && ms >= 0 ? ms / 60000 : null;
  }
  function metrics(values, limit) {
    const v = values.filter(Number.isFinite).sort((a, z) => a - z);
    const n = v.length;
    if (!n) return { count: 0, median: null, p90: null, over: 0 };
    return {
      count: n,
      median: (v[Math.floor((n - 1) / 2)] + v[Math.floor(n / 2)]) / 2,
      p90: v[Math.ceil(n * 0.9) - 1],
      over: v.filter((x) => x > limit).length,
    };
  }
  function index({ appointments, events, reviews, tasks, patients, site }) {
    const byVisit = history(events),
      billing = history(reviews || []);
    const tasksById = new Map(tasks.map((t) => [t.id, t]));
    const names = new Map(patients.map((p) => [p.id, p.name]));
    const records = [];
    for (const a of appointments) {
      if (a.status !== "completed") continue;
      const all = byVisit(a),
        reset = all.findLastIndex((e) => e.action === "reopen");
      // Only the last cycle controls today's outcome. Within the cycle a
      // release hands off existing work without resetting the starting gaps.
      const cycle = all.slice(reset + 1),
        current = cycle.at(-1),
        first = cycle.find((x) => x.action === "take");
      const finish = current?.action === "finish" ? current : null;
      const assigned = current?.action === "take" || finish ? current.recorded_by : null;
      const stage = finish ? "closed" : assigned ? "checkout" : reset >= 0 ? "reopened" : "ready";
      const result = {};
      for (const field of steps) {
        const start = first?.checks?.[field],
          end = finish?.checks?.[field],
          reason = finish?.decisions?.[field];
        if (!finish) result[field] = start === false ? "pending" : "unknown";
        else if (end === false) result[field] = reason || "unresolved";
        else if (start === false && end === true) result[field] = "resolved";
        else result[field] = start === true && end === true ? "existing" : "unknown";
      }
      const links = [...new Set(all.flatMap((e) => e.task_ids || []))];
      const open = links.filter((id) => {
        const t = tasksById.get(id);
        return t?.patient_id === a.patient_id && t.status === "open";
      });
      const visit = {
        id: a.id,
        pid: a.patient_id,
        name: names.get(a.patient_id) || `Patient #${a.patient_id}`,
        day: a.start.slice(0, 10),
        start: a.start,
        room: a.operatory || "Unassigned",
        provider: a.provider || "Unassigned",
        site: site(a) || 0,
        stage,
        owner: assigned?.name || "",
        ownerId: assigned?.id || 0,
        closed: !!finish,
        finishedAt: finish?.created_at || "",
        result,
        startChecks: first?.checks || {},
        endChecks: finish?.checks || {},
        tasks: links.length,
        open: open.length,
        reopened: reset >= 0,
        wait: elapsed(a.arrived_at, a.seated_at),
        chair: elapsed(a.seated_at, a.completed_at),
        checkout: elapsed(first?.created_at, finish?.created_at),
        total: elapsed(a.arrived_at, a.dismissed_at),
      };
      if (reviews) {
        const entry = billing(a).at(-1);
        visit.review = entry?.payment_outcome || "unreviewed";
        visit.reviewer = entry?.recorded_by?.name || "";
        visit.reviewedAt = entry?.created_at || "";
      }
      records.push(visit);
    }
    return records.sort((a, z) => z.start.localeCompare(a.start) || a.id - z.id);
  }
  const rate = (n, d) => (d > 0 ? n / d : null);
  function aggregate(visits, limit = 15) {
    const closed = visits.filter((x) => x.closed);
    const stats = {};
    for (const k of steps) {
      const existed = closed.filter(
        (v) => v.startChecks[k] === true && v.endChecks[k] === true,
      ).length;
      const missing = closed.filter((v) => v.startChecks[k] === false);
      const fixed = missing.filter((v) => v.result[k] === "resolved").length;
      const gaps = closed.filter((v) => v.endChecks[k] === false);
      stats[k] = {
        existing: existed,
        required: missing.length,
        resolved: fixed,
        rate: rate(fixed, missing.length),
        incomplete: gaps.length,
        follow: gaps.filter((v) => v.result[k] === "follow_up").length,
      };
    }
    const times = Object.fromEntries(
      ["wait", "chair", "checkout", "total"].map((k) => [
        k,
        metrics(
          visits.map((x) => x[k]),
          limit,
        ),
      ]),
    );
    return {
      total: visits.length,
      closed: closed.length,
      rate: rate(closed.length, visits.length),
      steps: stats,
      times,
      open: visits.reduce((n, v) => n + v.open, 0),
      reopened: visits.filter((v) => v.reopened).length,
      reviewed: visits.filter((v) => v.review && v.review !== "unreviewed").length,
    };
  }
  function groups(visits, key, limit) {
    const buckets = new Map();
    for (const v of visits) {
      const id = key === "owner" ? v.ownerId : v[key];
      const arr = buckets.get(id) || [];
      arr.push(v);
      buckets.set(id, arr);
    }
    return [...buckets]
      .map(([id, rows]) => ({
        id,
        name: key === "owner" ? rows[0].owner || "Unassigned" : String(id),
        summary: aggregate(rows, limit),
      }))
      .sort((a, z) =>
        key === "day"
          ? z.name.localeCompare(a.name)
          : z.summary.total - a.summary.total || a.name.localeCompare(z.name),
      );
  }
  function select(visits, criteria) {
    return visits.filter((v) => {
      if (v.day < criteria.from || v.day > criteria.to) return false;
      for (const k of ["provider", "site", "ownerId", "room", "review"]) {
        if (criteria[k] !== undefined && criteria[k] !== "" && String(v[k]) !== String(criteria[k]))
          return false;
      }
      switch (criteria.view) {
        case "open":
          return !v.closed;
        case "closed":
          return v.closed;
        case "exception":
          return v.closed && steps.some((k) => v.endChecks[k] === false);
        case "follow":
          return v.open > 0;
        case "long":
          return v.wait !== null && v.wait > criteria.limit;
        case "reopened":
          return v.reopened;
        default:
          return true;
      }
    });
  }
  return Object.freeze({
    paymentOutcomes,
    index,
    elapsed,
    aggregate,
    groups,
    select,
    steps,
    metrics,
  });
})();
if (typeof module !== "undefined") module.exports = checkoutReport;
