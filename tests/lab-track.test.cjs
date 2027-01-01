"use strict";
const test = require("node:test"),
  assert = require("node:assert/strict");
const { closed, ready, stage, alarms, totals } = require("../static/lab-track-model.js");
const day = "2026-01-03",
  visit = { start: day + "T10:00", status: "scheduled" };
const c = {
  id: 1,
  provider: "Dr. Example",
  lab_snapshot: { name: "Lab" },
  laboratory_id: 2,
  slip_id: 8,
  appointment_id: 9,
  due_date: day,
  due_time: "10:00",
  status: "sent",
  cost_cents: 3000,
};
test("same-day appointments compare requested time and unconfirmed times separately from date overdue", () => {
  assert.deepEqual(alarms(c, visit, day, "09:30"), ["Return conflict"]);
  assert.deepEqual(alarms({ ...c, due_time: "" }, visit, day, "09:30"), ["Return conflict"]);
  assert.deepEqual(alarms({ ...c, due_time: "09:00" }, visit, day, "09:30"), [
    "Visit today",
    "Overdue",
  ]);
  assert.deepEqual(alarms(c, { ...visit, status: "cancelled" }, day), ["Relink visit"]);
  assert.deepEqual(alarms(c, visit, "2026-01-04"), ["Visit passed", "Overdue"]);
});
test("a detailed receipt requires review and a hold or missed follow-up stays visible", () => {
  const received = { ...c, status: "received", quality: "pending" };
  assert.ok(ready({ ...received, slip_id: null }));
  assert.equal(ready(received), false);
  assert.equal(stage(received), "Needs review");
  assert.deepEqual(alarms({ ...received, quality: "hold", check_on: day }, visit, day), [
    "On hold",
    "Follow-up due",
    "Review before visit",
  ]);
  assert.deepEqual(alarms({ ...received, quality: "approved" }, visit, day), []);
  assert.ok(closed({ ...c, status: "cancelled" }));
  assert.deepEqual(alarms({ ...c, status: "delivered" }, null, day), []);
});
test("lab performance counts receipt days against the promise at receipt and excludes corrected returns and cancelled estimates", () => {
  const e = (operation, id, data) => ({ operation, id, case_id: 1, ...data });
  const rows = [
    e("dispatch", 1, { shipping_cents: 250 }),
    e("receive", 2, { day, before: { due_date: day } }),
    e("return", 3, { return_kind: "remake", shipping_cents: 800 }),
    e("correct", 4, { target_id: 3 }),
    e("return", 5, { return_kind: "adjustment", shipping_cents: 100 }),
    e("receive", 6, { day: "2026-01-08", before: { due_date: "2026-01-05" } }),
  ];
  const cases = [c, { ...c, status: "cancelled", id: 2, provider: "P2" }];
  assert.deepEqual(totals(cases, rows), [
    {
      id: 2,
      name: "Lab",
      cases: 2,
      ordered: 3000,
      shipping: 350,
      receipts: 2,
      onTime: 1,
      returns: 1,
      remakes: 0,
      delivered: 0,
      cancelled: 1,
    },
  ]);
  assert.equal(totals(cases, rows, "provider").length, 2);
});
