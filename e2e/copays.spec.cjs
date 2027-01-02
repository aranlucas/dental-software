"use strict";
const { test, expect } = require("./practice.cjs");
async function plan(p, page) {
  const x = await p.api("insurance_plans", {
    carrier: "Practice Health",
    plan_name: "Select 10",
    annual_max_cents: 155000,
    deductible_cents: 5000,
    coverage_percent: 75,
  });
  const e = await p.api("enrollments", {
    plan_id: x.id,
    patient_id: 1,
    subscriber_name: "Alex Rivera",
    subscriber_id: "Local-1405",
    relationship: "self",
    effective_date: "2020-01-01",
  });
  await page.evaluate(() => load());
  return { x, e };
}
async function enter(p, page) {
  await p.click("Account");
  await p.click("Plan coverage rules");
  await expect(
    page.getByRole("heading", { name: "Plan coverage rules", exact: true }),
  ).toBeVisible();
  await expect(page.locator("#title")).toHaveText("Account");
  await p.click("Add rule");
  await p.fill("Rule label", "Routine visit");
  await p.fill("Patient copayment ($)", "15");
  await p.fill("Insurance percent", "60");
  await p.click("Save changes");
  await expect(page.locator("#form-error")).toContainText("Enter only one amount");
  await p.fill("Insurance percent", "");
  await p.modal.getByLabel("Waive deductible for this rule").check();
  await expect(page.locator("#form-error")).toBeEmpty();
  await expect(p.modal.getByLabel("First code")).toBeHidden();
  await p.shot("copay-entry");
  await p.click("Save changes");
  await expect(p.modal).not.toBeVisible();
  await expect(page.locator("#content")).toContainText("$15.00 patient copay");
  await p.click("Save rule set");
  await p.fill("Reason / information source", "Fictional employer plan");
  await p.save();
  await expect(page.locator("#content")).toContainText("Fictional employer plan");
  await p.click("Back to coverage");
}
test("a waived deductible and fixed copay appear in the account editor and the service calculation", async ({
  page,
  practice: p,
}) => {
  await plan(p, page);
  await enter(p, page);
  await p.click("Benefit balances");
  await p.click("Estimate services");
  await page
    .locator("#prj-items")
    .getByLabel(/Demonstration examination/)
    .check();
  await p.click("Calculate estimate");
  const total = page.locator("#prj-review");
  await expect(total).toContainText("$15.00 patient copay");
  await expect(total).toContainText("Estimated patient share$15.00");
  await expect(total).toContainText("$70.00");
  await p.shot("copay-estimate");
  expect((await p.api("state")).ledger).toEqual([]);
});
test("billing can open and return from the shared editor without entering the clinical chart", async ({
  page,
  practice: p,
}) => {
  await plan(p, page);
  await p.api("staff", {
    username: "billing",
    display_name: "Billing Clerk",
    role: "billing",
    password: "Fictional-billing-1357",
  });
  await p.click("Sign out");
  await p.fill("Username", "billing");
  await p.fill("Password", "Fictional-billing-1357");
  await p.click("Sign in");
  await enter(p, page);
  await expect(page.locator("#title")).toHaveText("Account");
  await expect(page.getByText("Insurance coverage", { exact: true })).toBeVisible();
  await expect(p.button("Plan coverage rules")).toBeVisible();
});
