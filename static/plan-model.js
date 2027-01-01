"use strict";
const accountPlans = (() => {
  const labels = {
    overdue: "Past due",
    review: "Interest review",
    today: "Due today",
    upcoming: "Upcoming",
    paid: "Paid in full",
    outside: "Outside balance",
    attention: "Needs review",
  };
  function status(row) {
    if (row.outside_cents > 0) return "outside";
    if (row.overdue_cents > 0) return "overdue";
    if (row.interest_review_cents > 0) return "review";
    if (row.due_cents > 0) return "today";
    if (!row.remaining_cents) return "paid";
    return "upcoming";
  }
  function matches(r, q) {
    const search = q.search?.toLowerCase().trim();
    if (
      search &&
      ![r.name, r.title, r.signer, r.phone, `#${r.id}`].some((value) =>
        (value || "").toLowerCase().includes(search),
      )
    )
      return false;
    if (
      (q.frequency && q.frequency !== r.frequency) ||
      (q.office && String(r.site_id || 0) !== q.office)
    )
      return false;
    if ((q.start && r.started < q.start) || (q.end && r.started > q.end)) return false;
    if (
      (q.attention === "hold" && !r.hold) ||
      (q.attention === "contact" &&
        (r.hold ||
          r.household_changed ||
          r.status !== "active" ||
          r.patient_status !== "active" ||
          !r.phone))
    )
      return false;
    if (
      (q.attention === "guarantor" && !r.household_changed) ||
      (q.attention === "callback" && !r.open_task)
    )
      return false;
    switch (q.state) {
      case "attention":
        return (
          r.household_changed ||
          r.outside_cents > 0 ||
          r.due_cents > 0 ||
          r.interest_review_cents > 0
        );
      case "overdue":
        return r.overdue_cents > 0;
      case "due":
        return r.due_cents > 0;
      case "review":
        return r.interest_review_cents > 0;
      case "week":
        return !!r.next && r.next.days >= 0 && r.next.days <= 7;
      case "outside":
        return r.outside_cents > 0;
      case "paid":
        return !r.remaining_cents && !r.outside_cents;
      default:
        return true;
    }
  }
  function select(rows, q) {
    const chosen = rows.filter((r) => matches(r, q));
    const net = (key) => chosen.reduce((s, r) => s + r[key], 0);
    chosen.sort((a, b) => {
      if (q.sort === "amount") return b.due_cents - a.due_cents || a.id - b.id;
      if (q.sort === "name") return a.name.localeCompare(b.name) || a.id - b.id;
      if (q.sort === "recent") return b.started.localeCompare(a.started) || b.id - a.id;
      return (
        (a.first_open || "9999").localeCompare(b.first_open || "9999") ||
        b.due_cents - a.due_cents ||
        a.id - b.id
      );
    });
    return {
      list: chosen,
      due: net("due_cents"),
      overdue: net("overdue_cents"),
      remaining: net("remaining_cents"),
      review: net("interest_review_cents"),
      patients: new Set(chosen.map((r) => r.patient_id)).size,
    };
  }
  return { labels, select, status };
})();
if (typeof module !== "undefined") module.exports = accountPlans;
