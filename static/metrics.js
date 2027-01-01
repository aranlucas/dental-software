"use strict";
// Pure practice report calculations. All dates here are office calendar days.
// UTC noon arithmetic keeps local clock changes out of bucket boundaries.
const enamelMetrics = (() => {
  const ms = 86400000,
    utc = (d) => Date.parse(d + "T12:00:00Z"),
    day = (t) => new Date(t).toISOString().slice(0, 10);
  const add = (d, n) => day(utc(d) + ms * n),
    days = (a, b) => (utc(b) - utc(a)) / ms + 1;
  function valid(s) {
    const n = utc(s);
    return Number.isFinite(n) && day(n) === s && s >= "1900-01-01" && s <= "9998-12-31";
  }
  function check(from, to) {
    if (!valid(from) || !valid(to) || from > to || days(from, to) > 366)
      throw Error("Choose a date range of 1–366 days.");
  }
  const start = (d) => d.slice(0, 7) + "-01";
  function shift(d, months) {
    const t = new Date(utc(start(d)));
    t.setUTCMonth(t.getUTCMonth() + months);
    return day(t);
  }
  function dates(today, key) {
    const month = start(today),
      year = today.slice(0, 4) + "-01-01",
      date = new Date(utc(today));
    switch (key) {
      case "today":
        return [today, today];
      case "week":
        return [add(today, -((date.getUTCDay() + 6) % 7)), today];
      case "quarter":
        return [shift(month, -(date.getUTCMonth() % 3)), today];
      case "year":
        return [year, today];
      case "previous":
        return [shift(month, -1), add(month, -1)];
      case "next":
        return [add(today, 1), add(today, 30)];
      default:
        return [month, today];
    }
  }
  function prior(from, to, compare) {
    if (compare === "off") return null;
    if (compare === "year") {
      const last = (d) =>
        add(shift(d, -12), Math.min(+d.slice(8), +add(shift(d, -11), -1).slice(8)) - 1);
      return [last(from), last(to)];
    }
    return [add(from, -days(from, to)), add(from, -1)];
  }
  const keys = [
    "production",
    "collections",
    "completed",
    "first",
    "scheduled",
    "forecast",
    "broken",
    "cancelled",
    "charges",
    "adjustments",
    "patientPaid",
    "payerPaid",
    "refunds",
    "minutes",
    "unconfirmed",
  ];
  const zero = () => Object.fromEntries(keys.map((k) => [k, 0]));
  function sum(items) {
    const out = zero();
    for (const item of items)
      for (const k of keys) {
        if (!item[k]) continue;
        out[k] += item[k];
        if (!Number.isSafeInteger(out[k]))
          throw Error("The report totals exceed the supported range. Choose a shorter period.");
      }
    return out;
  }
  function sources(state, locate) {
    const facts = [],
      procedures = new Map(
        (state.billable_services || state.procedures || []).map((p) => [p.id, p]),
      );
    for (const l of state.ledger || []) {
      if (
        l.kind === "opening" ||
        (l.kind === "adjustment" && Number.isInteger(l.opening_adjustment_id))
      )
        continue;
      const n = l.amount_cents,
        paid = l.kind === "payment" ? -n : 0,
        refunds = l.kind === "refund" ? n : 0,
        charges = l.kind === "charge" ? n : 0,
        adjustments = l.kind === "adjustment" ? n : 0;
      facts.push({
        date: l.service_date || l.created_at.slice(0, 10),
        kind: l.kind,
        source: "ledger",
        id: l.id,
        patient: l.patient_id,
        provider: l.provider || "",
        site: l.service_location?.id || 0,
        reason: l.description,
        basis: l.service_location?.basis || "",
        charges,
        adjustments,
        refunds,
        production: charges + adjustments,
        collections: paid - refunds,
        patientPaid: l.claim_id ? 0 : paid,
        payerPaid: l.claim_id ? paid : 0,
      });
    }
    const seen = new Set(),
      booked = new Set();
    // First-ever completed visits are assigned before interval and scope filters.
    for (const a of [...(state.appointments || [])].sort(
      (a, b) => a.start.localeCompare(b.start) || a.id - b.id,
    )) {
      const cancelled = +(a.status === "cancelled"),
        broken = +(a.status === "broken"),
        completed = +(a.status === "completed"),
        scheduled = +(!cancelled && !broken && !completed),
        first = +(completed && !seen.has(a.patient_id));
      if (completed) seen.add(a.patient_id);
      let forecast = 0;
      if (scheduled)
        for (const id of a.procedure_ids || []) {
          const p = procedures.get(id);
          if (
            p &&
            p.patient_id === a.patient_id &&
            !booked.has(id) &&
            ["accepted", "planned"].includes(p.status)
          ) {
            booked.add(id);
            forecast += p.fee_cents;
          }
        }
      facts.push({
        date: a.start.slice(0, 10),
        kind: a.status,
        source: "visit",
        id: a.id,
        patient: a.patient_id,
        provider: a.provider || "",
        site: locate(a) || 0,
        room: a.operatory,
        reason: a.reason,
        basis: "room",
        completed,
        first,
        scheduled,
        broken,
        cancelled,
        forecast,
        unconfirmed: +(scheduled && a.confirmation !== "confirmed"),
        minutes:
          broken || cancelled
            ? 0
            : Math.round((Date.parse(a.end + "Z") - Date.parse(a.start + "Z")) / 60000),
      });
    }
    return facts.sort((a, b) => a.date.localeCompare(b.date) || a.id - b.id);
  }
  function filtered(records, scope) {
    return records.filter(
      (f) =>
        (!scope.provider || scope.provider === f.provider) &&
        (scope.site_id == null || scope.site_id === f.site),
    );
  }
  const period = (records, from, to) => records.filter((r) => from <= r.date && r.date <= to);
  function bucket(d, grain) {
    if (grain === "day") return d;
    if (grain === "month") return start(d);
    return add(d, -((new Date(utc(d)).getUTCDay() + 6) % 7));
  }
  function groups(facts, key) {
    const map = new Map();
    for (const f of facts) {
      const k = key(f);
      if (!map.has(k)) map.set(k, []);
      map.get(k).push(f);
    }
    return [...map].map(([value, rows]) => ({ value, rows, total: sum(rows) }));
  }
  function series(from, to, grouping, items) {
    const n = days(from, to);
    const grain = grouping === "auto" ? (n <= 35 ? "day" : n <= 100 ? "week" : "month") : grouping;
    const by = new Map(groups(items, (i) => bucket(i.date, grain)).map((g) => [g.value, g]));
    const out = [];
    for (let i = 0; i < n; i++) {
      const when = add(from, i),
        label = bucket(when, grain),
        existing = out.at(-1);
      if (existing && existing.label === label) {
        existing.to = when;
        continue;
      }
      const match = by.get(label);
      out.push({
        label,
        from: when,
        to: when,
        rows: match?.rows || [],
        total: match?.total || zero(),
      });
    }
    return out;
  }
  const same = (g, s) => g.scope.site_id === s.site_id && g.scope.provider === s.provider;
  function targets(goals, scope, from, to) {
    const by = new Map(goals.filter((g) => same(g, scope)).map((g) => [g.month, g]));
    const result = { production: 0, collections: 0, completed: 0, days: 0, missing: [] };
    for (let month = start(from); month <= to; month = shift(month, 1)) {
      const g = by.get(month),
        end = add(shift(month, 1), -1);
      const n = days(month > from ? month : from, end < to ? end : to);
      if (!g) {
        result.missing.push(month.slice(0, 7));
        continue;
      }
      result.days += n;
      for (const key of ["production", "collections", "completed"])
        result[key] += (g[key === "completed" ? key : key + "_cents"] * n) / days(month, end);
    }
    for (const key of ["production", "collections", "completed"])
      result[key] = Math.round(result[key]);
    return result;
  }
  function performance(state, scope, locate) {
    const { from, to, grouping, compare } = scope;
    check(from, to);
    const facts = filtered(sources(state, locate), scope),
      items = period(facts, from, to),
      range = prior(from, to, compare);
    return {
      items,
      total: sum(items),
      previous: range ? sum(period(facts, ...range)) : null,
      range,
      series: series(from, to, grouping, items),
      goals: targets(state.performance_goals || [], scope, from, to),
    };
  }
  function treatment(state, localDay) {
    const procedures = state.procedures || [],
      cases = state.treatment_cases || [];
    const scheduled = new Set(
      (state.appointments || [])
        .filter((a) => !["cancelled", "broken", "completed"].includes(a.status))
        .flatMap((a) => a.procedure_ids || []),
    );
    const queued = new Set(
      (state.appointment_queue || [])
        .filter((q) => ["planned", "unscheduled"].includes(q.status))
        .flatMap((q) => q.procedure_ids || []),
    );
    const held = new Set(
      (state.recalls || [])
        .filter((r) => !["disabled", "completed"].includes(r.status))
        .flatMap((r) => r.procedure_ids || []),
    );
    const open = procedures
      .filter((p) => ["accepted", "planned"].includes(p.status) && !scheduled.has(p.id))
      .map((p) => ({
        ...p,
        date: localDay(p.created_at),
        link: queued.has(p.id) ? "queue" : held.has(p.id) ? "recall" : "free",
      }));
    const decisions = cases.map((c) => {
      const option = c.status === "accepted" ? c.options[c.selected_option] : null;
      const done = c.events?.findLast((e) => e.status === c.status);
      return {
        ...c,
        date: localDay(c.created_at),
        decided: done?.recorded_at ? localDay(done.recorded_at) : null,
        accepted: option?.total_cents || 0,
      };
    });
    return { open, decisions };
  }
  return {
    add,
    days,
    valid,
    check,
    shift,
    dates,
    prior,
    sum,
    sources,
    groups,
    filtered,
    period,
    series,
    same,
    targets,
    performance,
    treatment,
  };
})();
if (typeof module === "object" && module.exports) module.exports = enamelMetrics;
