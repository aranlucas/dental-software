"use strict";
const { test } = require("node:test"),
  assert = require("node:assert/strict");
const model = require("../static/plan-model.js");
const example = {
  id: 21,
  patient_id: 8,
  name: "Alex Demo",
  title: "Example",
  signer: "Chris Demo",
  phone: "555-0100",
  started: "2027-02-21",
  site_id: 2,
  frequency: "monthly",
  patient_status: "active",
  status: "active",
  last_payment: null,
  first_open: "2027-01-01",
  next: { days: 2 },
  remaining_cents: 30000,
  due_cents: 12000,
  overdue_cents: 10000,
  interest_review_cents: 240,
  outside_cents: 0,
};
const select = (q, change = {}) => model.select([{ ...example, ...change }], q).list.length;
test("plan filters use inclusive dates and overlap when a plan is past due and has interest for review", () => {
  for (const state of ["attention", "due", "overdue", "review", "week"])
    assert.equal(select({ state }), 1);
  assert.equal(select({ state: "paid" }), 0);
  assert.equal(select({ state: "week" }, { next: { days: 8 } }), 0);
  assert.equal(select({ state: "week" }, { next: { days: 7 } }), 1);
  assert.equal(
    select({ start: "2027-02-21", end: "2027-02-21", frequency: "monthly", office: "2" }),
    1,
  );
  assert.equal(select({ end: "2027-02-20" }), 0);
  assert.equal(select({ office: "0" }), 0);
  assert.equal(select({ office: "0" }, { site_id: null }), 1);
  assert.equal(model.status(example), "overdue");
  assert.equal(model.status({ ...example, outside_cents: 10 }), "outside");
});
test("plan selection preserves contact holds, inactive charts and changed households", () => {
  for (const q of ["chris", " #21 ", "555-01", "example"]) assert.equal(select({ search: q }), 1);
  assert.equal(select({ attention: "contact" }), 1);
  for (const change of [
    { hold: true },
    { patient_status: "inactive" },
    { status: "archived" },
    { phone: "" },
    { household_changed: true },
  ])
    assert.equal(select({ attention: "contact" }, change), 0);
  assert.equal(select({ attention: "hold" }, { hold: true }), 1);
  assert.equal(select({ attention: "guarantor" }, { household_changed: true }), 1);
});
test("totals count distinct patients, never add estimates to debt, and do not mutate prior rows", () => {
  const second = {
    ...example,
    id: 22,
    due_cents: 15000,
    overdue_cents: 0,
    interest_review_cents: 0,
  };
  const input = [example, second],
    s = model.select(input, { sort: "amount" });
  assert.deepEqual(
    s.list.map((r) => r.id),
    [22, 21],
  );
  assert.equal(input[0].id, 21);
  assert.equal(s.patients, 1);
  assert.equal(s.due, 27000);
  assert.equal(s.overdue, 10000);
  assert.equal(s.review, 240);
  assert.equal(s.remaining, 60000);
});
