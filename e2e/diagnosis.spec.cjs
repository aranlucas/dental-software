"use strict";
const { test, expect } = require("./practice.cjs");
test("publish a diagnosis term, order procedure codes and withdraw coding from one completed service", async ({
  page,
  practice,
}) => {
  const { click, api, save, fill, button, shot, modal } = practice;
  const extra = await api("procedures", {
    patient_id: 1,
    status: "planned",
    tooth: "20",
    code: "LOCAL1",
    description: "Example service",
    fee_cents: 8000,
  });
  await api("procedures/3/complete", {});
  await page.evaluate(() => load());
  await click("Manage");
  await click("Diagnosis list");
  await click("Add term");
  await fill("ICD-10-CM code", "x99001");
  await fill("Generic term", "Fictional coding exercise");
  await modal.getByLabel(/excluded patient information/).check();
  await save("Publish term");
  await expect(page.locator(".dx-area")).toContainText("X99.001");
  await click("Patient coding");
  await page.getByLabel("Select procedure #3", { exact: true }).check();
  await page.getByLabel(`Select procedure #${extra.id}`, { exact: true }).check();
  await click("Code selected");
  await fill("Coding provider", "Dr. Example");
  await fill("Primary code", "Z77.777");
  await fill("Additional code 1", "X99.001");
  await click("Make code 2 primary");
  await expect(modal.getByLabel("Primary code")).toHaveValue("X99.001");
  await fill("Supporting note", "Clinical context for the fictional review");
  await modal.getByLabel(/checked the documented codes/).check();
  await shot("dx-sign");
  await save("Sign coding");
  await expect(page.locator(".dx-area")).toContainText("X99.001, Z77.777");
  await shot("dx-coding");
  const row = page
    .locator(".dx-area tbody tr")
    .filter({ has: page.getByLabel("Select procedure #3", { exact: true }) });
  await button("Details", row).click();
  await expect(page.locator("#work-paper")).toContainText("Fictional coding exercise");
  await click("Close preview");
  await button("Withdraw", row).click();
  await fill("Reason for change", "Remove this test link");
  await modal.getByLabel(/reviewed the coding to withdraw/).check();
  await save("Sign withdrawal");
  await expect(row).toContainText("Withdrawn");
  await expect(
    page
      .locator(".dx-area tbody tr")
      .filter({ has: page.getByLabel(`Select procedure #${extra.id}`, { exact: true }) }),
  ).toContainText("X99.001, Z77.777");
  const s = await api("state");
  expect(s.ledger).toHaveLength(1);
  expect(s.diagnosis_reviews).toHaveLength(2);
  await click("Diagnosis list");
  await click("Edit term");
  await modal.getByRole("combobox", { name: "Availability" }).selectOption("no");
  await modal.getByLabel(/excluded patient information/).check();
  await save("Publish term");
  await expect(page.locator(".dx-area")).toContainText("Retired");
});
