"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const P = require("../static/pivot-model.js");
const today = "2028-02-29";
const opts = {
  dims: { provider: "", room: "", status: "", month: "", patient: "", weekday: "" },
  measures: {
    count: "",
    people: "",
    attendance_rate: "",
    minutes: "",
    production: "",
    collections: "",
  },
};
const layout = {
  period: "year",
  rows: ["provider", "room"],
  column: "month",
  metrics: ["count", "people", "attendance_rate", "minutes"],
  filters: [],
  order: "descending",
};
function visit(id, pid, provider, day, status, room = "A") {
  return {
    id,
    patient_id: pid,
    status,
    provider,
    operatory: room,
    start: `${day}T08:30`,
    end: `${day}T09:00`,
  };
}
const appointments = [
  visit(4, 2, "Beta", "2028-02-08", "cancelled"),
  visit(3, 1, "Beta", today, "completed"),
  visit(2, 1, "Alpha", "2028-02-03", "broken", "B"),
  visit(1, 1, "Alpha", "2028-01-08", "completed"),
  visit(5, 6, "Alpha", "2028-01-03", "scheduled"),
  visit(6, 6, "Zeta", "2026-05-03", "completed"),
];
const facts = P.records({ appointments }, "appointments", today);
test("cross-tab totals recalculate distinct patients and weighted attendance across nested groups", () => {
  const report = P.build(facts, layout, today, opts);
  assert.deepEqual(report.columns, ["2028-01", "2028-02"]);
  assert.equal(report.groups.length, 2);
  assert.deepEqual(
    report.flat.map((g) => g.path),
    [["Alpha"], ["Alpha", "A"], ["Alpha", "B"], ["Beta"], ["Beta", "A"]],
  );
  assert.deepEqual(report.groups[0].total.values, [3, 2, 50, 60]);
  assert.deepEqual(report.groups[1].total.values, [2, 2, 100, 30]);
  assert.deepEqual(report.total.total.values, [5, 3, 200 / 3, 90]);
  assert.equal(report.groups[1].cells[0], null);
  assert.deepEqual(
    report.groups[0].children[1].cells[1].items.map((r) => r.id),
    [2],
  );
  assert.deepEqual(report.total.cells[1].values, [3, 2, 50, 30]);
  assert.equal(P.measure(facts, "first"), 2);
});
test("criteria require all conditions on the same record and handle zero or undefined values", () => {
  const filters = [
    { field: "status", op: "is_not", value: "Completed" },
    { field: "provider", op: "contains", value: "ALP" },
    { field: "room", op: "is", value: "a" },
  ];
  const report = P.build(facts, { ...layout, filters }, today, opts);
  assert.deepEqual(report.total.total.values, [1, 1, null, 30]);
  assert.equal(report.total.total.items[0].id, 5);
  const noRows = P.build(
    facts,
    { ...layout, filters: [...filters, { field: "status", op: "excludes", value: "scheduled" }] },
    today,
    opts,
  );
  assert.deepEqual(noRows.total.total.values, [0, 0, null, 0]);
  assert.deepEqual(noRows.groups, []);
  assert.throws(() => P.build(facts, { ...layout, rows: ["month"] }, today, opts));
  assert.throws(() => P.build(facts, { ...layout, metrics: ["unknown"] }, today, opts));
  assert.throws(() =>
    P.build(facts, { ...layout, period: "custom", from: "2028-02-30", to: today }, today, opts),
  );
  assert.throws(() =>
    P.measure(
      [{ measures: { minutes: Number.MAX_SAFE_INTEGER } }, { measures: { minutes: 2 } }],
      "minutes",
    ),
  );
});
test("financial report uses signed ledger entries, leaves migrated balances out and preserves refunds", () => {
  const ledger = [
    ["charge", 15000],
    ["adjustment", -4000],
    ["payment", -8000],
    ["refund", 3500],
    ["opening", 10000],
    ["adjustment", -3000, 15],
  ].map(([kind, amount_cents, opening_adjustment_id], index) => ({
    id: index + 1,
    patient_id: 1,
    service_date: today,
    kind,
    amount_cents,
    opening_adjustment_id,
    claim_id: kind === "payment" ? 201 : null,
  }));
  const entries = P.records({ ledger }, "ledger", today);
  assert.equal(entries.length, 4);
  assert.equal(P.measure(entries, "production"), 11000);
  assert.equal(P.measure(entries, "collections"), 4500);
  assert.equal(P.measure(entries, "payerPaid"), 8000);
  assert.equal(P.measure(entries, "patientPaid"), 0);
  assert.equal(P.measure(entries, "refunds"), 3500);
  assert.equal(P.amount("collections"), true);
});
test("record dates and selected facts match claim, recall, procedure and contact definitions", () => {
  const when = "2028-02-29T12:00:00";
  const state = {
    claims: [
      {
        id: 1,
        service_date: today,
        patient_id: 2,
        status: "submitted",
        lines: [{}, {}],
        total_cents: 7000,
        plan_snapshot: { carrier: "Demo" },
      },
    ],
    recalls: [
      { id: 2, status: "due", kind: "Exam", due_date: today },
      { id: 3, status: "due", kind: "Hygiene", due_date: "2028-02-28" },
    ],
    procedures: [
      {
        id: 4,
        code: "EX",
        status: "completed",
        fee_cents: 3500,
        created_at: "2026-01-01",
        completed_at: when,
      },
    ],
    communications: [
      {
        id: 5,
        direction: "outbound",
        channel: "phone",
        created_at: when,
        task_id: 38,
        body: "Staff history",
      },
    ],
  };
  const claim = P.records(state, "claims", today)[0];
  assert.equal(claim.measures.lines, 2);
  assert.equal(claim.measures.paid_cents, 0);
  assert.equal(claim.dims.carrier, "Demo");
  assert.equal(P.measure(P.records(state, "recalls", today), "overdue"), 1);
  assert.equal(P.records(state, "procedures", today)[0].day, today);
  const contacts = P.records(state, "communications", today);
  assert.equal(P.measure(contacts, "followups"), 1);
  assert.equal(JSON.stringify(contacts).includes("Staff history"), false);
  assert.equal(P.dateFields("2027-01-01").week, "2026-12-28");
});
