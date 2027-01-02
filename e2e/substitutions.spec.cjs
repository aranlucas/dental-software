"use strict";
const { test, expect } = require("./practice.cjs");
async function start(p, page, settings = {}) {
  const plan = await p.api("insurance_plans", {
    carrier: "Acorn Health",
    plan_name: "Local plan",
    annual_max_cents: 150000,
    deductible_cents: 1000,
    coverage_percent: 80,
  });
  await p.api("enrollments", {
    patient_id: 1,
    plan_id: plan.id,
    subscriber_name: "Alex Rivera",
    subscriber_id: "DEMO-ACE",
    relationship: "self",
    effective_date: "2020-01-01",
  });
  if (!settings.noFees) {
    const version = await p.api("insurance/fee-schedules", {
      name: "Acorn fees",
      reason: "Fictional",
      purpose: "allowed",
      fees: [
        { code: "DEMO-EXAM", cents: 8000 },
        { code: "ALT", cents: 6000 },
        { code: "HIGH", cents: 10000 },
      ].map((row) => ({ ...row, effective_from: "2020-01-01", effective_through: "" })),
    });
    await p.api("insurance/fee-schedules/assign", {
      plan_id: plan.id,
      expected: plan,
      version_id: version.id,
      reason: "Example fees",
    });
  }
  await page.evaluate(() => load());
  if (settings.phone) await p.click("Menu");
  await p.click("Manage");
  await p.click("Benefit years");
  await p.click("Substitutions");
  const card = page.locator(".bs-sheet");
  await expect(card).toContainText(
    settings.noFees ? "No allowed fee schedule assigned" : "Acorn fees · Revision 1",
  );
  await p.click("Edit substitutions");
  await p.click("Add substitution");
  await p.fill("Charted code", "DEMO-EXAM");
  await p.fill("Substitute code", "ALT");
  await p.fill("Source or reason", "Private test handbook");
  return card;
}
async function project(p, page) {
  await p.click("Account");
  await p.click("Benefit balances");
  await p.click("Estimate services");
  await page
    .locator("#prj-items")
    .getByLabel(/Demonstration examination/)
    .check();
  await p.click("Calculate estimate");
  return page.locator("#prj-review");
}
const confirm = (page) => page.locator("#bs-proof").getByRole("checkbox");
test("compare original and alternate fees, release a reviewed substitution and calculate at the revised allowance", async ({
  practice: p,
  page,
}) => {
  const card = await start(p, page);
  await p.modal.getByLabel("Test a sample service").check();
  await p.fill("Service code", "DEMO-EXAM");
  await p.fill("Tooth (optional)", "31");
  await p.fill("Billed fee ($)", "85");
  await p.click("Review changes");
  const report = page.locator("#bs-proof");
  await expect(report).toContainText("Current allowance$80.00");
  await expect(report).toContainText("Proposed allowance$60.00");
  await expect(report).toContainText("ALT reduces the estimate basis by $20.00");
  await confirm(page).check();
  await p.shot("substitutions-editor");
  await p.fill("Substitute code", "HIGH");
  await expect(report).toBeEmpty();
  await p.click("Publish rules");
  await expect(page.locator("#form-error")).toContainText("Review and confirm");
  await p.click("Review changes");
  await expect(report).toContainText("HIGH does not lower");
  await p.fill("Substitute code", "alt");
  await p.click("Review changes");
  await confirm(page).check();
  await p.save("Publish rules");
  await expect(card).toContainText("Rule edition 1");
  await card.getByText("Substitution history (1)").click();
  await expect(card.getByText("Private test handbook")).toBeVisible();
  await p.click("Test allowance");
  await p.fill("Billed fee ($)", "85");
  await p.click("Check allowance");
  await expect(report).toContainText("Current allowance$60.00");
  await p.click("Done");
  const estimate = await project(p, page);
  await expect(estimate).toContainText("ALT reduces the estimate basis by $20.00");
  await expect(estimate).toContainText("Estimated patient share$45.00");
  await expect(p.button("Save projection")).toBeVisible();
  await p.shot("substitution-estimate");
  const state = await p.api("state");
  expect(state.ledger).toEqual([]);
  expect(state.procedures[0].code).toBe("DEMO-EXAM");
  expect(state.procedures[0].fee_cents).toBe(8500);
});
test("a missing alternate price blocks the office quote and a retired rule remains in history", async ({
  practice: p,
  page,
}) => {
  const card = await start(p, page, { noFees: true });
  await p.click("Review changes");
  await confirm(page).check();
  await p.save("Publish rules");
  const estimate = await project(p, page);
  await expect(estimate).toContainText("No dated fee for ALT");
  await expect(p.button("Save projection")).toHaveCount(0);
  await p.click("Manage");
  await p.click("Benefit years");
  if (!(await card.isVisible())) await p.click("Substitutions");
  await p.click("Edit substitutions");
  await p.click("Remove rule");
  await p.fill("Source or reason", "Retire a rule with a missing price");
  await p.click("Review changes");
  await expect(page.locator("#bs-proof")).toContainText("Proposed rules · 0");
  await confirm(page).check();
  await p.save("Publish rules");
  await expect(card).toContainText("Rule edition 2");
  await expect(card).toContainText("Substitution history (2)");
  const r = (await p.api("state")).benefit_substitution_versions;
  expect(r[1].previous_id).toBe(r[0].id);
  expect(r[0].rules[0].substitute).toBe("ALT");
  expect(r[1].rules).toEqual([]);
});
test("on a phone a specific molar rule can keep the original price and an edit clears the prior review", async ({
  practice: p,
  page,
}) => {
  await page.setViewportSize({ width: 380, height: 805 });
  await start(p, page, { phone: true });
  await p.click("Add substitution");
  const line = page.locator("#bs-lines fieldset").last();
  await line.getByLabel("Charted code").fill("DEMO-EXAM");
  await line.getByLabel("Tooth group").selectOption("second_molar");
  await line.getByLabel("Keep original allowance").check();
  await expect(line.getByLabel("Substitute code")).toBeDisabled();
  await p.modal.getByLabel("Test a sample service").check();
  await p.fill("Service code", "DEMO-EXAM");
  await p.fill("Tooth (optional)", "A");
  await p.fill("Billed fee ($)", "85");
  await p.click("Review changes");
  const result = page.locator("#bs-proof");
  await expect(result).toContainText(
    "Second molar · $80.00 originally · Keep the original allowance",
  );
  expect(await p.modal.evaluate((x) => x.scrollWidth - x.clientWidth)).toBeLessThanOrEqual(1);
  await p.shot("substitutions-phone");
  await p.fill("Tooth (optional)", "3");
  await expect(result).toBeEmpty();
  await p.click("Review changes");
  await expect(result).toContainText("Proposed allowance$60.00");
  await confirm(page).check();
  await p.save("Publish rules");
  await expect(page.locator(".bs-sheet")).toContainText("Second molar");
});
