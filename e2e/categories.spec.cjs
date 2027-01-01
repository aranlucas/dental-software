"use strict";
const { test, expect } = require("./practice.cjs");
async function setup(page, practice, mixed = false) {
  const { api, click, modal, fill, save } = practice;
  const plan = await api("insurance_plans", {
    carrier: "Example Dental",
    plan_name: "Ortho benefits",
    coverage_percent: 80,
    annual_max_cents: 45000,
    deductible_cents: 0,
  });
  const e = await api("enrollments", {
    patient_id: 1,
    plan_id: plan.id,
    subscriber_name: "Alex Rivera",
    relationship: "self",
    subscriber_id: "FAM-CATEGORY",
    effective_date: "2020-01-01",
  });
  const extra = await api("procedures", {
    patient_id: 1,
    description: "Sample orthodontic stage",
    code: "DEMO-ALIGN",
    fee_cents: 60000,
  });
  if (mixed) {
    for (const id of [3, extra.id]) await api(`procedures/${id}/complete`, {});
    await api("claims/create", {
      patient_id: 1,
      enrollment_id: e.id,
      procedure_ids: [3, extra.id],
    });
  }
  await page.evaluate(() => load());
  await click("Manage");
  await click("Benefit years");
  await click("Plan rules");
  await click("Add maximum");
  await fill("Category name", "Orthodontic stages");
  await fill("Procedure codes, separated by commas", "DEMO-ALIGN, SAMPLE");
  await modal.getByLabel("Limit period").selectOption("lifetime");
  await modal.getByLabel("Keep outside the general annual maximum").check();
  await fill("Individual maximum ($)", "300");
  await fill("Family maximum ($), optional", "500");
  await fill("Source or correction reason", "Private category terms");
  await modal.getByLabel(/all enrollments/).check();
  await save("Save maximum");
  await expect(page.locator("#bl-plan")).toContainText(
    "Orthodontic stages · Lifetime · Separate maximum",
  );
  await click("Patient balances");
  await expect(page.locator(".cat-pool")).toContainText("$300.00 after pending");
}
test("record an independent orthodontic lifetime maximum and project only the remaining amount", async ({
  page,
  practice,
}) => {
  const { click, fill, save, shot, modal, api } = practice;
  await setup(page, practice);
  await click("Record category usage");
  await fill("Outside category payments ($)", "175.50");
  await fill("Source or correction reason", "Private outside payments");
  await modal.getByRole("checkbox").check();
  await save("Save usage");
  const pool = page.locator(".cat-pool");
  await expect(pool).toContainText("$124.50 after pending");
  await expect(pool).toContainText("Family$500.00$175.50");
  await pool.scrollIntoViewIfNeeded();
  await shot("category-balances");
  await click("Estimate services");
  const choices = page.locator("#prj-items");
  await choices.getByLabel(/Sample orthodontic/).check();
  await choices.getByLabel(/Demonstration examination/).check();
  await click("Calculate estimate");
  const review = page.locator("#prj-review");
  await expect(review).toContainText("Orthodontic stages · Separate · $0.00 left");
  await expect(review).toContainText("Available after care$382.00");
  await expect(review).toContainText("Estimated insurance$192.50");
  await click("Print summary");
  const sheet = page.locator("#work-paper");
  await expect(sheet).toContainText("Category limits");
  await expect(sheet).toContainText("After pending $124.50");
  await expect(sheet).not.toContainText(/Private|FAM-CATEGORY|Family|\$500.00|\$175.50/);
  await click("Close preview");
  expect((await api("state")).ledger).toHaveLength(0);
});
test("allocate a pending claim across lifetime and annual limits, then replace the estimate and recheck", async ({
  page,
  practice,
}) => {
  const { fill, save, click, modal, shot, button, api } = practice;
  await setup(page, practice, true);
  await click("Reserve estimate");
  await fill("Expected payment ($)", "260");
  await fill("Expected deductible ($)", "0");
  await fill("Source or correction reason", "Review reserve");
  await modal.getByRole("checkbox").check();
  await save("Save reserve");
  await expect(page.locator("#by-balance")).toContainText("Assign pending claim estimates");
  await click("Assign estimate");
  await modal.getByLabel(/DEMO-EXAM/).fill("62.50");
  await modal.getByLabel(/DEMO-ALIGN/).fill("197.49");
  await expect(modal).toContainText("$0.01 to assign");
  await fill("Source or correction reason", "Line notes");
  await modal.getByRole("checkbox").check();
  await button("Save allocation", modal).click();
  await expect(modal.locator("#form-error")).toContainText("add up");
  await modal.getByLabel(/DEMO-ALIGN/).fill("197.50");
  await expect(modal).toContainText("Full estimate assigned");
  await expect(modal.locator("#form-error")).toBeEmpty();
  await shot("claim-allocations");
  await save("Save allocation");
  await expect(page.locator(".by-claim")).toContainText("General $62.50 · Separate $197.50");
  await expect(page.locator(".cat-pool")).toContainText("$102.50 after pending");
  await expect(page.locator("#by-balance")).toContainText("After pending$387.50");
  await click("Revise estimate");
  await fill("Expected payment ($)", "210");
  await fill("Source or correction reason", "Revised total");
  await modal.getByRole("checkbox").check();
  await save("Save reserve");
  await expect(button("Assign estimate")).toBeVisible();
  await expect(page.locator(".by-claim")).toContainText("Allocation history (1)");
  const s = await api("state");
  expect(s.category_allocations).toHaveLength(1);
  expect(s.ledger).toHaveLength(2);
});
