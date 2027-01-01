"use strict";
const { test, expect } = require("./practice.cjs");
test("start with an empty practice and save a reviewed provider schedule and visit types", async ({
  page,
  practice,
  emptyPracticeURL,
}) => {
  const { click, fill, shot, button } = practice;
  await page.goto(emptyPracticeURL);
  await fill("Username", "admin");
  await fill("Display name", "Fictional admin");
  await fill("Password", "Fictional-first-practice-password");
  await click("Create administrator");
  await click("Set up practice");
  await expect(page.locator("#setup-guide")).toContainText("Get ready for your first visit");
  await shot("setup-guide");
  await click("Start guided setup");
  await fill("Practice name", "Willow Park Dental");
  await fill("First office name", "Maple office");
  await fill("Office code", "maple");
  await fill("Office phone", "202-555-0102");
  await fill("Office email", "fictional@example.test");
  await fill("Street address", "1022 Example Road");
  await click("Continue to rooms");
  await fill("Provider 1", "Dr. Dale");
  await fill("Abbreviation 1", "DD");
  await page
    .getByRole("combobox", { name: "Default provider 1", exact: true })
    .selectOption("Dr. Dale");
  await click("Add another room");
  await page.getByLabel("Hygiene room 2").check();
  await fill("Room 2 name", "Hygiene 1");
  await shot("setup-rooms");
  await click("Continue to hours");
  await fill("Break starts (optional)", "12:30");
  await fill("Break ends (optional)", "13:30");
  await page.setViewportSize({ width: 390, height: 844 });
  await shot("setup-mobile");
  await expect
    .poll(() => page.evaluate(() => document.documentElement.scrollWidth))
    .toBeLessThanOrEqual(390);
  await click("Continue to visit types");
  await click("Clear all types");
  await click("Add visit type");
  await fill("Type name 1", "First visit");
  await fill("Minutes 1", "50");
  await fill("Visit reason 1", "Initial visit");
  await click("Review settings");
  await expect(page.locator("#sg-form")).toContainText("The rehearsal passed");
  await expect(page.locator("#sg-form")).toContainText("4 weekly schedule rules");
  expect(await page.evaluate(() => state.providers.length)).toBe(0);
  await click("Edit people & rooms");
  await expect(page.getByLabel("Room 2 name")).toHaveValue("Hygiene 1");
  await click("Continue to hours");
  await click("Continue to visit types");
  await click("Review settings");
  await page.setViewportSize({ width: 1280, height: 860 });
  await expect(page.locator("#sg-form")).toContainText("1 provider");
  await expect.poll(() => page.evaluate(() => window.scrollY)).toBe(0);
  await shot("setup-review");
  await page.locator("#sg-form").getByRole("checkbox").check();
  await click("Apply practice setup");
  await expect(page.locator("#setup-guide")).toContainText("Your practice is set up");
  await expect(page.locator("aside .practice")).toContainText("Willow Park Dental");
  await expect(button("Start guided setup")).toHaveCount(0);
  await click("Open visit types");
  await expect(page.locator("#content")).toContainText("Initial visit");
  expect(await page.evaluate(() => state.recurring_schedules.length)).toBe(4);
  await click("Setup guide");
  await click("Open providers & chairs");
  await expect(page.locator("#content")).toContainText("Dr. Dale");
  await expect(page.locator("#content")).toContainText("Hygiene 1");
  await click("Schedule");
  await expect(button("Set up practice")).toHaveCount(0);
  expect(await page.evaluate(() => state.ledger.length + state.patients.length)).toBe(0);

  await click("Patients");
  await click("+ Add patient");
  await fill("Full name", "Robin Example");
  await fill("Date of birth", "1990-08-12");
  await practice.save();
  await click("Schedule");
  await click("+ Appointment");
  const next = await page.evaluate(() => {
    const first = state.recurring_schedules[0].date_from;
    const start = new Date(first + "T12:00:00Z");
    start.setUTCDate(start.getUTCDate() + ((8 - start.getUTCDay()) % 7));
    return start.toISOString().slice(0, 10);
  });
  await fill("Start", next + "T10:00");
  await practice.modal
    .getByRole("combobox", { name: "Visit type", exact: true })
    .selectOption({ label: "First visit · 50 min" });
  await expect(practice.modal.getByLabel("End", { exact: true })).toHaveValue(next + "T10:50");
  await expect(practice.modal.locator("#office-location")).toContainText("Maple office");
  await practice.save();
  await expect.poll(() => page.evaluate(() => state.appointments.length)).toBe(1);
  expect(await page.evaluate(() => state.appointments[0])).toMatchObject({
    provider: "Dr. Dale",
    operatory: "Room 1",
    reason: "Initial visit",
  });
  expect(await page.evaluate(() => state.ledger.length)).toBe(0);
});
test("retain imported resource names, save a draft between sections and discard before applying", async ({
  page,
  practice,
}) => {
  const { click, fill, api, modal, button } = practice;
  await click("Manage");
  await click("Setup guide");
  await click("Start guided setup");
  await fill("Practice name", "Temporary practice");
  await click("Continue to rooms");
  await expect(page.getByLabel("Provider 1", { exact: true })).toHaveValue("Dr. Morgan");
  await expect(page.getByLabel("Provider 1", { exact: true })).not.toBeEditable();
  await expect(page.getByLabel("Room 2 name")).toHaveValue("Room 2");
  await click("Schedule");
  await click("Manage");
  await click("Setup guide");
  await click("Back");
  await expect(page.getByLabel("Practice name")).toHaveValue("Temporary practice");
  await click("Discard setup");
  await modal.getByRole("checkbox").check();
  await click("Discard changes");
  await expect(button("Start guided setup")).toBeVisible();
  expect((await api("state")).office_profiles).toHaveLength(0);
});
