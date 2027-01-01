"use strict";
const { test, expect } = require("./practice.cjs");
test("campaign permissions follow the exact contact, distinguish a stop from reminders and do not reappear", async ({
  page,
  practice: p,
  practiceURL,
}) => {
  const { api, click, fill, modal, save, shot } = p;
  await api("patients/1", { email: "alex@example.test", consent_text: "yes" }, "PUT");
  await click("Patients");
  await click("Campaign preferences");
  await click("Record campaign choice");
  await modal.getByLabel(/Patient portal ·/).check();
  await modal.getByLabel(/Email ·/).check();
  await modal.getByLabel(/Text message ·/).check();
  await modal.getByLabel("Permission source").selectOption("written");
  await fill("Source or reason", "Permission confirmed privately");
  await modal.locator("[name=confirm]").check();
  await save("Record choices");
  await expect(page.locator(".cp-settings")).toContainText("Permission confirmed privately");
  await shot("campaign-choice");
  await api("patients/1", { email: "alex-new@example.test" }, "PUT");
  await api("patients/1", { email: "alex@example.test" }, "PUT");
  await page.evaluate(() => load());
  const area = page.locator(".cp-settings");
  await expect(area).toContainText("Contact details changed");
  await expect(area.locator("tr").filter({ hasText: "alex@example.test" })).toContainText(
    "No permission",
  );
  const { pass } = await api("portal/issue", { patient_id: 1, show_balance: false, form_ids: [] });
  const guest = await page.context().newPage();
  try {
    await guest.goto(practiceURL + "/portal.html");
    await guest.getByLabel("Patient pass", { exact: true }).fill(pass);
    const tap = (name) => guest.getByRole("button", { name, exact: true }).click();
    await tap("Open my portal");
    await expect(guest.locator("#app")).toContainText("Practice announcements");
    await expect(guest.locator("#app")).not.toContainText("Permission confirmed privately");
    await tap("Stop text campaigns");
    await tap("Stop announcements");
    await expect(guest.getByRole("button", { name: "Stop text campaigns" })).toHaveCount(0);
    await tap("Stop portal campaigns");
    await tap("Stop announcements");
    await expect(guest.locator("#app")).toContainText("Campaign messages are off.");
    await expect(guest.getByRole("button", { name: "Stop reminders" })).toBeVisible();
  } finally {
    await guest.close();
  }
  await page.evaluate(() => load());
  await page.setViewportSize({ width: 375, height: 780 });
  await expect(area).toContainText("Patient choice");
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(375);
  await shot("campaign-choice-phone");
});
