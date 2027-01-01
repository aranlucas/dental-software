"use strict";
const { test } = require("node:test");
const assert = require("node:assert/strict");
const { aggregate, months } = require("../static/marketing-model.js");
const sample = () => ({
  days: 30,
  from: "2025-01-01",
  through: "2025-02-28",
  today: "2025-02-28",
  sources: [
    { id: 1, name: "A", kind: "campaign" },
    { id: 2, name: "A", kind: "campaign" },
    { id: 3, name: "Display", kind: "community" },
  ],
  leads: [
    {
      source_id: 1,
      received_on: "2025-01-09",
      status: "seen",
      handled: true,
      services: [
        { gross_cents: 10000, patient_cents: 1000, insurer_cents: 4500, other_cents: 1000 },
      ],
    },
    { source_id: 1, received_on: "2025-01-18", status: "booked", services: [] },
    { source_id: 2, received_on: "2025-02-20", status: "duplicate", services: [] },
    { source_id: 2, received_on: "2025-02-25", status: "prior", services: [] },
  ],
  spend: [
    { source_id: 1, amount_cents: 2100, day: "2025-01-10" },
    { source_id: 3, amount_cents: 1900, day: "2025-02-15" },
  ],
  budgets: [{ source_id: 3, month: "2025-02-01", amount_cents: 5000 }],
});
test("marketing costs on sources with no leads remain in totals, missing spend suppresses mixed rates", () => {
  const { rows, unknown, totals } = aggregate(sample());
  assert.equal(rows.length, 3);
  assert.equal(unknown, 1);
  assert.equal(totals.spent, 4000);
  assert.equal(totals.inquiries, 4);
  assert.equal(totals.booked, 2);
  assert.equal(totals.seen, 1);
  assert.equal(totals.perContact, null);
  assert.equal(totals.perVisit, null);
  assert.equal(totals.observation, 2);
  assert.equal(rows.find((x) => x.source.id === 3).perContact, null);
});
test("an explicit zero is separate from missing spend and payment credit excludes noncash offsets", () => {
  const data = sample();
  data.spend.push({ source_id: 2, day: "2025-02-14", amount_cents: 0 });
  const { totals, unknown } = aggregate(data);
  assert.equal(unknown, 0);
  assert.equal(totals.perContact, 1000);
  assert.equal(totals.perVisit, 4000);
  assert.equal(totals.gross, 10000);
  assert.equal(totals.received, 5500);
  assert.equal(totals.collectionMultiple, 1.375);
  assert.equal(totals.netReceipts, 1500);
  const { rows } = aggregate(data, { source: "2" });
  assert.equal(rows.length, 1);
  assert.equal(rows[0].perContact, 0);
  assert.equal(rows[0].collectionMultiple, null);
});
test("source keys, partial months and contact date group independently of service dates", () => {
  const { rows, totals } = aggregate(sample(), { source: "1", group: "month" });
  assert.equal(rows.length, 1);
  assert.equal(rows[0].month, "2025-01");
  assert.equal(totals.perBooking, 1050);
  assert.equal(totals.conversion, 0.5);
  assert.deepEqual(months("2024-11-25", "2025-02-03"), [
    "2024-11",
    "2024-12",
    "2025-01",
    "2025-02",
  ]);
});
