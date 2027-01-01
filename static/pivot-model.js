"use strict";
// The browser and Node checks share the report engine. Dates and totals use
// the same office-day boundaries and ledger signs as the Performance view.
const enamelPivot = (() => {
  const M = typeof module === "object" && module.exports ? require("./metrics.js") : enamelMetrics;
  const amountKeys = new Set([
    "production",
    "charges",
    "adjustments",
    "collections",
    "payerPaid",
    "patientPaid",
    "refunds",
    "total_cents",
    "paid_cents",
    "fee_cents",
    "completed_fees",
    "accepted_fees",
    "planned_fees",
  ]);
  const percentage = (k) => k === "attendance_rate";
  const amount = (k) => amountKeys.has(k);
  const label = (v) => (v == null || v === "" ? "Unassigned" : String(v));
  const period = (layout, day) =>
    layout.period === "custom" ? [layout.from, layout.to] : M.dates(day, layout.period);
  function localDay(value) {
    if (!value) return "";
    if (/^\d{4}-\d{2}-\d{2}$/.test(value)) return value;
    const d = new Date(value);
    if (!Number.isFinite(+d)) return "";
    return [
      d.getFullYear(),
      String(d.getMonth() + 1).padStart(2, "0"),
      String(d.getDate()).padStart(2, "0"),
    ].join("-");
  }
  function dateFields(day) {
    const dow = (new Date(day + "T12:00Z").getUTCDay() + 6) % 7;
    return {
      year: day.slice(0, 4),
      quarter: day.slice(0, 4) + " Q" + Math.ceil(+day.slice(5, 7) / 3),
      month: day.slice(0, 7),
      week: M.add(day, -dow),
      weekday: ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"][dow],
      day,
    };
  }
  function records(state, source, today, office = {}) {
    const patients = new Map((state.patients || []).map((p) => [p.id, p.name]));
    const all = state[source] || [];
    const facts = [];
    const put = (day, record, details, dims, measures) => {
      if (!M.valid(day)) throw Error(`Check the recorded date for ${source} #${record.id}.`);
      const pid = record.patient_id;
      const name = patients.get(pid) || "Patient";
      const person = `${name} · #${pid}`;
      facts.push({
        day,
        id: record.id,
        pid,
        person,
        details: details || "",
        dims: {
          ...dateFields(day),
          patient: person,
          ...Object.fromEntries(Object.entries(dims).map(([k, v]) => [k, label(v)])),
        },
        measures: { count: 1, ...measures },
      });
    };
    if (source === "ledger" || source === "appointments") {
      const entries = new Map(all.map((r) => [r.id, r]));
      const where = (f) => office.siteName?.(f.site) || "Unassigned";
      const model = M.sources({ [source]: all }, office.location || (() => 0));
      for (const f of model) {
        const r = entries.get(f.id);
        if (source === "ledger") {
          const type = ["payment", "refund"].includes(r.kind)
            ? r.claim_id
              ? "Insurance"
              : "Patient"
            : "";
          put(
            r.service_date || localDay(r.created_at),
            r,
            r.description,
            {
              provider: f.provider,
              site: where(f),
              kind: r.kind,
              method: r.payment_method,
              payer: type,
            },
            {
              production: f.production,
              charges: f.charges,
              collections: f.collections,
              adjustments: f.adjustments,
              patientPaid: f.patientPaid,
              payerPaid: f.payerPaid,
              refunds: f.refunds,
            },
          );
        } else {
          put(
            f.date,
            r,
            [r.start.slice(11, 16), r.provider, r.operatory, r.status].filter(Boolean).join(" · "),
            {
              provider: r.provider,
              site: where(f),
              room: r.operatory,
              status: r.status,
              confirmation: r.confirmation || "unconfirmed",
              hour: r.start.slice(11, 13) + ":00",
              visit_type: r.visit_type?.name,
            },
            {
              completed: f.completed,
              broken: f.broken,
              cancelled: f.cancelled,
              scheduled: f.scheduled,
              unconfirmed: f.unconfirmed,
              minutes: f.minutes,
              first: f.first,
            },
          );
        }
      }
    } else if (source === "claims") {
      for (const r of all) {
        const plan = r.plan_snapshot || {};
        put(
          r.service_date,
          r,
          [plan.carrier, r.status].filter(Boolean).join(" · "),
          { carrier: plan.carrier, plan: plan.plan_name, status: r.status, priority: r.priority },
          {
            lines: r.lines?.length || 0,
            total_cents: r.total_cents,
            paid_cents: r.paid_cents ?? 0,
            submitted: +(r.status === "submitted"),
            received: +(r.status === "received"),
          },
        );
      }
    } else if (source === "procedures") {
      for (const r of all) {
        const amount = r.fee_cents,
          done = r.status === "completed",
          accepted = r.status === "accepted";
        put(
          localDay(done && r.completed_at ? r.completed_at : r.created_at),
          r,
          `${r.code} · ${r.status}`,
          { provider: r.provider, code: r.code, status: r.status, tooth: r.tooth },
          {
            fee_cents: amount,
            completed_fees: done ? amount : 0,
            planned_fees: r.status === "planned" ? amount : 0,
            accepted_fees: accepted ? amount : 0,
            completed: +done,
            accepted: +accepted,
          },
        );
      }
    } else if (source === "recalls") {
      for (const r of all) {
        const due = r.status === "due";
        put(
          r.due_date,
          r,
          `${r.kind} · ${r.status}`,
          {
            kind: r.kind,
            status: r.status,
            interval: r.interval_months ? `${r.interval_months} mo` : "One time",
          },
          {
            due: +due,
            overdue: +(due && r.due_date < today),
            completed: +(r.status === "completed"),
            disabled: +(r.status === "disabled"),
            scheduled: +(r.status === "scheduled"),
          },
        );
      }
    } else if (source === "communications") {
      for (const r of all) {
        put(
          localDay(r.created_at),
          r,
          `${r.channel} · ${r.direction} · ${r.outcome}`,
          {
            staff: r.recorded_by?.name,
            direction: r.direction,
            channel: r.channel,
            outcome: r.outcome,
            delivery: r.delivery,
          },
          {
            outbound: +(r.direction === "outbound"),
            inbound: +(r.direction === "inbound"),
            followups: +!!r.task_id,
          },
        );
      }
    } else throw Error("Choose an available report source.");
    return facts;
  }
  function test(row, filter) {
    const actual = row.dims[filter.field]?.toLocaleLowerCase();
    if (actual === undefined) throw Error("Choose a field for each filter.");
    const value = filter.value.trim().toLocaleLowerCase();
    if (!value) throw Error("Enter a value or remove the empty filter.");
    switch (filter.op) {
      case "is":
        return actual === value;
      case "is_not":
        return actual !== value;
      case "contains":
        return actual.includes(value);
      case "excludes":
        return !actual.includes(value);
      default:
        throw Error("Choose the filter comparison.");
    }
  }
  function measure(records, key) {
    if (key === "people") return new Set(records.map((r) => r.pid)).size;
    if (key === "attendance_rate") {
      const done = measure(records, "completed"),
        missed = measure(records, "broken");
      return done + missed ? (100 * done) / (done + missed) : null;
    }
    let total = 0;
    for (const row of records) {
      total += row.measures[key];
      if (!Number.isSafeInteger(total))
        throw Error(
          "A total is outside the supported range. Narrow the report or check the source data.",
        );
    }
    return total;
  }
  function grouped(list, key) {
    const result = new Map();
    for (const r of list) {
      const label = r.dims[key];
      if (!result.has(label)) result.set(label, []);
      result.get(label).push(r);
    }
    return result;
  }
  const weekdays = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
  const compare = (key) => (a, b) =>
    key === "weekday"
      ? weekdays.indexOf(a) - weekdays.indexOf(b)
      : a.localeCompare(b, undefined, { numeric: true });
  function build(input, layout, today, options) {
    const [start, end] = period(layout, today);
    M.check(start, end);
    const { rows, column, metrics, order, filters } = layout;
    if (
      !options ||
      !Array.isArray(rows) ||
      !rows.length ||
      rows.length > 2 ||
      rows.some((k) => !Object.hasOwn(options.dims, k)) ||
      (column && !Object.hasOwn(options.dims, column))
    )
      throw Error("Choose a row and an optional column from this source.");
    if (new Set([...rows, ...(column ? [column] : [])]).size !== rows.length + Number(!!column))
      throw Error("Use different row and column fields.");
    if (
      !Array.isArray(metrics) ||
      !metrics.length ||
      metrics.length > 4 ||
      new Set(metrics).size !== metrics.length ||
      metrics.some((k) => !Object.hasOwn(options.measures, k))
    )
      throw Error("Choose one to four different values.");
    if (filters.some((f) => !Object.hasOwn(options.dims, f.field) || !f.value.trim()))
      throw Error("Complete or remove empty filters.");
    const records = input.filter(
      (r) => r.day >= start && r.day <= end && filters.every((f) => test(r, f)),
    );
    const columns = column ? [...grouped(records, column).keys()].sort(compare(column)) : [];
    if (columns.length * metrics.length > 72)
      throw Error(
        "More than 72 value columns. Filter the report or use a broader column grouping.",
      );
    const entry = (items) => ({ items, values: metrics.map((k) => measure(items, k)) });
    let size = 0;
    function row(items, path) {
      if (++size > 501)
        throw Error(
          "More than 500 report rows. Narrow the date range, change the grouping or add a filter.",
        );
      const parts = column ? grouped(items, column) : new Map();
      return {
        path,
        total: entry(items),
        cells: columns.map((k) => (parts.has(k) ? entry(parts.get(k)) : null)),
      };
    }
    const total = row(records, []);
    function expand(items, path) {
      const key = rows[path.length];
      if (!key) return [];
      const groups = [...grouped(items, key)].map(([label, items]) => {
        const labels = [...path, label];
        return { ...row(items, labels), children: expand(items, labels) };
      });
      const names = compare(key);
      groups.sort((a, b) => {
        if (order !== "label") {
          const v = a.total.values[0],
            w = b.total.values[0];
          if (v === null && w !== null) return 1;
          if (w === null && v !== null) return -1;
          if (v !== w) return order === "ascending" ? v - w : w - v;
        }
        return names(a.path.at(-1), b.path.at(-1));
      });
      return groups;
    }
    const groups = expand(records, []);
    const flat = groups.flatMap((g) => [g, ...g.children]);
    return { start, end, columns, groups, flat, total };
  }
  return { records, build, measure, amount, percentage, period, dateFields, localDay };
})();
if (typeof module === "object" && module.exports) module.exports = enamelPivot;
