"use strict";
const memberRegister = (() => {
  const state = {
    current: "Current",
    upcoming: "Upcoming",
    expired: "Expired",
    ended: "Ended",
    void: "Voided",
  };
  const renewal = {
    ready: "Ready to review",
    later: "Later",
    pending: "Offer pending",
    renewed: "Subsequent term",
    hold: "Account review",
    stop: "Review stopped",
    insurance: "Insurance overlap",
    retired: "Plan retired",
    closed: "Closed",
  };
  const billing = {
    settled: "Settled",
    overdue: "Past due",
    due: "Due today",
    current: "Up to date",
    closed: "Schedule closed with balance",
  };
  function matches(x, q) {
    const text = q.search?.trim().toLowerCase();
    if (
      text &&
      ![x.member, x.signer, x.name, x.code, "#" + x.patient_id, "#" + x.offer_id].some((y) =>
        y.toLowerCase().includes(text),
      )
    )
      return false;
    if (
      (q.state && q.state !== x.status) ||
      (q.code && q.code !== x.code) ||
      (q.renewal && q.renewal !== x.renewal)
    )
      return false;
    if (
      (q.office && String(x.office_id || 0) !== q.office) ||
      (q.billing && x.bill.status !== q.billing) ||
      (q.cycle && q.cycle !== x.bill.cycle)
    )
      return false;
    if (q.window && (x.status !== "current" || x.days_left < 0 || x.days_left > Number(q.window)))
      return false;
    if ((q.from && x.through < q.from) || (q.to && x.through > q.to)) return false;
    if ((q.savings === "unused" && x.discounted) || (q.savings === "used" && !x.discounted))
      return false;
    return true;
  }
  function select(rows, q = {}) {
    const list = rows.filter((x) => matches(x, q)),
      bills = [...new Map(list.map((x) => [x.bill.signup_id, x.bill])).values()];
    const sum = (items, key) => items.reduce((n, x) => n + x[key], 0);
    list.sort((a, b) => {
      const order =
        q.sort === "member"
          ? a.member.localeCompare(b.member)
          : q.sort === "balance"
            ? b.bill.balance_cents - a.bill.balance_cents
            : q.sort === "savings"
              ? b.saved_cents - a.saved_cents
              : a.through.localeCompare(b.through);
      return order || a.member.localeCompare(b.member) || a.id - b.id;
    });
    return {
      list,
      bills,
      people: new Set(list.map((x) => x.patient_id)).size,
      current: list.filter((x) => x.status === "current").length,
      ready: list.filter((x) => x.renewal === "ready").length,
      savings: sum(list, "saved_cents"),
      price: sum(list, "price_cents"),
      used: sum(list, "discounted"),
      fees: sum(list, "original_cents"),
      services: sum(list, "services"),
      due: sum(bills, "due_cents"),
      late: sum(bills, "late_cents"),
      balance: sum(bills, "balance_cents"),
    };
  }
  const serviceHeader = [
    "Term",
    "Chart",
    "Member",
    "Agreement",
    "Office",
    "Plan",
    "Edition",
    "Starts",
    "Contract end",
    "Actual end",
    "Status",
    "Renewal",
    "Member fee (cents)",
    "Services",
    "Discounted",
    "Original fees (cents)",
    "Savings (cents)",
    "Schedule",
  ];
  const accountHeader = [
    "Signup",
    "Responsible chart",
    "Payment schedule",
    "Cycle",
    "Original fee (cents)",
    "Due (cents)",
    "Overdue (cents)",
    "Open fee (cents)",
    "Status",
  ];
  function csv(view, accounts = false) {
    if (accounts)
      return [
        accountHeader,
        ...view.bills.map((b) => [
          b.signup_id,
          b.payer_id,
          b.payment_plan_id,
          b.cycle,
          b.price_cents,
          b.due_cents,
          b.late_cents,
          b.balance_cents,
          billing[b.status],
        ]),
      ];
    return [
      serviceHeader,
      ...view.list.map((x) => [
        x.id,
        x.patient_id,
        x.member,
        x.offer_id,
        x.office || "Unassigned",
        x.code,
        x.edition,
        x.start,
        x.through,
        x.end_on || "",
        state[x.status],
        renewal[x.renewal],
        x.price_cents,
        x.services,
        x.discounted,
        x.original_cents,
        x.saved_cents,
        x.bill.payment_plan_id,
      ]),
    ];
  }
  return { state, renewal, billing, select, csv };
})();
if (typeof module !== "undefined") module.exports = memberRegister;
