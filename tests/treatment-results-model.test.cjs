"use strict";
const { test } = require("node:test"),
  assert = require("node:assert/strict"),
  { report } = require("../static/treatment-results-model.js");
const l = { appointment_id: 1, fee_cents: 8010, completed: true };
const a = {
  date: "2028-02-01",
  patient_id: 1,
  channel: "phone",
  staff_id: 1,
  staff: "Harper",
  outcome: "no_answer",
  reached: false,
  bookings: [],
};
const b = {
  ...a,
  date: "2028-02-02",
  staff_id: 4,
  staff: "Alex",
  outcome: "connected",
  channel: "email",
  reached: true,
  bookings: [l, { ...l, fee_cents: 5000, completed: false }],
};
const r = {
  attempts: [
    a,
    b,
    { ...a, patient_id: 2 },
    { ...a, reached: true, bookings: [{ ...l, appointment_id: 4 }] },
  ],
  deferrals: [{ ...a, outcome: "snooze", channel: undefined }],
};
test("deduplicate patients and visits across outcome, staff and date groups and calculate weighted totals", () => {
  const report1 = report(r);
  assert.equal(report1.rows.length, 2);
  const t = report1.totals;
  assert.deepEqual(
    [t.contacts, t.reached, t.attempts, t.patients, t.bookings, t.scheduled, t.lines],
    [2, 1, 4, 2, 2, 1, 3],
  );
  assert.equal(t.fees, 21020);
  assert.equal(t.completed, 16020);
  assert.equal(t.perAttempt, 5255);
  assert.equal(t.bookedRate, 0.5);
  assert.equal(t.contactRate, 0.5);
  assert.equal(t.deferred, 1);
  assert.equal(report(r, { group: "day" }).rows[0].label, "2028-02-02");
});
test("filtered activity excludes internal deferrals from contact denominators and handles empty periods", () => {
  const t = report(r, { staff: "4", channel: "email", booked: "yes" }).totals;
  assert.equal(t.fees, 13010);
  assert.equal(t.bookings, 1);
  assert.equal(t.deferred, 0);
  assert.equal(report(r, { channel: "letter" }).totals.bookedRate, null);
  assert.equal(report({ attempts: [], deferrals: r.deferrals }).totals.perAttempt, null);
  assert.equal(report(r, { booked: "no" }).totals.patients, 2);
  assert.equal(report(r, { group: "channel" }).rows.length, 3);
});
