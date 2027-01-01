"use strict";
const inquiryResults = (() => {
  const by = (x, id, missing) =>
    x ? { key: String(id), name: x } : { key: "none", name: missing };
  function group(item, key, labels) {
    const q = item.inquiry;
    const who =
      key === "owner"
        ? item.reg
          ? item.owner
          : q.assignee
        : q.routing
          ? q.routing.assignee
          : q.assignee;
    const office = q.details.site,
      source = q.details.source;
    switch (key) {
      case "channel":
        return by(labels[q.channel] || q.channel, q.channel);
      case "office":
        return by(office?.name, office?.id, "No preference");
      case "rule":
        return by(
          q.routing?.rule ? q.routing.rule + " · v" + q.routing.version : null,
          q.routing?.policy_id + "-" + q.routing?.rule,
          "Manual or unmatched",
        );
      case "source":
        return by(
          source?.kind === "patient" ? "Patient referral" : source?.name,
          source?.id,
          "Unknown source",
        );
      case "owner":
      case "original":
        return by(who?.name, who?.id, "Unassigned");
      case "month":
        return by(q.received_on.slice(0, 7), q.received_on.slice(0, 7));
    }
  }
  function bucket(item) {
    const r = item.inquiry;
    if (
      (r.status === "closed" && r.events.at(-1)?.outcome === "duplicate") ||
      (item.last?.closed && item.last.outcome === "duplicate")
    )
      return "duplicate";
    if (r.status === "closed" || item.last?.closed) return "closed";
    if (item.attended) return "completed";
    if (item.booked) return "booked";
    if (item.reg) return "unbooked";
    return "open";
  }
  function metric(x) {
    const r = x.response;
    if (r.minutes !== null) return r.target ? (r.met ? "met" : "late") : "recorded";
    if (x.inquiry.status === "registered" || x.inquiry.status === "closed") return "none";
    if (!r.target) return "waiting";
    return r.overdue ? "overdue" : "pending";
  }
  function totals(rows) {
    const count = (f) => rows.filter(f).length;
    const delays = rows
      .map((r) => r.response.minutes)
      .filter((n) => n !== null)
      .sort((x, y) => x - y);
    const middle = Math.floor(delays.length / 2);
    const median = delays.length ? (delays[middle] + delays[(delays.length - 1) >> 1]) / 2 : null;
    const met = count((r) => metric(r) === "met");
    const measured = met + count((r) => metric(r) === "late");
    const attended = count((r) => r.attended);
    const linked = count((r) => r.booked);
    const charts = new Set(rows.filter((r) => r.reg).map((r) => r.reg.patient_id));
    return {
      count: rows.length,
      registered: count((r) => r.reg),
      newCharts: count((r) => r.reg?.created_chart),
      charts: charts.size,
      linked,
      attended,
      nowUnbooked: count((r) => r.needs),
      recovered: count((r) => r.replaced && r.booked),
      missed: count((r) => r.stage === "broken" || r.stage === "cancelled"),
      closed: count((r) => ["closed", "duplicate"].includes(bucket(r))),
      open: count((r) => bucket(r) === "open"),
      logged: delays.length,
      contacts: count((r) => r.response.conversation),
      median,
      met,
      measured,
      pending: count((r) => metric(r) === "pending"),
      overdue: count((r) => metric(r) === "overdue"),
      unrecorded: count((r) => metric(r) === "none"),
      targetRate: measured ? met / measured : null,
      rate: rows.length ? attended / rows.length : null,
    };
  }
  function report(items, filters, channels) {
    const f = filters;
    const cohort = items.filter(
      ({ inquiry: q }) => q.received_on >= f.from && q.received_on <= f.through,
    );
    const entries = cohort
      .filter((r) => {
        const q = r.inquiry;
        if (!f.duplicates && bucket(r) === "duplicate") return false;
        if (f.channel && f.channel !== q.channel) return false;
        if (f.site && f.site !== group(r, "office").key) return false;
        if (f.source && f.source !== group(r, "source").key) return false;
        if (f.stage && bucket(r) !== f.stage) return false;
        if (f.response && metric(r) !== f.response) return false;
        if (f.owner && group(r, "owner").key !== f.owner) return false;
        return true;
      })
      .sort(
        (a, b) =>
          b.inquiry.received_on.localeCompare(a.inquiry.received_on) || b.inquiry.id - a.inquiry.id,
      );
    const data = new Map();
    for (const r of entries) {
      const g = group(r, f.group, channels);
      if (!data.has(g.key)) data.set(g.key, { ...g, items: [] });
      data.get(g.key).items.push(r);
    }
    const groups = [...data.values()]
      .map((g) => ({ ...g, total: totals(g.items) }))
      .sort((a, b) =>
        f.group === "month"
          ? a.key.localeCompare(b.key)
          : b.total.count - a.total.count || a.name.localeCompare(b.name),
      );
    return {
      entries,
      groups,
      cohort,
      duplicates: cohort.filter((r) => bucket(r) === "duplicate").length,
      total: totals(entries),
    };
  }
  return { bucket, metric, report, totals, group };
})();
if (typeof module !== "undefined") module.exports = inquiryResults;
