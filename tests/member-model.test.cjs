"use strict";
const { test } = require("node:test"),
  assert = require("node:assert/strict");
const model = require("../static/member-model.js");
const bill = {
  signup_id: 11,
  payer_id: 1,
  payment_plan_id: 55,
  cycle: "monthly",
  price_cents: 25000,
  due_cents: 2500,
  late_cents: 100,
  balance_cents: 22000,
  status: "overdue",
};
const row = {
  id: 22,
  patient_id: 1,
  offer_id: 2,
  code: "CARE",
  name: "Care A",
  member: "First member",
  signer: "Alex Rivera",
  edition: 1,
  office_id: 1,
  office: "West",
  start: "2026-03-01",
  through: "2027-02-28",
  days_left: 30,
  status: "current",
  renewal: "ready",
  bill,
  price_cents: 15000,
  saved_cents: 5000,
  original_cents: 7000,
  discounted: 1,
  services: 1,
};
const rows = [
  row,
  {
    ...row,
    id: 23,
    patient_id: 4,
    member: "Second member",
    price_cents: 10000,
    saved_cents: 0,
    discounted: 0,
    office_id: 2,
    office: "South",
  },
];
test("membership balances count one schedule while savings, patient fees and usage follow the selected members", () => {
  const v = model.select(rows);
  assert.equal(v.due, 2500);
  assert.equal(v.late, 100);
  assert.equal(v.balance, 22000);
  assert.equal(v.price, 25000);
  assert.equal(v.people, 2);
  assert.equal(v.savings, 5000);
  assert.equal(v.used, 1);
  assert.equal(v.fees, 14000);
  const w = model.select(rows, { office: "2" });
  assert.equal(w.price, 10000);
  assert.equal(w.due, 2500);
  assert.equal(w.savings, 0);
  assert.equal(model.csv(v).length, 3);
  assert.equal(model.csv(v, true).length, 2);
  assert.equal(model.csv(v, true)[1][7], 22000);
});
test("membership filters use inclusive dates, distinct members, current terms and stable account matches", () => {
  assert.equal(
    model.select(rows, {
      window: "30",
      from: "2027-02-28",
      to: "2027-02-28",
      search: "alex",
      savings: "unused",
      billing: "overdue",
      cycle: "monthly",
    }).list.length,
    1,
  );
  assert.equal(model.select(rows, { window: "7" }).people, 0);
  assert.equal(model.select(rows, { savings: "used", search: "#4" }).people, 0);
  const list = [
    ...rows,
    { ...row, id: 12, status: "expired", days_left: -5, bill: { ...bill, signup_id: 2 } },
  ];
  assert.equal(model.select(list, { window: "90" }).list.length, 2);
  assert.equal(model.select(list).people, 2);
  assert.equal(model.select(list).bills.length, 2);
  assert.equal(model.select(rows, { sort: "savings" }).list[0].id, row.id);
});
