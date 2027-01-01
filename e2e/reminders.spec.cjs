"use strict";
const { test, expect } = require("./practice.cjs");
test("review timed reminders, publish to a portal, stop future reminders and block stale drafts", async ({
  page,
  practice,
  practiceURL,
  context,
}) => {
  const { api, click, save, fill, modal, shot } = practice;
  const date = await page.evaluate(() => dayOffset(localDate(), 3));
  for (const [patient_id, hour] of [
    [1, 10],
    [4, 11],
  ]) {
    await api("appointments", {
      patient_id,
      start: `${date}T${hour}:00`,
      end: `${date}T${hour}:30`,
      provider: "Dr. Morgan",
      operatory: "Room 1",
      reason: "Staff only",
    });
  }
  await page.evaluate(() => load());
  await click("Inbox");
  await click("Reminders");
  await click("New rule");
  await fill("Rule name", "Ahead of the visit");
  await fill("Hours relative to event", "-96");
  await fill("Eligible for (hours)", "48");
  await save("Save rule");
  const box = page.locator(".reminders");
  await expect(box).toContainText("2 ready");
  await click("Select ready");
  await expect(box).toContainText("2 selected");
  await shot("reminders");
  await click("Preview print");
  await expect(page.locator("#work-paper article")).toHaveCount(2);
  await click("Close preview");
  await click("Prepare selected");
  await expect(modal).toContainText("Hi Alex,");
  await modal.getByLabel(/I checked/).check();
  await save("Prepare batch");
  await expect(box).toContainText("Batch #");
  await box.getByLabel("Select Alex Rivera").check();
  await click("Review outcome");
  await modal.getByRole("combobox", { name: "Outcome", exact: true }).selectOption("portal");
  await fill("Internal outcome note", "Staff only reminder note");
  await modal.getByLabel(/I verified/).check();
  await save("Apply outcome");
  await expect(box).toContainText("1 ready");
  await click("Select ready");
  const received = page.waitForEvent("download");
  await click("Export CSV");
  expect((await received).suggestedFilename()).toContain("reminder-drafts");
  await page.setViewportSize({ width: 390, height: 844 });
  await shot("mobile-reminders");
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
  await page.setViewportSize({ width: 1280, height: 880 });
  const pass = await api("portal/issue", { patient_id: 1, show_balance: false, form_ids: [] });
  const other = await context.newPage();
  try {
    await other.goto(practiceURL + "/portal.html");
    await other.getByLabel("Patient pass", { exact: true }).fill(pass.pass);
    await other.getByRole("button", { name: "Open my portal" }).click();
    await expect(other.locator("body")).toContainText("Hi Alex,");
    await expect(other.locator("body")).not.toContainText("Staff only");
    await other.getByRole("button", { name: "Stop reminders" }).click();
    await other.getByRole("button", { name: "Turn off reminders" }).click();
    await expect(other.locator("#status")).toContainText(
      "Your reminder choices have been updated.",
    );
    await expect(other.locator("body")).toContainText("Reminders are turned off.");
  } finally {
    await other.close();
  }
  await click("Refresh");
  await expect(box).toContainText("Off ·");
  await page.locator("#patient-select").selectOption("4");
  await click("Reminder preferences");
  await modal.getByLabel("Patient portal", { exact: true }).check();
  await fill("Source of these choices", "Fictional written request");
  await modal.getByLabel(/I verified/).check();
  await save("Save preferences");
  await expect(box).toContainText("1 blocked");
  await click("Select blocked");
  await click("Review outcome");
  await modal.getByRole("combobox", { name: "Outcome", exact: true }).selectOption("discarded");
  await fill("Internal outcome note", "Stopped by request");
  await modal.getByLabel(/I verified/).check();
  await save("Apply outcome");
  await click("History");
  await expect(box).toContainText("discarded");
  await click("Rules");
  await click("Revise");
  await fill("Rule name", "New name");
  await save("Save rule");
  await expect(box).toContainText("Already prepared for this event");
  const s = await api("state");
  expect(s.appointments[4].confirmation).toBe("unconfirmed");
  expect(s.communications).toHaveLength(1);
  expect(s.reminder_runs).toHaveLength(1);
  expect(s.ledger).toEqual([]);
});
