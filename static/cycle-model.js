"use strict";
const cycleModel = (() => {
  const statuses = {
    ready: "Ready",
    setup: "Needs setup",
    hold: "On hold",
    later: "Later",
    review: "Account review",
    settled: "No amount due",
  };
  const methods = { hand: "Hand delivery", mail: "Mail", pause: "Paused" };
  const labels = ["0–30 days", "31–60 days", "61–90 days", "91+ days"];
  function bucket(v) {
    return v.aging.findLastIndex((n) => n > 0);
  }
  function selected(rows, q) {
    const find = (q.search || "").trim().toLowerCase();
    return rows
      .filter((r) => {
        if (q.category === "owing" ? r.net_due_cents <= 0 : q.category && q.category !== r.status)
          return false;
        if (q.method && r.settings?.method !== q.method) return false;
        if (q.type && r.settings?.billing_type !== q.type) return false;
        if (q.office && String(r.site_id || "none") !== q.office) return false;
        if (q.age && bucket(r) < Number(q.age)) return false;
        if (
          find &&
          !r.members.some((m) => m.name.toLowerCase().includes(find) || `#${m.patient_id}` === find)
        )
          return false;
        return true;
      })
      .sort((a, b) => {
        const name = a.name.localeCompare(b.name) || a.patient_id - b.patient_id;
        switch (q.sort) {
          case "oldest":
            return bucket(b) - bucket(a) || b.net_due_cents - a.net_due_cents || name;
          case "amount":
            return b.net_due_cents - a.net_due_cents || name;
          case "cycle":
            return (a.eligible || "z").localeCompare(b.eligible || "z") || name;
          case "status":
            return (
              Object.keys(statuses).indexOf(a.status) - Object.keys(statuses).indexOf(b.status) ||
              name
            );
          default:
            return name;
        }
      });
  }
  const csv = (rows, site) => [
    [
      "Guarantor",
      "Chart",
      "Location",
      "Members",
      "Billing type",
      "Method",
      "Status",
      "Ready after",
      "Last prepared",
      "Debits after credits in cents",
      "Separate credits in cents",
      "Expected insurance in cents",
      "Future installments in cents",
      "Current installments in cents",
      "Requested in cents",
      ...labels.map((x) => x + " in cents"),
      "Review",
    ],
    ...rows.map((r) => [
      r.name,
      r.patient_id,
      site(r.site_id),
      r.members.length,
      r.settings?.billing_type || "",
      methods[r.settings?.method] || "",
      statuses[r.status],
      r.eligible || "",
      r.last || "",
      r.net_due_cents,
      r.excess_credit_cents,
      r.pending_cents ?? "",
      r.future_cents ?? "",
      r.installments_due_cents ?? "",
      r.request_cents ?? "",
      ...r.aging,
      r.issues.join(" · "),
    ]),
  ];
  return { statuses, methods, labels, bucket, selected, csv };
})();
if (typeof module !== "undefined") module.exports = cycleModel;
