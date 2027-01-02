"use strict";
const test = require("node:test"),
  assert = require("node:assert/strict"),
  R = require("../static/regions-model.js");
const scope = { provider: "", ids: null, compare: "prior", from: "2024-02-01", to: "2024-02-29" };
const rooms = { A: 1, B: 2 },
  assign = (room) => rooms[room] || 0;
const when = "2024-02-16";
const visit = (id, pid, room, provider, day = when) => ({
  id,
  patient_id: pid,
  start: day + "T09:00",
  end: day + "T10:00",
  status: "completed",
  operatory: room,
  provider,
});
const charge = (id, amount, site, kind = "charge", date = when) => ({
  id,
  patient_id: 10,
  service_date: date,
  kind,
  provider: "A",
  amount_cents: amount,
  service_location: site ? { id: site } : null,
});
const state = {
  office_sites: [
    { id: 1, name: "North", active: true },
    { id: 2, name: "West", active: false },
  ],
  appointments: [
    visit(2, 10, "A", "A"),
    visit(3, 10, "B", "B"),
    visit(4, 5, "B", "B"),
    visit(1, 5, "A", "A", "2024-01-15"),
  ],
  ledger: [
    charge(5, 10000, 1),
    charge(6, 19000, 2),
    charge(7, -1000, 2, "adjustment"),
    charge(8, -4000, 0, "payment"),
    charge(9, -5000, 2, "payment"),
    charge(10, 300, 2, "refund"),
    charge(11, 35360, 1, "opening"),
  ],
  performance_goals: [1, 2].map((site_id) => ({
    scope: { provider: "", site_id },
    month: "2024-02-01",
    production_cents: 50000,
    collections_cents: 10000,
    completed: 10,
  })),
};
const capacity = [
  [
    { day: when, room: "A", used: 1800, open: 3600, outside: 0 },
    { day: when, room: "B", used: 1800, open: 10800, outside: 600 },
  ],
  [],
];
function report(extra = {}, copy = state) {
  return R.comparison(copy, { ...scope, ...extra }, capacity, (a) => assign(a.operatory), assign);
}
test("office comparison recomputes ratios and unique patients for the group including unassigned receipts", () => {
  const r = report();
  assert.equal(r.total.patients, 2);
  assert.equal(r.rows[0].now.total.patients + r.rows[1].now.total.patients, 3);
  assert.equal(r.total.first, 1);
  assert.equal(r.total.completed, 3);
  assert.equal(r.total.production, 28000);
  assert.equal(r.total.collections, 8700);
  assert.equal(r.total.perVisit, 9333);
  assert.equal(r.total.perHour, 7000);
  assert.equal(r.total.utilization, 25);
  assert.equal(r.total.outside, 600);
  assert.equal(r.total.productionGoal, null);
  assert.equal(r.prior.completed, 1);
  assert.equal(r.rows[2].now.total.collections, 4000);
  assert.equal(R.exportValue("available", r.total.available), 3);
  assert.deepEqual(
    R.order(r.rows, "utilization", true).map((s) => s.id),
    [2, 1, 0],
  );
});
test("office and provider choices keep prior first visits, avoid duplicating groups and separate missing goals or denominators", () => {
  let r = report({ ids: [1, 2, 2] });
  assert.equal(r.total.collections, 4700);
  assert.equal(r.rows.length, 2);
  assert.equal(r.total.productionGoal, 100000);
  assert.equal(r.rows[1].active, false);
  r = report({ provider: "B", ids: [2], compare: "year" });
  assert.equal(r.total.patients, 2);
  assert.equal(r.total.first, 0);
  assert.equal(r.total.utilization, null);
  assert.equal(r.total.collectionRate, null);
  assert.equal(r.total.perHour, null);
  assert.deepEqual(r.previous, ["2023-02-01", "2023-02-28"]);
  assert.equal(R.exportValue("utilization", null), "");
  assert.throws(() => report({ ids: [] }), /Select/);
  assert.throws(() => report({ ids: [52] }), /Select/);
  assert.throws(() => report({ to: "2026-01-01" }), /366/);
  assert.throws(() => report({}, { ...state, ledger: [charge(20, 150, 99)] }), /unknown office/);
});
test("replacing or retiring a reporting region removes old memberships from the choices", () => {
  const rows = [
    { id: 1, active: true },
    { id: 2, active: true, previous_id: 1 },
    { id: 3, active: true },
    { id: 4, active: false, previous_id: 2 },
  ];
  assert.deepEqual(R.active(rows), [rows[2]]);
  assert.equal(R.delta(2.4, null), null);
  assert.equal(R.delta(-1, 3), -4);
});
test("regional targets require each active month and measure, using the latest revision per exact office scope", () => {
  const base = state.performance_goals[0];
  const first = { ...base, month: "2024-01-01", production_cents: 10000 };
  const reversed = { ...first, collections_cents: 0 };
  const q = { ...scope, from: "2024-01-01", ids: [1] };
  let view = report(q, { ...state, performance_goals: [first, reversed, base] });
  assert.equal(view.total.productionGoal, 60000);
  assert.equal(view.total.collectionsGoal, null);
  assert.equal(view.total.visitsGoal, 20);
  view = report(q, { ...state, performance_goals: [base] });
  assert.equal(view.total.productionGoal, null);
});
