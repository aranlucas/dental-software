"use strict";
const marketingModel = (() => {
  const months = (from, to) => {
    let d = new Date(`${from.slice(0, 7)}-01T00:00:00Z`),
      out = [];
    while (d.toISOString().slice(0, 10) <= to) {
      out.push(d.toISOString().slice(0, 7));
      d.setUTCMonth(d.getUTCMonth() + 1);
    }
    return out;
  };
  const ratio = (amount, n) => (n ? amount / n : null);
  const key = (source, month, group) =>
    group === "source" ? String(source || 0) : `${source || 0}/${month}`;
  function aggregate(data, { group = "source", source = "", kind = "" } = {}) {
    const sources = new Map(data.sources.map((s) => [s.id, s])),
      buckets = new Map();
    const get = (sourceId, day) => {
      const s = sources.get(sourceId) || { id: 0, kind: "none", name: "Unattributed" };
      if ((source !== "" && String(s.id) !== String(source)) || (kind && s.kind !== kind))
        return null;
      const month = day.slice(0, 7);
      const id = key(s.id, month, group);
      if (!buckets.has(id))
        buckets.set(id, {
          id,
          source: s,
          month: group === "source" ? "" : month,
          leads: [],
          costs: [],
          plans: [],
        });
      return buckets.get(id);
    };
    for (const r of data.leads) get(r.source_id, r.received_on)?.leads.push(r);
    for (const r of data.spend) get(r.source_id, r.day)?.costs.push(r);
    for (const r of data.budgets) get(r.source_id, r.month)?.plans.push(r);
    const rows = [...buckets.values()]
      .map((b) => ({ ...b, ...stats(b.leads, b.costs, b.plans, data) }))
      .sort(
        (a, b) =>
          b.month.localeCompare(a.month) ||
          b.spent - a.spent ||
          b.inquiries - a.inquiries ||
          a.source.name.localeCompare(b.source.name) ||
          a.source.id - b.source.id,
      );
    const leads = rows.flatMap((r) => r.leads),
      costs = rows.flatMap((r) => r.costs),
      plans = rows.flatMap((r) => r.plans);
    const totals = stats(leads, costs, plans, data);
    const unknown = rows.filter((r) => r.unknown).reduce((n, r) => n + r.unknown, 0);
    if (unknown)
      for (const k of [
        "perContact",
        "perBooking",
        "perVisit",
        "productionMultiple",
        "collectionMultiple",
        "netReceipts",
      ])
        totals[k] = null;
    return { rows, totals, unknown };
  }
  function stats(leads, costs, plans, data) {
    const count = (status) => leads.filter((x) => status.includes(x.status)).length;
    const sum = (rows, k) => rows.reduce((n, r) => n + r[k], 0);
    const inquiries = leads.length,
      contacted = leads.filter((x) => x.handled).length,
      registered = count(["waiting", "booked", "seen", "outside", "prior"]),
      booked = count(["booked", "seen"]),
      seen = count(["seen"]),
      prior = count(["prior"]),
      duplicate = count(["duplicate"]);
    const lines = leads.flatMap((r) => r.services);
    const gross = sum(lines, "gross_cents"),
      received = sum(lines, "patient_cents") + sum(lines, "insurer_cents");
    const spent = sum(costs, "amount_cents"),
      budget = sum(plans, "amount_cents"),
      hasSpend = costs.length > 0;
    const paid = new Set(costs.map((x) => key(x.source_id, x.day.slice(0, 7), "month")));
    const unknown = new Set(
      leads
        .map((x) => key(x.source_id, x.received_on.slice(0, 7), "month"))
        .filter((k) => !paid.has(k)),
    ).size;
    const usable = hasSpend && unknown === 0;
    const observation = leads.filter(
      (r) =>
        new Date(Date.parse(r.received_on + "T00:00:00Z") + (data.days - 1) * 86400000)
          .toISOString()
          .slice(0, 10) > data.today,
    ).length;
    return {
      inquiries,
      contacted,
      registered,
      booked,
      seen,
      prior,
      duplicate,
      gross,
      received,
      spent,
      budget,
      hasSpend,
      hasPlan: plans.length > 0,
      observation,
      unknown,
      scheduledRate: ratio(booked, inquiries),
      conversion: ratio(seen, inquiries),
      showRate: ratio(seen, booked),
      perContact: usable ? ratio(spent, inquiries) : null,
      perBooking: usable ? ratio(spent, booked) : null,
      perVisit: usable ? ratio(spent, seen) : null,
      productionMultiple: usable ? ratio(gross, spent) : null,
      collectionMultiple: usable ? ratio(received, spent) : null,
      netReceipts: usable ? received - spent : null,
    };
  }
  return { months, aggregate };
})();
if (typeof module !== "undefined") module.exports = marketingModel;
