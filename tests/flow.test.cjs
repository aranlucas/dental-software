"use strict";
const test = require("node:test"),
  assert = require("node:assert/strict");
const F = require("../static/flow-model.js");
const time = (mm) => `2026-03-04T10:${String(mm).padStart(2, "0")}:00Z`;
const person = (name, id = 4) => ({ name, id });
const visit = (id, pid = 1) => ({
  id,
  patient_id: pid,
  provider: "Morgan",
  operatory: "2",
  start: time(0),
  arrived_at: time(3),
  seated_at: time(15),
  completed_at: time(31),
  dismissed_at: time(52),
  status: "completed",
});
const event = (id, action, mm, data = {}) => ({
  id,
  action,
  appointment_id: 2,
  patient_id: 1,
  recorded_by: person("Pat"),
  created_at: time(mm),
  ...data,
});
const yes = { phone: true, email: true, visit: true, recare: true };
const take = event(10, "take", 33, {
  checks: { ...yes, phone: false, recare: false, visit: false },
});
const finish = event(11, "finish", 41, {
  checks: { ...yes, recare: false },
  decisions: { recare: "follow_up" },
  task_ids: [6],
  recorded_by: person("Dan", 9),
});
const input = () => ({
  site: () => 5,
  patients: [person("Alex Example", 1)],
  appointments: [visit(2), visit(3), { ...visit(4), status: "broken" }],
  tasks: [{ id: 6, patient_id: 1, status: "open" }],
  events: [finish, take],
});
test("only completed appointments count and gap resolution excludes details on file", () => {
  const list = F.index(input());
  const x = list.find((v) => v.id === 2);
  const report = F.aggregate(list);
  assert.equal(report.total, 2);
  assert.equal(report.closed, 1);
  assert.equal(report.rate, 0.5);
  assert.deepEqual(x.result, {
    phone: "resolved",
    email: "existing",
    visit: "resolved",
    recare: "follow_up",
  });
  assert.equal(report.steps.email.rate, null);
  assert.equal(report.steps.phone.rate, 1);
  assert.equal(report.steps.recare.rate, 0);
  assert.equal(report.steps.recare.follow, 1);
  assert.equal(report.open, 1);
  assert.equal(report.times.checkout.median, 8);
  assert.equal(report.times.chair.median, 16);
  assert.equal(report.times.total.median, 49);
  assert.equal(Object.hasOwn(x, "review"), false);
});
test("releasing a visit keeps the initial gaps and assigns credit at closing", () => {
  const src = input();
  src.events.push(
    event(15, "release", 44),
    event(16, "take", 46, { checks: yes }),
    event(19, "finish", 51, { checks: yes }),
  );
  src.events[0] = event(11, "release", 42);
  const x = F.index(src).find((v) => v.id === 2);
  assert.equal(x.checkout, 18);
  assert.equal(x.owner, "Pat");
  assert.equal(x.result.visit, "resolved");
});
test("reopening resets the cycle without counting the same old follow-up twice", () => {
  const src = input();
  src.events.push(event(12, "reopen", 42));
  const first = F.index(src).find((v) => v.id === 2);
  assert.equal(first.closed, false);
  assert.equal(first.stage, "reopened");
  assert.equal(first.checkout, null);
  assert.equal(first.open, 1);
  src.events.push(
    event(13, "take", 43, { checks: yes }),
    event(14, "finish", 44, { checks: yes, task_ids: [6] }),
  );
  const second = F.index(src).find((v) => v.id === 2);
  assert.equal(second.tasks, 1);
  assert.equal(second.open, 1);
  assert.equal(second.checkout, 1);
  assert.equal(second.result.visit, "existing");
});
test("billing decisions, staff and tasks must match both visit and patient", () => {
  const src = input();
  src.reviews = [
    event(77, "review", 44, { payment_outcome: "later" }),
    event(78, "review", 45, { patient_id: 55, payment_outcome: "received" }),
  ];
  src.tasks[0].patient_id = 55;
  src.events.push(event(81, "reopen", 52, { patient_id: 55 }));
  const x = F.index(src).find((v) => v.id === 2);
  assert.equal(x.review, "later");
  assert.equal(x.open, 0);
  assert.equal(x.closed, true);
  assert.equal(F.index(src).find((v) => v.id === 3).review, "unreviewed");
});
test("exclude missing and inverted times, keep zero and accept timezone offsets", () => {
  assert.equal(F.elapsed(time(30), time(20)), null);
  assert.equal(F.elapsed("", time(20)), null);
  assert.equal(F.elapsed(time(30), "invalid"), null);
  assert.equal(F.elapsed("2026-03-04T02:05:00-08:00", time(10)), 5);
  assert.deepEqual(F.metrics([null, 0, 4, 9, 10, NaN], 5), {
    count: 4,
    median: 6.5,
    p90: 10,
    over: 2,
  });
  assert.equal(F.metrics([], 0).median, null);
});
test("scope by location and staff, drill to exceptions and use a strict wait limit", () => {
  const all = F.index(input()),
    base = { from: "2026-03-04", to: "2026-03-04", limit: 12 };
  assert.equal(F.select(all, { ...base, site: "5", view: "exception" }).length, 1);
  assert.equal(F.select(all, { ...base, ownerId: "9", view: "follow" })[0].id, 2);
  assert.equal(F.select(all, { ...base, view: "long" }).length, 0);
  assert.equal(F.select(all, { ...base, view: "long", limit: 11 }).length, 2);
  assert.equal(F.select(all, { ...base, site: "4" }).length, 0);
  assert.equal(F.select(all, { ...base, to: "2026-03-03" }).length, 0);
  assert.equal(F.groups(all, "owner", 10).length, 2);
  assert.equal(F.groups(all, "day", 10)[0].summary.total, 2);
});
