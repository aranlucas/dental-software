"use strict";
const { test, expect } = require("./practice.cjs");

test("match a cancellation, review privacy and let the patient book a reserved time", async ({
  page,
  practice,
  practiceURL,
  context,
}) => {
  const { api, fill, click, save, modal, shot } = practice;
  const date = await page.evaluate(() => dayOffset(localDate(), 5));
  await api("appointment-queue", {
    patient_id: 1,
    provider: "Dr. Morgan",
    operatory: "Room 1",
    reason: "Staff only reason",
    duration_minutes: 30,
    priority: "asap",
    procedure_ids: [3],
  });
  await api("appointments", {
    patient_id: 7,
    provider: "Dr. Morgan",
    operatory: "Room 1",
    start: date + "T11:00",
    end: date + "T12:00",
    status: "cancelled",
  });
  await page.evaluate(() => load());
  await click("Fill openings");
  await click("Edit availability");
  await fill("Scheduling note", "Only contact at listed times");
  await save("Save availability");
  await click("Find matches");
  await expect(modal.locator('[name="start"]')).toHaveValue(date + "T11:00");
  await modal.getByRole("button", { name: "Find matches" }).click();
  await expect(modal).not.toBeVisible();
  await expect(page.locator("#content")).toContainText("Staff only reason");
  const matches = page.locator(".opening-results .table-wrap");
  expect(await matches.evaluate((box) => box.scrollWidth <= box.clientWidth)).toBe(true);
  await shot("opening-match");
  await click("Offer time");
  await fill("Internal offer note", "Staff only hold note");
  await modal.getByLabel(/I verified the patient/).check();
  await save("Reserve time");
  await expect(page.locator("#content")).toContainText("Reserved openings");
  await shot("opening-held");
  await click("Patient access");
  await click("Create patient pass");
  await click("Issue one-time pass");
  const pass = await page.getByLabel("Patient pass", { exact: true }).inputValue();
  await click("Done");
  const other = await context.newPage();
  try {
    await other.goto(practiceURL + "/portal.html");
    await other.getByLabel("Patient pass", { exact: true }).fill(pass);
    await other.getByRole("button", { name: "Open my portal" }).click();
    await expect(other.getByText("Time held for you")).toBeVisible();
    await expect(other.locator("body")).not.toContainText("Staff only");
    await expect(other.locator("body")).not.toContainText("Only contact at listed times");
    await other.getByRole("button", { name: "Take this time" }).click();
    await other.getByRole("button", { name: "Confirm reservation" }).click();
    await expect(other.locator("#status")).toContainText("Your appointment is confirmed.");
    await expect(other.getByText("Time held for you")).toHaveCount(0);
  } finally {
    await other.close();
  }
  await click("Schedule");
  await click("Fill openings");
  await click("Refresh");
  await expect(page.locator("#content")).toContainText("accepted");
  const result = await api("state");
  expect(result.ledger).toEqual([]);
  expect(result.appointments[5].procedure_ids).toEqual([3]);
  expect(result.appointments[5].confirmation).toBe("confirmed");
});
test("reserve an earlier appointment by phone and release it without moving the patient", async ({
  page,
  practice,
}) => {
  const { api, fill, click, save, modal } = practice;
  const day = await page.evaluate(() => dayOffset(localDate(), 8));
  const old = await api("appointments", {
    patient_id: 1,
    provider: "Dr. Morgan",
    operatory: "Room 1",
    start: day + "T11:00",
    end: day + "T11:30",
    priority: "asap",
  });
  await page.evaluate(() => load());
  await click("Fill openings");
  await click("Match a time");
  await click("Find matches");
  await click("Offer time");
  await modal.getByRole("combobox", { name: "Offer method" }).selectOption("phone");
  await fill("Internal offer note", "Fictional follow-up");
  await modal.getByLabel(/I verified the patient/).check();
  await save("Reserve time");
  await click("Record response");
  await modal.getByRole("combobox", { name: "Response" }).selectOption("released");
  await fill("Response note", "Patient unavailable");
  await modal.getByLabel(/I verified the response/).check();
  await save("Record outcome");
  const result = await api("state");
  expect(result.opening_offers[0].status).toBe("released");
  expect(result.communications[0].delivery).toBe("staff_recorded");
  expect(result.appointments[4].start).toBe(old.start);
});
