"use strict";
const { test, expect } = require("./practice.cjs");
async function start(practice, page) {
  const { api, click } = practice;
  const first_target = await page.evaluate(() => dayOffset(localDate(), 4));
  const second = await api("procedures", {
    patient_id: 1,
    code: "DEMO-2",
    description: "Follow-up",
    fee_cents: 2300,
  });
  const form = {
    patient_id: 1,
    name: "North visits",
    first_target,
    entries: [3, second.id].map((i, n) => ({
      reason: n ? "Second visit" : "Initial visit",
      provider: "Dr. Morgan",
      operatory: "Room 2",
      duration_minutes: 30,
      priority: "normal",
      procedure_ids: [i],
      after_days: n ? 4 : 0,
    })),
  };
  const view = await api("sequences/preview", form);
  const s = await api("sequences/create", {
    plan: form,
    digest: view.digest,
    confirm: true,
    request_id: "initial-sequence-revision-1",
  });
  await page.evaluate(() => load());
  await click("Treatment");
  await click("Visit sequences");
  return s;
}
test("review changed intervals and order, inspect earlier decisions and retire a handoff without closing its tasks", async ({
  practice,
  page,
}) => {
  const { api, modal, click, save, fill, shot } = practice;
  const s = await start(practice, page);
  await click("Revise order");
  await click("Move later");
  const cards = modal.locator(".sq-edit-card"),
    confirm = modal.getByRole("checkbox");
  await expect(cards.first()).toContainText("Second visit");
  await fill("Sequence name", "North follow-up");
  await fill("Reason for scheduling staff", "Use the new sequence");
  await confirm.check();
  await fill("Days before visit 2", "21");
  await expect(confirm).not.toBeChecked();
  const date = await page.evaluate((d) => dayOffset(d, 21), s.first_target);
  await expect(cards.last()).toContainText(date);
  await confirm.check();
  await save("Save new version");
  await page.locator(".sq-versions summary").click();
  const history = page.locator(".sq-versions");
  await expect(history).toContainText("Version 2 · North follow-up");
  await expect(history).toContainText("Use the new sequence");
  await expect(history).toContainText("Version 1 · North visits");
  await expect(page.locator(".sq-visit").first()).toContainText("Second visit");
  await history.scrollIntoViewIfNeeded();
  await shot("sequence-history");
  await click("Retire sequence");
  await expect(modal.getByLabel("Sequence name")).toHaveCount(0);
  await fill("Reason for scheduling staff", "Will replan individually");
  await confirm.check();
  await save("Confirm retirement");
  await expect(page.locator("#content")).toContainText("North follow-up · Retired");
  await expect(page.locator(".sq-visit")).toHaveCount(0);
  await click("Planned visits");
  const visits = page.locator("#pvisit-results tbody tr");
  await expect(visits).toHaveCount(2);
  await expect(visits.first()).not.toContainText("North follow-up");
  await expect(page.getByLabel("Visit status")).toBeVisible();
  await page.getByLabel("Visit status").selectOption("standalone");
  await expect(visits).toHaveCount(2);
  expect((await api("state")).ledger).toHaveLength(0);
});
test("retain the revision draft when the first visit is booked during editing", async ({
  practice,
  page,
}) => {
  const { api, click, fill, modal } = practice;
  const s = await start(practice, page);
  await click("Revise order");
  await api(`appointment-queue/${s.entries[0].queue_id}/book`, {
    revision: 1,
    start: s.first_target + "T13:00",
    provider: "Dr. Morgan",
    operatory: "Room 2",
  });
  await fill("Reason for scheduling staff", "Discussed wait");
  await fill("Days before visit 2", "6");
  await modal.getByRole("checkbox").check();
  await click("Save new version");
  await expect(modal.locator("#form-error")).toContainText("A queued visit changed");
  await expect(modal.getByLabel("Reason for scheduling staff")).toHaveValue("Discussed wait");
  await page.keyboard.press("Escape");
  await page.evaluate(() => load());
  await click("Revise order");
  await expect(modal.getByLabel("First target")).toHaveCount(0);
  await expect(modal.getByRole("button", { name: "Move later" })).toHaveCount(0);
  await expect(modal).toContainText("Booked ");
  expect((await api("state")).visit_sequences).toHaveLength(1);
});
