"use strict";
const { test, expect } = require("./practice.cjs");
const { enroll } = require("./membership.cjs");
test("calculate staged savings, reprice a changed allowance and give the portal the revised estimate", async ({
  page,
  practice,
  practiceURL,
}) => {
  const { click, modal, fill, api, button, shot, save } = practice;
  await enroll(practice, page, true);
  const add = () =>
    api("procedures", {
      patient_id: 1,
      description: "Second review",
      code: "REVIEW",
      tooth: "12",
      fee_cents: 6500,
    });
  await add();
  await page.evaluate(() => load());
  await click("Treatment");
  await click("Cases");
  await click("New case");
  await fill("Case name", "Two visits");
  await fill("Option name", "Check-in program");
  await modal.getByLabel(/Demonstration examination/).check();
  await modal.getByLabel(/Second review/).check();
  await modal.getByLabel("Phase", { exact: true }).last().fill("2");
  await modal.getByLabel("Price with membership").check();
  const dates = await page.evaluate(() => [dayOffset(localDate(), 7), dayOffset(localDate(), 8)]);
  await fill("Phase 2 service date", dates[0]);
  await click("Calculate savings");
  const result = modal.locator("[data-result]");
  await expect(result).toContainText("Membership savings $150.00");
  await expect(result).toContainText("Est. patient $0.00");
  await fill("Phase 2 service date", dates[1]);
  await expect(result).toBeEmpty();
  await click("Calculate savings");
  await expect(result).toContainText(dates[1]);
  await shot("member-estimate");
  await save("Present case");
  const card = page.locator(".work-option");
  await expect(card).toContainText("Est. patient $0.00");
  await expect(card).toContainText(dates[1]);
  const other = await add();
  await api(`procedures/${other.id}/complete`, {});
  await page.evaluate(() => load());
  await expect(card).toContainText("estimate needs review");
  await expect(button("Accept option")).toHaveCount(0);
  await click("Review estimate");
  await expect(modal.getByLabel("Price with membership")).toBeChecked();
  await click("Calculate savings");
  await expect(result).toContainText("Est. patient $65.00");
  await expect(result).toContainText("Group limit reached");
  await fill("Reason for change", "Plan usage updated at desk");
  await modal.getByLabel(/reviewed the revised figures/).check();
  await save("Update estimate");
  await expect(card).toContainText("Membership savings $85.00");
  await expect(button("Accept option")).toBeVisible();
  await click("Inbox");
  await click("Patient portal");
  await click("Create patient pass");
  await modal
    .getByRole("combobox", { name: "Treatment decision (optional)" })
    .selectOption({ index: 1 });
  await click("Issue one-time pass");
  const pass = await page.getByLabel("Patient pass", { exact: true }).inputValue();
  await click("Sign out & open kiosk");
  await expect(page).toHaveURL(practiceURL + "/portal.html");
  await fill("Patient pass", pass);
  await click("Open my portal");
  const app = page.locator("#app");
  await expect(app).toContainText("After savings $65.00");
  await expect(app).toContainText("Estimated patient share $65.00");
  await expect(app).toContainText(dates[1]);
  await expect(app).not.toContainText(
    /TEST-SIGNATURE|Jamie Chen|Plan usage updated|Private setup note|Membership offer/,
  );
  await click("Select this option");
  await expect(page.getByRole("dialog")).toContainText("Membership savings $85.00");
  await shot("member-price-portal");
  await fill("Your full name", "Alex Rivera");
  await page.getByRole("checkbox", { name: /reviewed these options/ }).check();
  await click("Accept option");
  await expect(page.locator("#status")).toContainText("decision has been recorded");
});
