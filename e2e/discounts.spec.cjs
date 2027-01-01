"use strict";
const { test, expect } = require("./practice.cjs");
test("price two phases, confirm the adjusted handout, complete care and correct a single discount", async ({
  page,
  practice,
}) => {
  const { click, api, save, fill, modal, shot } = practice;
  const p = await api("procedures", {
    patient_id: 1,
    description: "Fictional second procedure",
    code: "EXTRA",
    fee_cents: 8200,
  });
  await page.evaluate(() => load());
  await click("Treatment");
  await click("Cases");
  await click("New case");
  await fill("Case name", "Care discounts");
  await fill("Option name", "Two visits");
  await modal.getByLabel(/Demonstration examination/).check();
  await modal.getByLabel(/Fictional second procedure/).check();
  await modal.locator("[name=phase]").last().fill("2");
  await modal.getByLabel("Apply self-pay discounts").check();
  await fill("Common discount (%)", "12.50");
  await click("Apply to all");
  const editor = modal.locator(".case-discount-editor");
  await expect(editor).toContainText("Discount $20.88");
  const reviewed = editor.getByLabel(/I reviewed/);
  await reviewed.check();
  await editor.getByLabel(/Discount type for EXTRA/).selectOption("amount");
  await expect(reviewed).not.toBeChecked();
  await editor.getByLabel(/Discount for EXTRA/).fill("5.37");
  await expect(editor).toContainText("Discount $16.00");
  await expect(editor).toContainText("Estimated share $151.00");
  await reviewed.check();
  await editor.scrollIntoViewIfNeeded();
  await shot("discount-edit");
  await save("Present case");
  await expect(page.locator("#content")).toContainText("Self-pay discount $16.00");
  await click("Print case");
  const handout = page.locator("#work-paper");
  await expect(handout).toContainText("$74.37");
  await expect(handout).toContainText("$76.63");
  await expect(handout).toContainText("Self-pay discount");
  await shot("discount-sheet");
  await click("Close preview");
  await click("Accept option");
  await fill("Patient or representative name", "Alex Rivera");
  await modal.getByRole("checkbox").check();
  await save("Accept treatment");
  await api("procedures/3/complete", {});
  await page.evaluate(() => load());
  await click("Account");
  await click("Case discounts");
  const content = page.locator("#content");
  await expect(content).toContainText("Approved$5.37");
  await expect(content).toContainText("Applied$10.63");
  await shot("case-discounts");
  await click("Withdraw discount");
  await fill("Reason for correction", "Review second visit with new insurance");
  await modal.getByRole("checkbox").check();
  await save("Withdraw discount");
  await click("Reverse discount");
  await fill("Reason for correction", "Coverage correction reported");
  await modal.getByRole("checkbox").check();
  await save("Reverse discount");
  await expect(content).toContainText("Coverage correction reported");
  await api(`procedures/${p.id}/complete`, {});
  expect((await api("state")).ledger.map((e) => e.amount_cents)).toEqual([8500, -1063, 1063, 8200]);
});
test("replace a pending discount and show only the final self-pay figures at the kiosk", async ({
  page,
  practice,
  practiceURL,
}) => {
  const { api, click, fill, save, modal } = practice;
  await api("care/cases", {
    name: "Reduced visit",
    patient_id: 1,
    follow_up: await page.evaluate(() => localDate()),
    options: [
      {
        name: "Example",
        notes: "Private note",
        lines: [{ procedure_id: 3, phase: 1, fee_cents: 8500 }],
        discount: { lines: [{ procedure_id: 3, amount_cents: 500 }], discount_cents: 500 },
      },
    ],
  });
  await page.evaluate(() => load());
  await click("Treatment");
  await click("Cases");
  await click("Review estimate");
  await expect(modal.getByLabel(/Discount for DEMO-EXAM/)).toHaveValue("5.00");
  await modal.getByLabel(/Discount for DEMO-EXAM/).fill("10");
  await fill("Reason for change", "Staff explanation");
  await modal.getByLabel(/I reviewed the original/).check();
  await modal.getByLabel(/I reviewed the revised/).check();
  await save("Update estimate");
  await click("Inbox");
  await click("Patient portal");
  await click("Create patient pass");
  await modal.getByLabel("Treatment decision (optional)").selectOption({ index: 1 });
  await click("Issue one-time pass");
  const pass = await page.getByLabel("Patient pass", { exact: true }).inputValue();
  await click("Sign out & open kiosk");
  await expect(page).toHaveURL(practiceURL + "/portal.html");
  await fill("Patient pass", pass);
  await click("Open my portal");
  const app = page.locator("#app");
  await expect(app).toContainText("After savings $75.00");
  await expect(app).toContainText("Self-pay discount $10.00");
  await expect(app).not.toContainText(/Private note|Staff explanation|\$80\.00/);
  await click("Select this option");
  await fill("Your full name", "Alex Rivera");
  await page.getByRole("checkbox", { name: /reviewed these options/ }).check();
  await click("Accept option");
  await expect(app.locator(".decision-copy")).toContainText("Estimated patient share $75.00");
});
