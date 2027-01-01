"use strict";
const { test, expect } = require("./practice.cjs");
async function accepted(page, api) {
  const day = await page.evaluate(() => dayOffset(localDate(), 3));
  const service = await api("procedures", {
    patient_id: 1,
    code: "DEMO-2",
    description: "Follow-up",
    fee_cents: 2300,
  });
  const c = await api("care/cases", {
    patient_id: 1,
    name: "Two visits",
    follow_up: day,
    options: [
      {
        name: "Option 1",
        lines: [
          { procedure_id: 3, fee_cents: 8500, phase: 1 },
          { procedure_id: service.id, phase: 2, fee_cents: 2300 },
        ],
      },
    ],
  });
  await api(`care/cases/${c.id}/decision`, {
    patient_id: 1,
    signer: "Alex Rivera",
    attest: true,
    status: "accepted",
    revision: 1,
    option_index: 0,
  });
  await page.evaluate(() => load());
  return day;
}
test("review two accepted phases and follow their queue through the scheduling pinboard", async ({
  page,
  practice,
}) => {
  const { button, api, click, fill, save, modal, shot } = practice;
  const target = await accepted(page, api);
  await click("Treatment");
  await click("Cases");
  await click("Plan visits");
  await expect(modal.locator(".sq-edit-card")).toHaveCount(2);
  await expect(modal.getByLabel("Visit 1 reason")).toHaveValue("Phase 1");
  await fill("First target", target);
  await fill("Days after prior visit", "14");
  await click("Review sequence");
  await expect(modal.locator(".sq-review")).toHaveCount(2);
  const next = await page.evaluate((day) => dayOffset(day, 14), target);
  await expect(modal.locator("#sq-preview")).toContainText(next);
  expect((await api("state")).appointment_queue).toHaveLength(0);
  await fill("Visit 2 minutes", "60");
  await expect(modal.locator("#sq-sign")).toBeHidden();
  await click("Review sequence");
  await expect(modal.locator("#sq-preview")).toContainText("60 minutes");
  await shot("visit-planner");
  await modal.getByLabel("Send the reviewed visits to the scheduling queue.").check();
  await save("Send to scheduling");
  const visits = page.locator(".sq-visit");
  await expect(visits).toHaveCount(2);
  await expect(visits.nth(1)).toContainText(next);
  await shot("sequence-list");
  const s = await api("state");
  expect(s.appointments).toHaveLength(4);
  expect(s.appointment_queue).toHaveLength(2);
  expect(s.visit_sequences[0].entries.map((e) => e.after_days)).toEqual([0, 14]);
  await button("Find times", visits.first()).click();
  await expect(modal.getByLabel("From date")).toHaveValue(target);
  await page.keyboard.press("Escape");
  await click("Treatment");
  await click("Visit sequences");
  await button("Pin", visits.first()).click();
  await expect(page.locator("#content")).toContainText("Scheduling pinboard");
  await expect(page.locator("#content")).toContainText("Phase 1");
  await api(`appointment-queue/${s.appointment_queue[0].id}/book`, {
    revision: 1,
    start: target + "T14:00",
    provider: "Dr. Morgan",
    operatory: "Room 1",
  });
  await page.evaluate(() => load());
  await click("Treatment");
  await click("Visit sequences");
  await expect(visits.first()).toContainText(target + " 14:00");
  await expect(visits.first()).toContainText("scheduled");
  expect((await api("state")).ledger).toHaveLength(0);
});
test("select existing intent, swap positions, protect a concurrent change and keep the draft", async ({
  page,
  practice,
}) => {
  const { api, button, click, modal, shot } = practice;
  const queue = await api("appointment-queue", {
    patient_id: 1,
    reason: "Discussion",
    duration_minutes: 25,
    provider: "Dr. Morgan",
    operatory: "Room 2",
    priority: "normal",
    procedure_ids: [],
  });
  await page.evaluate(() => load());
  await click("Treatment");
  await click("Visit sequences");
  await click("New sequence");
  await modal.getByLabel("Reuse queued visit").selectOption(String(queue.id));
  await click("Include visit");
  await button("Move up", modal.locator(".sq-edit-card").last()).click();
  await expect(modal.locator(".sq-edit-card").first()).toContainText("Discussion");
  await expect(modal.getByLabel("Visit for #3")).toHaveValue("1");
  await page.setViewportSize({ width: 390, height: 844 });
  await expect(modal.locator(".sq-edit-card")).toHaveCount(2);
  expect(await modal.evaluate((el) => el.scrollWidth <= el.clientWidth + 1)).toBe(true);
  await shot("sequence-planner-small");
  await click("Review sequence");
  await expect(modal.locator(".sq-review")).toHaveCount(2);
  await api(`appointment-queue/${queue.id}/close`, { revision: 1, reason: "No longer needed" });
  await modal.getByLabel("Send the reviewed visits to the scheduling queue.").check();
  await click("Send to scheduling");
  await expect(modal.locator("#form-error")).toContainText("queued visit has changed");
  await expect(modal.getByLabel("Sequence name")).toHaveValue("Next visits");
  expect((await api("state")).appointment_queue).toHaveLength(1);
});
