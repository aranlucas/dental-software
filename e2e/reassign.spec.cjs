"use strict";
const { test, expect } = require("./practice.cjs");
async function setup(page, p) {
  await p.api("patients/4", { guarantor_id: 1 }, "PUT");
  await p.api("patients/7", { guarantor_id: 1 }, "PUT");
  await p.api("ledger", {
    kind: "charge",
    amount_cents: 3250,
    patient_id: 4,
    description: "Balance should stay on Jamie",
  });
  await page.evaluate(() => load());
  await p.click("Patients");
  await p.click("Households");
}
const payer = (page, name) => page.locator("#dialog").getByRole("combobox", { name });
async function approve(p) {
  await p.fill("Reason for change", "New family arrangement verified");
  await p.modal.getByLabel(/I verified authority/).check();
}
test("change a whole family's guarantor, preserving the ledger and the full change history", async ({
  practice: p,
  page,
}) => {
  await setup(page, p);
  const before = await p.api("state");
  await p.click("Change guarantor");
  await payer(page, "New guarantor").selectOption("4");
  await p.click("Review household change");
  await expect(p.modal.getByLabel("Reason for change")).toBeVisible();
  await expect(p.modal).toContainText("$32.50");
  await p.shot("household-reassign");
  await approve(p);
  await p.save("Save household change");
  await expect(page.locator("#content")).toContainText("Guarantor · #4 · Jamie Chen");
  const after = await p.api("state");
  expect(after.ledger).toEqual(before.ledger);
  expect(after.appointments).toEqual(before.appointments);
  expect(after.patients.find((x) => x.id === 4).guarantor_id).toBeNull();
  expect(after.patients.find((x) => x.id === 7).guarantor_id).toBe(4);
  await p.click("Household history");
  await expect(page.locator("#work-paper")).toContainText("New family arrangement verified");
  await expect(page.locator("#work-paper")).toContainText("Sam Taylor");
  await p.click("Close preview");
});
test("move one guarantor into a second household on a phone while two members stay together", async ({
  practice: p,
  page,
}) => {
  await setup(page, p);
  await page.setViewportSize({ width: 375, height: 712 });
  await p.click("Move members");
  await payer(page, "Guarantor for selected members").selectOption("10");
  await payer(page, "Guarantor for remaining members").selectOption("7");
  await p.click("Review household change");
  await expect(p.modal.getByLabel("Reason for change")).toBeVisible();
  await expect(p.modal.locator(".phone-rows")).toHaveCount(2);
  await expect(p.modal.locator('[data-caption="New guarantor"]').first()).toContainText(
    "Robin Patel",
  );
  const widths = await p.modal
    .locator(".table-wrap")
    .evaluateAll((tables) => tables.map((el) => el.scrollWidth - el.clientWidth));
  expect(Math.max(...widths)).toBeLessThanOrEqual(1);
  await p.shot("household-split-phone");
  expect(await p.modal.evaluate((d) => d.scrollWidth - d.clientWidth)).toBeLessThanOrEqual(1);
  await approve(p);
  await p.save("Save household change");
  await expect(page.locator("#content")).toContainText("Guarantor · #10 · Robin Patel");
  const after = await p.api("state");
  expect(after.patients.find((x) => x.id === 1).guarantor_id).toBe(10);
  expect(after.patients.find((x) => x.id === 4).guarantor_id).toBe(7);
  expect(after.patients.find((x) => x.id === 7).guarantor_id).toBeNull();
});
test("a concurrent payment stops a stale split and a fresh preview lets a member separate", async ({
  practice: p,
  page,
}) => {
  await setup(page, p);
  const begin = async () => {
    await p.click("Move members");
    await p.modal.getByLabel(/Alex Rivera/).uncheck();
    await p.modal.getByLabel(/Jamie Chen/).check();
    await payer(page, "Guarantor for selected members").selectOption("4");
    await p.click("Review household change");
  };
  await begin();
  await approve(p);
  await p.api("ledger", {
    kind: "payment",
    amount_cents: -3150,
    patient_id: 4,
    description: "Outside payment",
    payment_method: "cash",
  });
  await p.click("Save household change");
  await expect(page.locator("#form-error")).toContainText("account changed");
  expect((await p.api("state")).patients.find((x) => x.id === 4).guarantor_id).toBe(1);
  await p.click("Cancel");
  await begin();
  await approve(p);
  await expect(p.modal).toContainText("$1.00");
  await p.save("Save household change");
  const result = await p.api("state");
  expect(result.patients.find((x) => x.id === 4).guarantor_id).toBeNull();
  expect(result.patients.find((x) => x.id === 7).guarantor_id).toBe(1);
});
