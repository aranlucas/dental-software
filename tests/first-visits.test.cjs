"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const { list, status, response } = require("../static/first-visits-model.js");
const now = Date.parse("2027-01-10T11:00:00Z");
test("first visit outcomes require explicit links and distinguish current attendance from an unanswered past booking", () => {
  const scheduled = { status: "scheduled", end: "2027-01-10T11:00:00Z" };
  assert.equal(status(scheduled, null, now - 1), "scheduled");
  assert.equal(status(scheduled, null, now), "unresolved");
  assert.equal(status({ ...scheduled, status: "seated" }, null, now), "seated");
  assert.equal(status(null, null, now), "unbooked");
  assert.equal(status(null, { closed: true }, now), "closed");
  const state = {
    patients: [{ id: 1 }],
    appointments: [
      { id: 2, patient_id: 1, status: "cancelled" },
      { id: 8, patient_id: 1, status: "completed" },
    ],
    prospect_inquiries: [{ id: 5, registration_id: 6, events: [], assignee: { id: 4 } }],
    prospect_registrations: [{ id: 6, patient_id: 1, appointment_id: 2 }],
    first_visit_reviews: [],
    tasks: [{ id: 3, status: "open" }],
  };
  assert.equal(list(state)[0].needs, true);
  assert.equal(list(state)[0].attended, false);
  state.first_visit_reviews.push({
    registration_id: 6,
    appointment_id: 8,
    previous_appointment: state.appointments[0],
    task_id: 3,
  });
  const booked = list(state)[0];
  assert.equal(booked.replaced, true);
  assert.equal(booked.activeTasks.length, 1);
  assert.equal(booked.attended, true);
  assert.equal(booked.needs, false);
  state.first_visit_reviews.push({ registration_id: 6, appointment_id: null });
  state.tasks[0].status = "done";
  const corrected = list(state)[0];
  assert.equal(corrected.activeTasks.length, 0);
  assert.equal(corrected.booked, false);
  assert.equal(corrected.stage, "unbooked");
});
test("first response uses the earliest recorded contact attempt and distinguishes a conversation", () => {
  const r = {
    routing: { target_minutes: 30 },
    created_at: "2027-01-10T10:00:00Z",
    events: [{ action: "assign", recorded_at: "2027-01-10T10:01:00Z" }],
  };
  assert.equal(response(r, now).overdue, true);
  assert.equal(response(r, now).minutes, null);
  r.events.push({ action: "attempted", recorded_at: "2027-01-10T11:30:00+01:00" });
  assert.deepEqual(response(r, now), {
    minutes: 30,
    target: 30,
    overdue: false,
    met: true,
    conversation: false,
  });
  r.events.push({ action: "contacted", recorded_at: "2027-01-10T10:54:00Z" });
  assert.equal(response(r, now).conversation, true);
  assert.equal(response(r, now).minutes, 30);
  r.routing.target_minutes = 15;
  assert.equal(response(r, now).met, false);
});
