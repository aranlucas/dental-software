"use strict";
const { test } = require("node:test");
const assert = require("node:assert/strict");
const ar = require("../static/provider-ar-model.js");
const line = (id, v) => ({
  id,
  provider: "Dr A",
  patient_id: id,
  patient: "Alex",
  site_id: 1,
  site: "South",
  opening_cents: 0,
  gross_cents: 0,
  adjustment_cents: 0,
  patient_cents: 0,
  insurance_cents: 0,
  other_cents: 0,
  closing_cents: 0,
  bucket: 0,
  code: "FILL",
  age_day: "2027-01-01",
  events: [],
  ...v,
});
const items = [
  line(1, {
    opening_cents: 5000,
    adjustment_cents: -1000,
    insurance_cents: 1000,
    closing_cents: 3000,
    bucket: 3,
    age_day: "2026-06-12",
    events: [{ kind: "applied", category: "insurance" }],
  }),
  line(2, {
    gross_cents: 5000,
    patient_cents: 3500,
    closing_cents: 1500,
    events: [{ kind: "applied", category: "patient" }],
  }),
  line(3, {
    provider: "Dr B",
    code: "EXAM",
    site_id: 2,
    site: "North",
    gross_cents: 1000,
    patient_cents: -500,
    closing_cents: 1500,
    events: [{ kind: "released", category: "patient" }],
  }),
  line(4, { credit: true, provider: "", other_cents: -7000, closing_cents: -7000, code: "" }),
];
const report = (options = {}) => ar.report(items, { ...ar.defaults(), ...options });
test("provider A/R balances both sides and computes a ratio from total dollars", () => {
  const { total, groups } = report();
  assert.equal(total.difference, 0);
  assert.equal(total.production, 5000);
  assert.equal(total.collected, 4000);
  assert.equal(total.rate, 80);
  assert.equal(total.closing, -1000);
  assert.equal(total.debits, 6000);
  assert.equal(total.credits, 7000);
  assert.equal(total.patients, 4);
  assert.deepEqual(total.aging, [3000, 0, 0, 3000]);
  assert.deepEqual(
    groups.map((g) => g.total.rate),
    [112.5, -50, null],
  );
});
test("provider A/R limits credits to unfiltered codes and providers and honors office and patient scope", () => {
  assert.equal(report({ sites: ["1"] }).total.credits, 7000);
  assert.equal(report({ sites: ["2"] }).total.credits, 0);
  assert.equal(report({ providers: ["Dr A"] }).total.credits, 0);
  assert.equal(report({ providers: ["Dr B"], account: "credits" }).rows.length, 0);
  assert.equal(report({ codes: ["FILL"] }).rows.length, 2);
  assert.equal(report({ term: "Alex #1" }).total.closing, 3000);
  assert.equal(report({ age: "3" }).rows.length, 1);
  assert.equal(report({ account: "released" }).total.collected, -500);
});
test("provider A/R groups unknown names independently of the credit pool and drills into a single scope", () => {
  const separate = ar.report([line(5, { provider: "", code: "" }), items[3]], ar.defaults());
  assert.deepEqual(
    separate.groups.map((g) => g.id),
    ["provider-", "credits"],
  );
  const site = report({ group: "site", focus: "site-1" });
  assert.equal(site.focus, "South");
  assert.equal(site.total.closing, 4500);
  assert.deepEqual(
    site.rows.map((r) => r.id),
    [1, 2],
  );
  assert.equal(report({ group: "procedure", focus: "code-EXAM" }).total.rate, -50);
  assert.equal(report({ group: "patient", focus: "patient-3" }).total.production, 1000);
});
