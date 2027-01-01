"use strict";
const { test, expect } = require("./practice.cjs");
test("open a visit from the huddle, assign a flagged item, record the exception and view the history", async ({
  page,
  practice,
}) => {
  const { api, button, click, modal, save, shot } = practice;
  await click("Daily huddle");
  await page
    .locator("tr")
    .filter({ hasText: "Jamie Chen" })
    .getByRole("button", { name: "Prepare", exact: true })
    .click();
  const panel = page.locator("#vp-detail"),
    confirmation = panel.locator('[data-vp-step="confirmation"]');
  await expect(panel).toContainText("Jamie Chen");
  await expect(page.locator("#patient-select")).toHaveValue("4");
  await expect(page.locator(".vp-visit")).toHaveCount(4);
  await expect(confirmation).toContainText("Unconfirmed");
  await button("Assign", confirmation).click();
  await modal.getByLabel("Staff owner").selectOption("1");
  await modal.getByLabel("Task priority").selectOption("urgent");
  await modal.getByLabel("Review note").fill("Check the communication record before calling.");
  await modal.getByRole("checkbox").check();
  await save("Save assignment");
  await expect(confirmation).toContainText("Practice Admin · Urgent");
  await page.getByLabel("Show preparation").selectOption("mine");
  await expect(page.locator(".vp-visit")).toHaveCount(1);
  await click("Open tasks");
  const task = page.locator("tr").filter({ hasText: "Prepare visit #5" });
  await expect(task).not.toContainText("communication record");
  await button("Prepare visit", task).click();
  await expect(panel).toContainText("Jamie Chen");
  await button("Document exception", confirmation).click();
  await modal.getByLabel("Reason").fill("Arrival confirmation will be done in person.");
  await modal.getByRole("checkbox").check();
  await save("Record exception");
  await expect(confirmation).toContainText("Exception");
  await expect(confirmation).toContainText("Flagged");
  await confirmation.locator("summary").click();
  await expect(confirmation).toContainText("Arrival confirmation");
  const s = await api("state");
  expect(s.tasks.at(-1)).toMatchObject({
    patient_id: 4,
    status: "done",
    preparation: { appointment_id: 5 },
  });
  expect(s.ledger).toEqual([]);
  await confirmation.locator("summary").click();
  const packets = panel.locator('[data-vp-step="forms"]');
  await button("Mark reviewed", packets).click();
  await modal.getByRole("checkbox").check();
  await save("Save review");
  await expect(packets).toContainText("Reviewed");
  await page.evaluate(() => window.scrollTo(0, 0));
  await shot("visit-preparation");
  await page.setViewportSize({ width: 390, height: 844 });
  await panel.scrollIntoViewIfNeeded();
  await expect(page.locator("#vp-board")).toBeVisible();
  expect(
    await page.locator("#vp-board").evaluate((el) => el.scrollWidth <= el.clientWidth + 1),
  ).toBe(true);
  await shot("visit-preparation-small");
  await button("Reopen", confirmation).click();
  await modal.getByLabel("Reason").fill("Reconfirm timing");
  await modal.getByRole("checkbox").check();
  await save("Reopen item");
  await expect(confirmation).toContainText("To review");
  await button("Forms due", packets).click();
  await expect(page.getByLabel("Review date")).toHaveValue(s.appointments[1].start.slice(0, 10));
  await expect(page.locator("#patient-select")).toHaveValue("4");
});
test("an attached procedure invalidates an open exception without recording a charge", async ({
  page,
  practice,
}) => {
  const { api, button, click, modal } = practice;
  await click("Visit preparation");
  const area = page.locator('[data-vp-step="services"]');
  await expect(area).toContainText("No services attached");
  await page.locator(".vp-visit").filter({ hasText: "Jamie Chen" }).click();
  await expect(page.locator("#vp-detail h2")).toHaveText("Jamie Chen");
  await expect(page.locator("#patient-card")).toContainText("Jamie Chen");
  await page.locator("#patient-select").selectOption("1");
  await expect(page.locator("#vp-detail h2")).toHaveText("Alex Rivera");
  await button("Document exception", area).click();
  await modal.getByLabel("Reason").fill("Check with clinician at arrival");
  await modal.getByRole("checkbox").check();
  const s = await api("state");
  await api("appointments/2/edit", {
    expected_appointment: s.appointments[0],
    procedure_ids: [3],
    time_locked: true,
  });
  await click("Record exception");
  await expect(modal.locator("#form-error")).toContainText("checklist evidence changed");
  await expect(modal.getByLabel("Reason")).toHaveValue("Check with clinician at arrival");
  await page.keyboard.press("Escape");
  await click("Refresh");
  await expect(area).toContainText("DEMO-EXAM");
  await expect(button("Mark reviewed", area)).toBeVisible();
  const now = await api("state");
  expect(now.preparation_steps).toHaveLength(0);
  expect(now.ledger).toEqual([]);
});
