"use strict";
const arModel = (() => {
  const promises = {
    pending: "Pending",
    partial: "Partial",
    today: "Due today",
    missed: "Past due",
    met: "Amount reached",
    late: "Amount reached late",
  };
  const sum = (list, key) => list.reduce((s, v) => s + (v[key] || 0), 0);
  const age = (row) => row.aging.findLastIndex((n) => n > 0);
  const last = (list, key) => list.reduce((d, v) => (v[key] && v[key] > d ? v[key] : d), "");
  const first = (list, key) =>
    list.reduce((d, v) => (v[key] && (!d || v[key] < d) ? v[key] : d), "");
  function statement(family, members, today) {
    const last_receipt =
      members
        .map((m) => m.last_receipt)
        .filter(Boolean)
        .sort((a, b) => b.date.localeCompare(a.date) || b.entry_id - a.entry_id)[0] || null;
    const issues = members.filter(
      (v) => v.promise && ["missed", "pending", "partial", "today"].includes(v.promise.status),
    );
    const open = members.filter((m) => m.task?.status === "open");
    const next = first(
      open.map((m) => m.task),
      "due",
    );
    const total = sum(members, "net_due_cents");
    const held = family.stage === "hold" || members.some((m) => m.hold);
    const pressure = held
      ? 6
      : issues.some((x) => x.promise.status === "missed")
        ? 0
        : next && next <= today
          ? 1
          : issues.length
            ? 2
            : total > 0
              ? 3
              : 5;
    return {
      ...family,
      members,
      due: total,
      credit: sum(members, "excess_credit_cents"),
      aging: [0, 1, 2, 3].map((i) => members.reduce((s, m) => s + m.aging[i], 0)),
      last_receipt,
      last_visit: last(members, "last_visit"),
      next_visit: first(members, "next_visit"),
      last_contact: last(members, "last_contact"),
      last: last(members, "last"),
      next,
      pressure,
      held,
      promise_cents: sum(
        issues.map((v) => v.promise),
        "remaining_cents",
      ),
      insurance: members.some((m) => m.open_claim),
      plans: members.some((m) => m.payment_plan),
    };
  }
  function groups(families, mode, today) {
    return families.flatMap((f) => {
      const base = {
        head: f.patient_id,
        guarantor: f.name,
        site: f.site_id,
        type: f.billing_type || "",
        stage: f.stage,
      };
      if (mode === "patient")
        return f.members.map((m) =>
          statement({ ...base, id: m.patient_id, name: m.name, provider: m.provider }, [m], today),
        );
      return [
        statement(
          { ...base, id: f.patient_id, name: f.name, provider: f.provider },
          f.members,
          today,
        ),
      ];
    });
  }
  const routine = (date, threshold) =>
    !threshold || (threshold === "none" ? !date : !date || date <= threshold);
  function subset(list, q, today) {
    const term = q.search?.trim().toLowerCase() || "";
    return list
      .filter((r) => {
        if (r.due < Number(q.min || 0) || (q.max != null && q.max !== "" && r.due > Number(q.max)))
          return false;
        if (
          (q.provider && q.provider !== r.provider) ||
          (q.office && q.office !== String(r.site || "none")) ||
          (q.type && q.type !== r.type)
        )
          return false;
        if (
          q.owner &&
          !r.members.some((m) =>
            m.linked_tasks?.some(
              (t) => t.status === "open" && String(t.assignee_id || "none") === q.owner,
            ),
          )
        )
          return false;
        if (q.age && age(r) < Number(q.age)) return false;
        if (
          term &&
          !r.members.some(
            (m) => m.name.toLowerCase().includes(term) || `#${m.patient_id}` === term,
          ) &&
          !r.guarantor.toLowerCase().includes(term)
        )
          return false;
        if (
          q.promise &&
          !r.members.some(
            (m) => m.promise && (q.promise === "any" || q.promise === m.promise.status),
          )
        )
          return false;
        if (
          !routine(r.last_receipt?.date, q.paid) ||
          !routine(r.last, q.billed) ||
          !routine(r.last_contact, q.called)
        )
          return false;
        if (
          (q.cover === "open" && !r.insurance) ||
          (q.cover === "none" && r.insurance) ||
          (q.plan === "yes" && !r.plans) ||
          (q.plan === "no" && r.plans)
        )
          return false;
        if ((q.visits === "future" && !r.next_visit) || (q.visits === "none" && r.next_visit))
          return false;
        switch (q.status) {
          case "all":
            return !!(r.due || r.credit || r.last || r.members.some((m) => m.outcome));
          case "credit":
            return r.credit > 0;
          case "promise":
            return r.promise_cents > 0;
          case "hold":
            return r.held;
          case "due":
            return !!r.next && r.next <= today;
          case "contact":
            return !r.held && r.due > 0 && !r.next;
          default:
            return r.due > 0;
        }
      })
      .sort((x, y) => {
        const name = x.name.localeCompare(y.name) || x.id - y.id;
        const amount = y.due - x.due;
        switch (q.sort) {
          case "name":
            return name;
          case "amount":
            return amount || name;
          case "age":
            return age(y) - age(x) || amount || name;
          case "receipt":
            return (x.last_receipt?.date || "").localeCompare(y.last_receipt?.date || "") || name;
          case "billed":
            return x.last.localeCompare(y.last) || name;
          case "contact":
            return x.last_contact.localeCompare(y.last_contact) || name;
          default:
            return x.pressure - y.pressure || age(y) - age(x) || amount || name;
        }
      });
  }
  function csv(list, site) {
    return [
      [
        "Name",
        "Chart",
        "Guarantor",
        "Guarantor chart",
        "Home office of guarantor",
        "Provider",
        "Billing type",
        "Balance due (cents)",
        "Credits (cents)",
        "Current (cents)",
        "31–60 (cents)",
        "61–90 (cents)",
        "91+ (cents)",
        "Last patient payment",
        "Net payment (cents)",
        "Last statement",
        "Last contact",
        "Promise remaining (cents)",
        "Next task",
        "Hold",
        "Open claims",
        "Payment plan",
        "Last visit",
        "Next visit",
      ],
      ...list.map((r) => [
        r.name,
        r.id,
        r.guarantor,
        r.head,
        site(r.site),
        r.provider || "",
        r.type,
        r.due,
        r.credit,
        ...r.aging,
        r.last_receipt?.date || "",
        r.last_receipt?.amount_cents ?? "",
        r.last,
        r.last_contact,
        r.promise_cents,
        r.next,
        r.held ? "Yes" : "No",
        r.insurance ? "Yes" : "No",
        r.plans ? "Yes" : "No",
        r.last_visit,
        r.next_visit,
      ]),
    ];
  }
  return { promises, sum, age, groups, subset, csv };
})();
if (typeof module !== "undefined") module.exports = arModel;
