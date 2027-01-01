"use strict";
const treatmentResults = (() => {
  const unique = (rows, field) => new Set(rows.map((x) => x[field])).size;
  function summarize(attempts, deferrals) {
    const links = attempts.flatMap((x) => x.bookings);
    const booked = attempts.filter((x) => x.bookings.length);
    const contacted = attempts.filter((x) => x.reached);
    const done = links.filter((x) => x.completed);
    const sum = (xs) => xs.reduce((n, x) => n + x.fee_cents, 0);
    const fees = sum(links);
    const patients = unique(attempts, "patient_id");
    const scheduled = unique(booked, "patient_id");
    return {
      patients,
      attempts: attempts.length,
      contacts: contacted.length,
      reached: unique(contacted, "patient_id"),
      scheduled,
      bookings: unique(links, "appointment_id"),
      lines: links.length,
      fees,
      completed: sum(done),
      completedCount: done.length,
      deferred: deferrals.length,
      perAttempt: attempts.length ? Math.round(fees / attempts.length) : null,
      bookedRate: patients ? scheduled / patients : null,
      contactRate: attempts.length ? contacted.length / attempts.length : null,
    };
  }
  function report(input, q = {}) {
    const matches = (a) => !q.staff || String(a.staff_id) === q.staff;
    const attempts = input.attempts.filter(
      (a) =>
        matches(a) &&
        (!q.channel || q.channel === a.channel) &&
        (!q.action || q.action === a.outcome) &&
        (!q.booked || q.booked === (a.bookings.length ? "yes" : "no")),
    );
    const deferrals = q.channel || q.action || q.booked ? [] : input.deferrals.filter(matches);
    const groups = new Map();
    function group(item) {
      const [key, label] =
        q.group === "day"
          ? [item.date, item.date]
          : q.group === "channel"
            ? [item.channel || "desk", item.channel || "Deferred"]
            : q.group === "outcome"
              ? [item.outcome, item.outcome]
              : [item.staff_id, item.staff];
      if (!groups.has(key)) groups.set(key, { label, key, attempts: [], deferrals: [] });
      return groups.get(key);
    }
    attempts.forEach((x) => group(x).attempts.push(x));
    deferrals.forEach((x) => group(x).deferrals.push(x));
    const rows = Array.from(groups.values(), (x) => ({
      key: x.key,
      label: x.label,
      ...summarize(x.attempts, x.deferrals),
    })).sort((a, b) =>
      q.group === "day"
        ? b.label.localeCompare(a.label)
        : b.fees - a.fees || b.attempts - a.attempts || a.label.localeCompare(b.label),
    );
    return { totals: summarize(attempts, deferrals), attempts, rows };
  }
  return { report };
})();
if (typeof module !== "undefined") module.exports = treatmentResults;
