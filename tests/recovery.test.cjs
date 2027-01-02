"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const { review, reminders } = require("../static/recovery-model.js");
const offset = (iso, days) => {
  const n = new Date(iso + "T12:00:00Z");
  n.setUTCDate(n.getUTCDate() + days);
  return n.toISOString().slice(0, 10);
};
const day = "2027-01-03";
const sample = () => ({
  backup_plans: [{ mode: "protected", separate: true, copy_days: 2, drill_days: 30 }],
  backup_checks: [
    {
      id: 11,
      storage: "external",
      snapshot_day: "2026-12-18",
      report: { protection: "age" },
      epoch: 0,
    },
    {
      id: 12,
      storage: "local",
      snapshot_day: "2027-01-02",
      report: { protection: "age" },
      epoch: 0,
    },
    { id: 13, storage: "offsite", snapshot_day: "2027-01-01", report: {}, epoch: 0 },
    {
      id: 14,
      storage: "offsite",
      snapshot_day: "2026-12-31",
      report: { protection: "age" },
      epoch: 0,
    },
  ],
  recovery_drills: [
    { id: 19, check_id: 11, drill_day: "2026-12-26" },
    { id: 20, check_id: 11, drill_day: "2026-12-19" },
    { id: 21, check_id: 13, drill_day: "2027-01-01" },
  ],
});
test("backup and restore dates use the newest qualifying snapshot and rehearsal separately", () => {
  const data = sample();
  const result = review(data, day, offset);
  assert.equal(result.snapshot, "2026-12-31");
  assert.equal(result.drill, "2026-12-26");
  assert.equal(result.copyDue, "2027-01-02");
  assert.equal(result.drillDue, "2027-01-25");
  assert.deepEqual(
    result.saved.map((d) => d.reason),
    ["Needs separate storage", "Needs encryption", "Checked", "Checked"],
  );
  assert.deepEqual(
    reminders(result, day).map((x) => x.priority),
    ["priority", undefined],
  );
  data.backup_plans.push({ mode: "either", copy_days: 2, drill_days: 14, separate: false });
  const any = review(data, day, offset);
  assert.equal(any.copyDue, "2027-01-04");
  assert.equal(any.drillDue, "2027-01-15");
});
test("retirement and restore keep the evidence but remove eligibility", () => {
  const data = sample();
  data.backup_retirements = [{ check_id: 11 }];
  let result = review(data, day, offset);
  assert.equal(result.drill, "");
  assert.equal(result.drillDue, day);
  assert.equal(result.saved.at(-1).drills.length, 2);
  data.recovery_epoch = 48;
  result = review(data, day, offset);
  assert.ok(result.saved.every((x) => !x.active));
  assert.deepEqual(
    reminders(result, day).map((x) => x.due),
    [day, day],
  );
  assert.equal(result.saved.length, 4);
  data.backup_plans.push({ mode: "off" });
  assert.deepEqual(reminders(review(data, day, offset), day), []);
  assert.deepEqual(reminders(review({}, day, offset), day), []);
});
