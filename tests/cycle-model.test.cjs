"use strict";
const { test } = require("node:test"),
  assert = require("node:assert/strict"),
  model = require("../static/cycle-model.js");
const rows = [
  {
    patient_id: 1,
    name: "Alex",
    members: [
      { patient_id: 1, name: "Alex" },
      { patient_id: 4, name: "Jamie Chen" },
    ],
    site_id: 20,
    net_due_cents: 8900,
    aging: [0, 0, 8900, 0],
    status: "ready",
    settings: { billing_type: "Private", method: "mail", message: "Statement note" },
    eligible: "2027-01-05",
    issues: [],
    excess_credit_cents: 300,
  },
  {
    patient_id: 7,
    name: "Sam",
    members: [{ patient_id: 7, name: "Sam" }],
    net_due_cents: 15100,
    aging: [15100, 0, 0, 0],
    status: "setup",
    issues: ["Review"],
    excess_credit_cents: 0,
  },
  {
    patient_id: 10,
    name: "Robin",
    members: [{ patient_id: 10, name: "Robin" }],
    net_due_cents: 0,
    aging: [0, 0, 0, 0],
    status: "settled",
    issues: [],
    excess_credit_cents: 0,
  },
];
const ids = (q) => model.selected(rows, q).map((r) => r.patient_id);
test("cycle filters use all member names, aging net of personal credits, category and head site", () => {
  assert.deepEqual(
    ids({ search: "  jAmIE", type: "Private", category: "owing", method: "mail", office: "20" }),
    [1],
  );
  assert.deepEqual(ids({ search: "#4" }), [1]);
  assert.deepEqual(ids({ search: "#14" }), []);
  assert.deepEqual(ids({ age: "2" }), [1]);
  assert.deepEqual(ids({ age: "3" }), []);
  assert.deepEqual(ids({ category: "owing", office: "none" }), [7]);
  assert.deepEqual(ids({ sort: "oldest" }), [1, 7, 10]);
  assert.deepEqual(ids({ sort: "cycle" }), [1, 10, 7]);
  assert.deepEqual(ids({ sort: "amount" }), [7, 1, 10]);
  assert.equal(rows[0].patient_id, 1);
});
test("billing export summarizes only the filtered guarantors, excludes notes and dependent names", () => {
  const csv = model.csv(model.selected(rows, { search: "Jamie" }), (id) => `Home ${id}`);
  assert.equal(csv.length, 2);
  assert.equal(csv[0].length, csv[1].length);
  assert.ok(csv[1].includes("Home 20"));
  assert.doesNotMatch(JSON.stringify(csv), /Statement note|Jamie|Robin/);
});
