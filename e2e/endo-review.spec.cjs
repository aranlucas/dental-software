const { test, expect } = require("./practice.cjs");
const { endoCase } = require("./endo-fixture.cjs");
async function start(page, practice) {
  const fixture = await endoCase(practice, page);
  await practice.api("endo/record", fixture.request);
  await page.evaluate(() => load());
  await practice.click("Chart");
  await practice.click("Endodontics");
  return fixture;
}
test("enter a clinician outcome and assign a generic task from the priority review list", async ({
  page,
  practice,
}) => {
  const { click, fill, modal, save, api, shot } = practice;
  const { today } = await start(page, practice);
  await click("Record review");
  await fill("Reported symptoms", "Symptoms at follow-up");
  await fill("Review interval", "Example interval");
  await fill("Examination findings", "Entered observations");
  await fill("Imaging findings", "Clinical image comment");
  await fill("Restoration status", "Reported restoration");
  await modal.getByLabel("Observed outcome").selectOption("healing");
  await modal.getByLabel("Follow-up priority").selectOption("priority");
  await fill("Assessment of outcome", "Review of prior treatment");
  await fill("Optional note for the referring office", "Private report draft");
  await fill("Plan and next steps", "Return as discussed");
  const next = await page.evaluate(() => dayOffset(localDate(), 4));
  await fill("Next review date", next);
  await modal.getByLabel(/I reviewed the chart/).check();
  await save("Sign review");
  await expect(page.locator(".endo-recall")).toContainText("Healing");
  await click("Review list");
  await page.locator("#endo-filter [name=priority]").selectOption("priority");
  await page.locator("#endo-filter [name=view]").selectOption("unbooked");
  await click("Apply filters");
  await expect(page.locator("#content")).toContainText("No booking linked");
  await click("Assign task");
  await fill("Task due date", today);
  await modal.getByLabel(/Create this scheduling/).check();
  await save("Create task");
  await expect(page.locator("#content")).toContainText("Unassigned");
  await shot("endo-queue");
  await click("Print review list");
  await expect(page.locator("#work-paper")).toContainText("Alex Rivera");
  await expect(page.locator("#work-paper")).not.toContainText("Private report draft");
  await click("Close preview");
  const s = await api("state");
  expect(s.tasks.at(-1)).toMatchObject({
    priority: "urgent",
    due_date: today,
    title: "Coordinate a follow-up visit",
    patient_id: 1,
  });
  expect(s.endo_followups[0].task_id).toBe(s.tasks.at(-1).id);
});
test("attach a return appointment, record the completed visit outcome and keep the visit intact", async ({
  practice,
  page,
}) => {
  const { click, api, modal, fill, save } = practice;
  const { today } = await start(page, practice);
  await click("Review list");
  await click("Link visit");
  await modal.getByLabel("Review appointment").selectOption("2");
  await modal.getByLabel(/Use this appointment/).check();
  await save("Link appointment");
  await expect(page.locator("#content")).toContainText("Visit today");
  const s = await api("state");
  await api("appointments/2/edit", {
    expected_appointment: s.appointments[0],
    status: "completed",
  });
  const before = await api("state");
  await page.evaluate(() => load());
  await expect(page.locator("#content")).toContainText("Record outcome");
  await click("Open case");
  await click("Record review");
  await expect(modal.getByLabel("Same-day visit")).toHaveValue("2");
  await expect(modal.getByLabel("Service date")).toHaveValue(today);
  await modal.getByLabel("Case stage").selectOption("closed");
  await expect(modal.getByLabel("Next review date")).toBeHidden();
  await fill("Reported symptoms", "Example reported symptoms");
  await fill("Examination findings", "Example signs");
  await modal.getByLabel("Observed outcome").selectOption("healed");
  await fill("Assessment of outcome", "Clinician assessment");
  await fill("Plan and next steps", "Close case");
  await modal.getByLabel(/I reviewed the chart/).check();
  await save("Sign review");
  await expect(page.locator(".endo-name")).toContainText("Closed");
  await click("Review list");
  await expect(page.locator("#content")).toContainText("No open cases match");
  const after = await api("state");
  expect(after.appointments).toEqual(before.appointments);
  expect(after.ledger).toEqual(before.ledger);
  expect(after.endo_events[2].appointment_id).toBe(2);
});
test("keep missed review appointments visible on mobile and block a stale booking link", async ({
  practice,
  page,
}) => {
  const { api, click, modal, save, fill, shot } = practice;
  await start(page, practice);
  await click("Review list");
  await page.setViewportSize({ width: 390, height: 840 });
  await click("Link visit");
  await modal.getByLabel("Review appointment").selectOption("2");
  await modal.getByLabel(/Use this appointment/).check();
  const s = await api("state");
  await api("appointments/2/edit", {
    start: s.appointments[0].start.slice(0, 10) + "T15:00",
    end: s.appointments[0].start.slice(0, 10) + "T16:00",
    time_locked: true,
    expected_appointment: s.appointments[0],
  });
  await click("Link appointment");
  await expect(page.locator("#form-error")).toContainText("selected visit changed");
  await click("Cancel");
  await page.evaluate(() => load());
  await click("Link visit");
  await modal.getByLabel("Review appointment").selectOption("2");
  await modal.getByLabel(/Use this appointment/).check();
  await save("Link appointment");
  const updated = await api("state");
  await api("appointments/2/edit", {
    status: "cancelled",
    expected_appointment: updated.appointments[0],
  });
  await page.evaluate(() => load());
  await expect(page.locator("#content")).toContainText("Rebook");
  await page
    .locator("#content .table-wrap")
    .last()
    .evaluate((el) => el.scrollIntoView());
  await shot("endo-queue-phone");
  expect(await page.evaluate(() => document.body.scrollWidth <= innerWidth)).toBeTruthy();
  await click("Unlink");
  await fill("Reason for unlinking", "Cancelled appointment");
  await modal.getByLabel(/Remove the link/).check();
  await save("Remove link");
  await expect(page.locator("#content")).toContainText("No booking linked");
  await click("Schedule");
  await expect(modal.locator("[name=reason]")).toHaveValue("Follow-up review");
});
