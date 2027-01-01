"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const { list } = require("../static/first-visits-model.js");
const { report, metric, bucket } = require("../static/inquiry-results-model.js");
const when = Date.parse("2027-02-05T10:00:00Z");
const filter = { from: "2027-02-01", through: "2027-02-05", group: "channel" };
const channels = { phone: "Phone", website: "Website" };
const contact = (id, channel, status, minutes = null) => ({
  id,
  channel,
  status,
  received_on: "2027-02-02",
  created_at: "2027-02-02T00:00:00Z",
  details: { contact: { name: "Private" } },
  assignee: { id: 2, name: "Desk" },
  routing: { target_minutes: 30, assignee: { id: 1, name: "Intake" } },
  events:
    minutes === null ? [] : [{ action: "attempted", recorded_at: `2027-02-02T00:${minutes}:00Z` }],
});
function data() {
  const first = contact(1, "phone", "registered", 15),
    later = contact(2, "website", "registered", 50),
    dup = contact(3, "phone", "closed", 20),
    waiting = contact(4, "phone", "new");
  dup.events.push({ action: "close", outcome: "duplicate" });
  first.registration_id = 101;
  later.registration_id = 102;
  const old = contact(5, "phone", "new");
  old.received_on = "2027-01-31";
  return {
    prospect_inquiries: [first, later, dup, waiting, old],
    prospect_registrations: [
      { id: 101, patient_id: 7, appointment_id: 11, created_chart: true },
      { id: 102, patient_id: 7, appointment_id: 12, created_chart: false },
    ],
    appointments: [
      { id: 11, status: "completed" },
      { id: 12, status: "broken" },
    ],
    patients: [{ id: 7 }],
  };
}
test("inquiry groups distinguish patients, registrations, missed visits and outstanding response targets", () => {
  const rows = list(data(), when);
  const z = report(rows, filter, channels);
  assert.equal(z.cohort.length, 4);
  assert.equal(z.total.count, 3);
  assert.equal(z.duplicates, 1);
  assert.equal(z.total.registered, 2);
  assert.equal(z.total.charts, 1);
  assert.equal(z.total.newCharts, 1);
  assert.equal(z.total.attended, 1);
  assert.equal(z.total.rate, 1 / 3);
  assert.equal(z.total.median, 32.5);
  assert.equal(z.total.met, 1);
  assert.equal(z.total.measured, 2);
  assert.equal(z.total.overdue, 1);
  assert.equal(z.total.targetRate, 0.5);
  assert.equal(z.total.missed, 1);
  assert.equal(z.total.nowUnbooked, 1);
  assert.equal(z.groups.length, 2);
  assert.equal(z.groups[0].total.count, 2);
  assert.equal(z.groups[1].total.linked, 0);
  assert.equal(metric(rows[3]), "overdue");
  assert.equal(bucket(rows[2]), "duplicate");
});
test("reports use current attribution after rebooking and support original staff, source and response filters", () => {
  const state = data();
  state.first_visit_reviews = [
    {
      registration_id: 102,
      assignee: { id: 3, name: "New owner" },
      appointment_id: 13,
      previous_appointment: state.appointments[1],
    },
  ];
  state.appointments.push({ id: 13, status: "scheduled", end: "2027-05-03T10:20:00Z" });
  const current = list(state, when);
  const r = report(
    current,
    { ...filter, group: "original", owner: "3", stage: "booked", response: "late" },
    channels,
  );
  assert.equal(r.groups[0].name, "Intake");
  assert.equal(r.total.linked, 1);
  assert.equal(r.total.recovered, 1);
  assert.equal(
    report(current, { ...filter, source: "none", duplicates: true }, channels).total.count,
    4,
  );
  assert.equal(report(current, { ...filter, site: "12" }, channels).total.rate, null);
});
test("patient referral groups expose a neutral description, while rule groups retain their published version", () => {
  const input = data(),
    q = input.prospect_inquiries[0];
  q.details.source = { id: 23, kind: "patient", name: "Referring patient identity" };
  q.routing.rule = "Campaign";
  q.routing.version = 7;
  q.routing.policy_id = 13;
  const rows = list(input, when);
  const names = (group) => report(rows, { ...filter, group }, channels).groups.map((g) => g.name);
  assert.ok(names("source").includes("Patient referral"));
  assert.ok(names("rule").includes("Campaign · v7"));
});
