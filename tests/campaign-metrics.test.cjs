"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const { aggregate, totals } = require("../static/campaign-metrics.js");
const booked = { completed: false, fees_cents: 9900, applied_cents: 200 };
const seen = { completed: true, fees_cents: 5000, applied_cents: 4400 };
const portal = {
  run_id: 21,
  patient_id: 1,
  date: "2027-01-03",
  channel: "portal",
  stage: "posted",
  purpose: "event",
  site_id: 0,
  source_id: 70,
  seen: "yes",
  reply: "yes",
  replies: 2,
  visits: [booked, seen],
};
const email = {
  run_id: 33,
  patient_id: 1,
  date: "2027-02-02",
  channel: "email",
  stage: "delivered",
  site_id: null,
  source_id: null,
  open: true,
  visits: [],
};
test("one booking conversion per released recipient with distinct people across campaigns", () => {
  const rows = [
    portal,
    email,
    { ...portal, patient_id: 3, seen: null, reply: null, replies: 0, visits: [seen] },
  ];
  const { all, groups } = aggregate(rows);
  assert.equal(all.charts, 2);
  assert.equal(all.reached, 3);
  assert.equal(all.visits, 3);
  assert.equal(all.attended, 2);
  assert.equal(all.fees, 10000);
  assert.equal(all.applied, 8800);
  assert.equal(all.readRate, 0.5);
  assert.equal(all.replyRate, 0.5);
  assert.equal(all.replies, 2);
  assert.equal(all.conversion, 2 / 3);
  assert.equal(all.open, 1);
  assert.equal(groups.length, 2);
  assert.equal(aggregate(rows, { group: "month" }).groups[0].key, "2027-02");
  assert.equal(aggregate(rows, { group: "source", source: "0", site: "all" }).all.charts, 1);
  assert.equal(aggregate(rows, { group: "channel", purpose: "event", site: "0" }).all.reached, 2);
  assert.equal(aggregate(rows, { channel: "email", run: "21" }).rows.length, 0);
});
test("outside success excludes unreported, withheld and expired recipients and has no read estimate", () => {
  const rows = [
    "delivered",
    "failed",
    "exported",
    "not_sent",
    "skipped",
    "cancelled",
    "expired",
    "scheduled",
    "waiting",
  ].map((stage, i) => ({ ...email, patient_id: i + 1, stage }));
  const t = totals(rows);
  assert.equal(t.approved, 9);
  assert.equal(t.waiting, 2);
  assert.equal(t.withdrawn, 4);
  assert.equal(t.outsideRate, 0.5);
  assert.equal(t.pending, 1);
  assert.equal(t.reached, 1);
  assert.equal(t.replyRate, null);
  assert.equal(t.readRate, null);
  assert.equal(t.conversion, 0);
  assert.equal(totals([]).conversion, null);
  assert.equal(totals(rows.slice(2)).outsideRate, null);
});
