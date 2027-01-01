"use strict";
const { test } = require("node:test"),
  assert = require("node:assert/strict"),
  ar = require("../static/ar-model.js");
const today = "2027-01-15";
function member(id, name, aging, rest = {}) {
  return {
    patient_id: id,
    name,
    net_due_cents: aging.reduce((a, b) => a + b, 0),
    status: "active",
    provider: "Demo",
    aging,
    excess_credit_cents: 0,
    ...rest,
  };
}
const head = member(1, "Alex", [3000, 0, 0, 0], {
  last: "2027-01-12",
  last_visit: "2027-01-13",
  next_visit: "2027-03-06",
  last_receipt: { entry_id: 1, date: "2027-01-13", amount_cents: 600 },
});
const spouse = member(4, "Jamie", [0, 2700, 0, 800], {
  next_visit: "2027-03-01",
  last_receipt: { entry_id: 7, date: "2027-01-13", amount_cents: 900 },
  promise: { status: "missed", remaining_cents: 2100 },
  task: { id: 2, status: "open", due: today },
});
const child = member(7, "Sam", [0, 0, 0, 0], { excess_credit_cents: 8800 });
const other = member(8, "Pat", [0, 0, 700, 0], {
  payment_plan: true,
  open_claim: true,
  promise: { status: "met", remaining_cents: 0 },
});
const families = [
  {
    patient_id: 1,
    name: "Alex",
    site_id: 12,
    provider: "Guarantor doctor",
    billing_type: "Standard",
    members: [head, spouse, child],
  },
  { patient_id: 8, name: "Pat", stage: "hold", members: [other] },
];
const grouped = ar.groups(families, "family", today);
const ids = (q, list = grouped) => ar.subset(list, q, today).map((r) => r.id);
test("receivables group aging and contacts once by guarantor without applying credit across patients", () => {
  assert.equal(grouped[0].due, 6500);
  assert.equal(grouped[0].credit, 8800);
  assert.deepEqual(grouped[0].aging, [3000, 2700, 0, 800]);
  assert.equal(grouped[0].promise_cents, 2100);
  assert.equal(grouped[0].next_visit, "2027-03-01");
  assert.equal(grouped[0].last_visit, "2027-01-13");
  assert.equal(grouped[0].last_receipt.amount_cents, 900);
  assert.deepEqual(
    ids({
      status: "due",
      promise: "missed",
      search: "Jamie",
      age: "3",
      provider: "Guarantor doctor",
    }),
    [1],
  );
  assert.deepEqual(ids({ status: "hold", visits: "none", plan: "yes", cover: "open" }), [8]);
  assert.deepEqual(ids({ paid: "2027-01-10" }), [8]);
  assert.deepEqual(ids({ paid: "2027-01-13" }), [1, 8]);
  assert.deepEqual(ids({ billed: "none", sort: "receipt" }), [8]);
  assert.deepEqual(ids({ min: 700, max: 6499 }), [8]);
});
test("receivables can report individual open, promised, covered and credit-only accounts", () => {
  const chart = ar.groups(families, "patient", today);
  assert.deepEqual(ids({ status: "open", provider: "Demo", sort: "amount" }, chart), [4, 1, 8]);
  assert.deepEqual(ids({ status: "promise", office: "12" }, chart), [4]);
  assert.deepEqual(ids({ status: "credit" }, chart), [7]);
  assert.deepEqual(ids({ search: "#4" }, chart), [4]);
  assert.deepEqual(ids({ status: "contact" }, chart), [1]);
  const csv = ar.csv(grouped, (id) => "Demo " + id);
  assert.equal(csv.length, 3);
  assert.ok(csv.every((r) => r.length === csv[0].length));
  assert.doesNotMatch(JSON.stringify(csv), /Jamie|Sam/);
});
test("match any open task by current owner or unassigned, ignoring completed tasks", () => {
  const memberWithWork = {
    ...head,
    linked_tasks: [
      { status: "done", assignee_id: 4 },
      { status: "open", assignee_id: 3 },
      { status: "open", assignee_id: null },
    ],
  };
  const rows = ar.groups([{ ...families[0], members: [memberWithWork] }], "family", today);
  assert.deepEqual(ids({ owner: "4" }, rows), []);
  assert.deepEqual(ids({ owner: "3" }, rows), [1]);
  assert.deepEqual(ids({ owner: "none" }, rows), [1]);
});
