"use strict";
const campaignMetrics = (() => {
  const reached = (e) => ["posted", "delivered"].includes(e.stage);
  const rate = (count, total) => (total ? count / total : null);
  const distinct = (rows) => new Set(rows.map((x) => x.patient_id)).size;
  const sum = (rows, f) => rows.reduce((t, r) => t + f(r), 0);
  function totals(rows) {
    const contact = rows.filter(reached),
      posted = contact.filter((e) => e.stage === "posted"),
      booked = contact.filter((e) => e.visits.length),
      visits = booked.flatMap((e) => e.visits),
      seen = visits.filter((v) => v.completed),
      read = posted.filter((e) => e.seen),
      reply = posted.filter((e) => e.reply),
      outside = rows.filter((e) => e.channel !== "portal"),
      delivered = outside.filter((e) => e.stage === "delivered").length,
      failed = outside.filter((e) => e.stage === "failed").length,
      pending = outside.filter((e) => e.stage === "exported").length;
    return {
      approved: rows.length,
      charts: distinct(rows),
      posted: posted.length,
      delivered,
      failed,
      pending,
      withdrawn: rows.filter((e) =>
        ["cancelled", "skipped", "not_sent", "expired"].includes(e.stage),
      ).length,
      waiting: rows.filter((e) => ["scheduled", "waiting"].includes(e.stage)).length,
      outsideRate: rate(delivered, delivered + failed),
      read: read.length,
      reply: reply.length,
      replies: sum(reply, (r) => r.replies),
      readRate: rate(read.length, posted.length),
      replyRate: rate(reply.length, posted.length),
      reached: contact.length,
      open: contact.filter((e) => e.open).length,
      booked: booked.length,
      bookedCharts: distinct(booked),
      visits: visits.length,
      attended: seen.length,
      conversion: rate(booked.length, contact.length),
      seenCharts: distinct(booked.filter((r) => r.visits.some((v) => v.completed))),
      fees: sum(seen, (v) => v.fees_cents),
      applied: sum(seen, (v) => v.applied_cents),
    };
  }
  function aggregate(input, query = {}) {
    const rows = input.filter(
      (r) =>
        (!query.run || String(r.run_id) === String(query.run)) &&
        (!query.channel || query.channel === r.channel) &&
        (!query.purpose || query.purpose === r.purpose) &&
        (!query.source || String(query.source) === String(r.source_id || 0)) &&
        (!query.site || String(query.site) === String(r.site_id ?? "all")),
    );
    const buckets = new Map();
    for (const r of rows) {
      const key =
        query.group === "channel"
          ? r.channel
          : query.group === "month"
            ? r.date.slice(0, 7)
            : query.group === "source"
              ? String(r.source_id || 0)
              : String(r.run_id);
      if (!buckets.has(key)) buckets.set(key, []);
      buckets.get(key).push(r);
    }
    return {
      rows,
      all: totals(rows),
      groups: Array.from(buckets, ([key, items]) => ({ key, items, ...totals(items) })).reverse(),
    };
  }
  return { aggregate, totals, reached };
})();
if (typeof module !== "undefined") module.exports = campaignMetrics;
