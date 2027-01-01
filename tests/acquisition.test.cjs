"use strict";
const { test } = require("node:test");
const assert = require("node:assert/strict");
const { result } = require("../static/acquisition-model.js");
const one = {
  id: 41,
  name: "Sample",
  kind: "doctor",
  active: true,
  referred_on: "2026-12-14",
  assigned_version: 51,
};
const service = (n, provider, day) => ({
  day,
  procedure_id: n,
  charge_id: n * 2,
  provider,
  code: `EXAM${n}`,
  gross_cents: n * 1000,
  other_cents: 200,
  patient_cents: 500,
  insurer_cents: 300,
  open_cents: n * 1000 - 1000,
});
const data = {
  basis: "referrals",
  rows: [
    {
      patient_id: 1,
      patient: "Example",
      source: one,
      first_day: "2026-12-15",
      services: [service(1, "Dr. P", "2026-12-15"), service(2, "Dr. V", "2027-01-01")],
    },
    { patient_id: 7, patient: "Patient", source: one, first_day: null, services: [] },
    {
      patient_id: 4,
      patient: "Another",
      source: { ...one, id: 46, active: false },
      first_day: "2024-01-15",
      services: [service(3, "Dr. V", "2027-01-02")],
    },
  ],
};
test("referral groups and filters deduplicate across providers but keep separate sources with the same name", () => {
  const all = result(data, { group: "provider" });
  assert.equal(all.groups.length, 3);
  assert.equal(all.total.people, 3);
  assert.equal(all.total.treated, 2);
  assert.equal(all.total.fresh, 1);
  assert.equal(all.total.items, 3);
  assert.equal(all.total.mean_cents, 3000);
  assert.equal(all.total.paid_cents, 2400);
  assert.equal(all.total.open_cents, 3000);
  const sources = result(data, {});
  assert.equal(sources.groups.length, 2);
  assert.equal(sources.groups.find((g) => g.label.includes("#41")).summary.people, 2);
  const scoped = result(data, { provider: "Dr. V", search: "EXAM3" });
  assert.equal(scoped.total.people, 1);
  assert.equal(scoped.total.fresh, 0);
  assert.equal(scoped.total.gross_cents, 3000);
  assert.match(scoped.groups[0].label, /Archived/);
});
test("first-care and service months stay separate from referral months", () => {
  const referrals = result(data, { group: "month" });
  assert.deepEqual(
    referrals.groups.map((g) => g.label),
    ["2026-12"],
  );
  const services = result(
    { ...data, basis: "services", rows: [{ ...data.rows[0], source: null }] },
    { group: "month" },
  );
  assert.deepEqual(
    services.groups.map((g) => g.label),
    ["2026-12", "2027-01"],
  );
  assert.equal(services.groups[1].summary.fresh, 0);
  assert.equal(services.total.fresh, 1);
  const first = result({ ...data, basis: "first", rows: [data.rows[0]] }, { group: "month" });
  assert.equal(first.groups.length, 1);
  assert.equal(first.total.items, 2);
  assert.equal(first.total.people, 1);
});
