"use strict";
const test = require("node:test"),
  assert = require("node:assert/strict"),
  M = require("../static/metrics.js");
const when = "2028-02-29",
  source = (kind, amount_cents, extra = {}) => ({
    id: 1,
    kind,
    amount_cents,
    service_date: when,
    patient_id: 1,
    ...extra,
  });
const visit = (id, status, day = when, extra = {}) => ({
  id,
  patient_id: 1,
  start: `${day}T09:00`,
  end: `${day}T10:00`,
  status,
  provider: "Dr A",
  ...extra,
});
const filters = {
  from: "2028-02-01",
  to: when,
  site_id: null,
  provider: "",
  compare: "prior",
  grouping: "auto",
};
const location = (a) => a.site || 0;
test("posted production and collection signs reconcile to the ledger including returns", () => {
  const ledger = [
    source("charge", 7000),
    source("adjustment", -950),
    source("payment", -3199),
    source("payment", -2751, { claim_id: 29 }),
    source("refund", 410, { refund_recipient_type: "payer" }),
  ];
  const r = M.performance({ ledger }, filters, location);
  assert.equal(r.total.production, 6050);
  assert.equal(r.total.collections, 5540);
  assert.equal(
    r.total.production - r.total.collections,
    ledger.reduce((s, l) => s + l.amount_cents, 0),
  );
  assert.equal(r.total.payerPaid, 2751);
  assert.equal(r.total.patientPaid, 3199);
  assert.equal(r.series.length, 29);
  assert.equal(r.series[0].total.production, 0);
  assert.equal(r.series.at(-1).total.production, 6050);
  assert.equal(r.previous.production, 0);
  assert.throws(
    () => M.sum([{ production: Number.MAX_SAFE_INTEGER }, { production: 2 }]),
    /exceed/,
  );
});
test("provider and office filters use captured attribution and first-ever completed visit before filtering", () => {
  const state = {
    ledger: [
      source("charge", 300, { provider: "Dr B", service_location: { id: 2 } }),
      source("payment", -600, { service_location: { id: 2 } }),
    ],
    appointments: [
      visit(2, "completed", when, { site: 2, provider: "Dr B" }),
      visit(1, "completed", "2028-01-31"),
      visit(3, "completed", when, { site: 2, provider: "Dr B", patient_id: 4 }),
    ],
  };
  const r = M.performance(state, { ...filters, site_id: 2, provider: "Dr B" }, location);
  assert.equal(r.total.completed, 2);
  assert.equal(r.total.first, 1);
  assert.equal(r.total.production, 300);
  assert.equal(r.total.collections, 0);
  assert.equal(M.performance(state, filters, location).previous.completed, 1);
  assert.equal(M.performance(state, { ...filters, site_id: 0 }, location).total.completed, 0);
});
test("booked fee forecast counts remaining work only once and tracks broken and cancelled visits", () => {
  const state = {
    appointments: [
      visit(1, "completed"),
      visit(2, "broken"),
      visit(3, "cancelled"),
      visit(4, "scheduled", when, { procedure_ids: [5, 6, 7, 8] }),
      visit(9, "scheduled", when, { procedure_ids: [5] }),
    ],
    procedures: [
      { id: 5, status: "accepted", fee_cents: 2250, patient_id: 1 },
      { id: 6, status: "completed", fee_cents: 100, patient_id: 1 },
      { id: 7, status: "planned", fee_cents: 300, patient_id: 2 },
      { id: 8, status: "proposed", fee_cents: 450, patient_id: 1 },
    ],
  };
  const r = M.performance(state, filters, location);
  assert.equal(r.total.broken, 1);
  assert.equal(r.total.cancelled, 1);
  assert.equal(r.total.minutes, 180);
  assert.equal(r.total.scheduled, 2);
  assert.equal(r.total.forecast, 2250);
  const viaBilling = { appointments: state.appointments, billable_services: state.procedures };
  assert.equal(M.performance(viaBilling, filters, location).total.forecast, 2250);
});
test("prorated goals use the latest revision, exact scope and real calendar lengths", () => {
  const entry = (month, amt) => ({
    month,
    scope: { provider: "", site_id: null },
    production_cents: amt,
    collections_cents: amt,
    completed: 10,
  });
  const g = [
    entry("2028-01-01", 3100),
    entry("2028-02-01", 2900),
    entry("2028-02-01", 5800),
    { ...entry("2028-02-01", 20000), scope: { provider: "Dr B", site_id: null } },
  ];
  const target = M.targets(g, filters, "2028-01-31", "2028-03-01");
  assert.equal(target.production, 5900);
  assert.deepEqual(target.missing, ["2028-03"]);
  assert.equal(target.days, 30);
  assert.equal(M.targets(g, { ...filters, site_id: 21 }, "2028-01-01", when).production, 0);
});
test("calendar calculations handle partial weeks, leap days and comparisons", () => {
  assert.deepEqual(M.dates("2028-01-02", "week"), ["2027-12-27", "2028-01-02"]);
  assert.deepEqual(M.dates("2028-01-02", "previous"), ["2027-12-01", "2027-12-31"]);
  assert.deepEqual(M.dates("2028-09-12", "quarter"), ["2028-07-01", "2028-09-12"]);
  assert.deepEqual(M.prior("2028-02-01", when, "year"), ["2027-02-01", "2027-02-28"]);
  assert.deepEqual(M.prior("2028-02-01", when, "prior"), ["2028-01-03", "2028-01-31"]);
  const series = M.series("2028-01-02", "2028-01-08", "week", []);
  assert.equal(series[0].to, "2028-01-02");
  assert.equal(series[1].to, "2028-01-08");
  assert.throws(() => M.check("2027-02-29", "2027-03-01"));
  assert.throws(() => M.check("2028-01-01", "2029-01-01"));
});
test("treatment outreach separates attached care and tracks only the chosen option", () => {
  const state = {
    procedures: [
      "planned",
      "planned",
      "proposed",
      "accepted",
      "accepted",
      "declined",
      "completed",
    ].map((status, i) => ({ status, id: i + 1, created_at: when })),
    appointment_queue: [{ status: "planned", procedure_ids: [1] }],
    recalls: [{ status: "due", procedure_ids: [2] }],
    appointments: [
      { status: "scheduled", procedure_ids: [4] },
      { status: "broken", procedure_ids: [5] },
    ],
    treatment_cases: [
      {
        status: "accepted",
        created_at: when,
        selected_option: 1,
        options: [{ total_cents: 500 }, { total_cents: 240 }],
        events: [
          { status: "accepted", recorded_at: when },
          { status: "reconsider", recorded_at: "later" },
        ],
      },
    ],
  };
  const { open, decisions } = M.treatment(state, (x) => x);
  assert.deepEqual(
    open.map((p) => [p.id, p.link]),
    [
      [1, "queue"],
      [2, "recall"],
      [5, "free"],
    ],
  );
  assert.equal(decisions[0].accepted, 240);
  assert.equal(decisions[0].decided, when);
});
test("carry-forward entries and their corrections never appear as new activity", () => {
  const ledger = [
    source("opening", 4550),
    source("adjustment", -250, { opening_adjustment_id: 1 }),
    source("opening", -1500),
    source("charge", 6500),
    source("adjustment", -100),
  ];
  const r = M.performance({ ledger }, filters, location);
  assert.equal(r.total.adjustments, -100);
  assert.equal(r.total.production, 6400);
  assert.equal(r.total.collections, 0);
});
