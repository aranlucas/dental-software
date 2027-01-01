"use strict";
const labTrackModel = (() => {
  const closed = (c) => ["delivered", "cancelled"].includes(c.status);
  const ready = (c) => c.status === "received" && (!c.slip_id || c.quality === "approved");
  function stage(c) {
    if (ready(c)) return "Ready to deliver";
    if (c.status === "received") return c.quality === "hold" ? "On hold" : "Needs review";
    if (c.status === "sent") return c.return_kind ? "Returned to lab" : "In transit";
    return (
      { delivered: "Delivered", draft: "To dispatch", cancelled: "Cancelled" }[c.status] || c.status
    );
  }
  function alarms(c, visit, day, clock = "") {
    if (closed(c)) return [];
    const warnings = [];
    if (c.quality === "hold") warnings.push("On hold");
    if (c.check_on && c.check_on <= day) warnings.push("Follow-up due");
    if (c.appointment_id) {
      if (!visit || ["cancelled", "broken"].includes(visit.status)) warnings.push("Relink visit");
      else if (visit.status === "completed" || visit.start.slice(0, 10) < day)
        warnings.push("Visit passed");
      else if (!ready(c)) {
        const when = visit.start.slice(0, 10),
          time = visit.start.slice(11, 16);
        if (c.status === "received") warnings.push("Review before visit");
        else if (when < c.due_date || (when === c.due_date && (!c.due_time || c.due_time >= time)))
          warnings.push("Return conflict");
        else if (when === day) warnings.push("Visit today");
      }
    }
    if (
      c.status !== "received" &&
      (day > c.due_date || (c.due_date === day && c.due_time && clock > c.due_time))
    )
      warnings.push("Overdue");
    return warnings;
  }
  function effective(events) {
    const removed = new Set(
      events.filter((e) => e.operation === "correct").map((e) => e.target_id),
    );
    return events.filter((e) => e.operation !== "correct" && !removed.has(e.id));
  }
  function totals(cases, events, key = "lab") {
    const result = new Map(),
      byCase = new Map();
    for (const c of cases) {
      const id = key === "lab" ? c.laboratory_id : c.provider;
      if (!result.has(id))
        result.set(id, {
          id,
          name: key === "lab" ? c.lab_snapshot?.name : c.provider,
          cases: 0,
          ordered: 0,
          shipping: 0,
          receipts: 0,
          onTime: 0,
          returns: 0,
          remakes: 0,
          delivered: 0,
          cancelled: 0,
        });
      const line = result.get(id);
      line.cases++;
      byCase.set(c.id, line);
      if (c.status === "delivered") line.delivered++;
      if (c.status === "cancelled") line.cancelled++;
      else line.ordered += c.cost_cents || 0;
    }
    for (const e of effective(events)) {
      const line = byCase.get(e.case_id);
      if (!line) continue;
      line.shipping += e.shipping_cents || 0;
      if (e.operation === "return") {
        line.returns++;
        if (e.return_kind === "remake") line.remakes++;
      }
      if (e.operation === "receive") {
        line.receipts++;
        if (e.day <= e.before.due_date) line.onTime++;
      }
    }
    return [...result.values()].sort((a, b) => b.cases - a.cases || a.name.localeCompare(b.name));
  }
  return Object.freeze({ closed, ready, stage, alarms, effective, totals });
})();
if (typeof module !== "undefined") module.exports = labTrackModel;
