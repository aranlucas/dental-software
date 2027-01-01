"use strict";
const { test, expect } = require("./practice.cjs");
test("review recurring visits, omit one date, move selected appointments, cancel and print", async ({
  page,
  practice,
}) => {
  const { click, fill, button, save, modal, shot, api } = practice;
  const anchor = `${new Date().getFullYear() + 1}-05-01`,
    second = anchor.replace("-01", "-08");
  await click("Group booking");
  await click("Recurring visits");
  await fill("First start", anchor + "T14:30");
  await fill("Reason", "Review visit");
  await expect(button("Book visits")).toBeDisabled();
  await click("Check schedule");
  await expect(modal).toContainText("4 available");
  await modal.getByLabel("Omit " + second).check();
  await expect(button("Book visits")).toBeDisabled();
  await click("Check schedule");
  await expect(modal).toContainText("3 available · 0 conflicts · 1 omitted");
  await shot("group-plan");
  expect((await api("state")).appointments).toHaveLength(4);
  await modal.getByLabel(/I reviewed these/).check();
  await save("Book visits");
  await expect(page.locator(".group-meta")).toContainText(second);
  await click("Move or cancel");
  await modal.locator(".grp-pick input").first().check();
  await fill("Days to shift", "1");
  await fill("Reason for change", "Fictional change");
  await click("Check schedule");
  await expect(modal).toContainText("Moving 1");
  await modal.getByLabel(/I reviewed these/).check();
  await save("Save group changes");
  await click("Move or cancel");
  await modal.locator(".grp-pick input").last().check();
  await modal.getByRole("combobox", { name: "Operation" }).selectOption("cancel");
  await expect(modal.locator('[name="days"]')).toBeDisabled();
  await fill("Reason for change", "Unavailable");
  await click("Check schedule");
  await expect(modal).toContainText("Cancelling 1");
  await modal.getByLabel(/I reviewed these/).check();
  await save("Save group changes");
  await expect(page.locator(".group-meta")).toContainText("2 scheduled");
  await shot("group-booked");
  await click("Itinerary");
  await expect(page.locator("#work-paper tbody tr")).toHaveCount(2);
  await click("Close preview");
  const state = await api("state");
  expect(state.booking_groups[0].revision).toBe(3);
  expect(state.appointments).toHaveLength(7);
  expect(state.ledger).toHaveLength(0);
});
test("preview separate times and rooms for patients with a common guarantor", async ({
  page,
  practice,
}) => {
  const { click, save, modal, shot, api } = practice;
  await api("patients/4", { guarantor_id: 1 }, "PUT");
  await page.evaluate(() => load());
  await click("Group booking");
  await click("Family visits");
  await expect(modal.getByLabel("Include Jamie Chen")).toBeChecked();
  await modal.locator('[name="offset_4"]').fill("0");
  await click("Check schedule");
  await expect(modal).toContainText("1 conflicts");
  await modal.locator('[name="offset_4"]').fill("30");
  await click("Check schedule");
  await expect(modal).toContainText("2 available · 0 conflicts");
  await modal.getByLabel(/I reviewed these/).check();
  await shot("group-family");
  await save("Book visits");
  await expect(page.locator("#content")).toContainText("Jamie Chen");
  await page.locator("#patient-select").selectOption("4");
  await expect(page.locator("#content")).toContainText("2 scheduled");
});
