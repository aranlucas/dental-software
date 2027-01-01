"use strict";
const { test, expect } = require("./practice.cjs");
async function setup(page, practice) {
  const { api, click } = practice;
  const p = await api("insurance_plans", {
    carrier: "Example carrier",
    plan_name: "Shared group",
    coverage_percent: 80,
    deductible_cents: 12000,
    annual_max_cents: 150000,
  });
  const e = await api("enrollments", {
    plan_id: p.id,
    patient_id: 1,
    subscriber_name: "Alex Rivera",
    subscriber_id: "FICT-LIM",
    relationship: "self",
    effective_date: "2020-01-01",
  });
  await page.evaluate(() => load());
  await click("Manage");
  await click("Benefit years");
  await click("Plan rules");
  return { p, e };
}
async function configure(practice) {
  const { click, modal, fill, save } = practice;
  await click("Add rule");
  await fill("Rule name", "Covered exams");
  await fill("Codes, separated by commas", "DEMO-EXAM, MOCK");
  await fill("Effective from", "2020-01-01");
  await fill("Waiting period in months", "6");
  await modal.getByLabel("Service frequency").selectOption("rolling");
  await fill("Rolling months", "12");
  await modal.getByLabel("Waive the deductible for these codes").check();
  await fill("Source or correction reason", "Policy evidence");
  await modal.getByLabel(/reviewed the terms/).check();
  await save("Save rule");
}
async function project(page, practice, amount) {
  await practice.click("Estimate services");
  await page
    .locator("#prj-items")
    .getByLabel(/examination/)
    .check();
  await practice.click("Calculate estimate");
  await expect(page.locator("#prj-review")).toContainText("Estimated insurance" + amount);
}
test("check plan frequency, save an outside service, exclude it when voided and inspect the audit history", async ({
  page,
  practice,
}) => {
  const { click, fill, modal, save, shot, api, button } = practice;
  await setup(page, practice);
  await configure(practice);
  const rules = page.locator("#bl-plan");
  await expect(rules).toContainText("12 rolling months");
  await expect(rules).toContainText("Wait 6 mo");
  await click("Patient balances");
  await expect(page.locator("#by-balance")).toContainText("$1,500.00");
  await project(page, practice, "$68.00");
  const r = page.locator("#prj-review");
  await expect(r).toContainText("Deductible waived");
  await click("Close");
  await click("Coverage rules");
  await click("Record covered date");
  await fill("Covered procedure code", "MOCK");
  await fill("Source or correction reason", "Private outside record");
  await modal.getByLabel(/excluded services/).check();
  await save("Record date");
  const history = page.locator("#bl-coverage");
  await expect(history).toContainText("MOCK");
  await expect(history).toContainText("Private outside record");
  await shot("benefit-coverage");
  await project(page, practice, "$0.00");
  await expect(r).toContainText("1 of 1 services used");
  await expect(r).toContainText("Review from");
  await shot("limit-hit");
  await click("Void date");
  await fill("Source or correction reason", "Wrong service");
  await modal.getByRole("checkbox").check();
  await save("Void date");
  await expect(history).toContainText("Voided · Wrong service");
  await expect(button("Void date")).toHaveCount(0);
  await project(page, practice, "$68.00");
  await click("Save projection");
  await modal.getByRole("checkbox").check();
  await save("Save projection");
  await page.locator(".prj-saved summary").click();
  await click("Print projection");
  await expect(page.locator("#work-paper")).not.toContainText(
    /Outside|Wrong service|MOCK|FICT-LIM|Covered exams|Policy evidence/i,
  );
  await click("Close preview");
  expect((await api("state")).ledger).toHaveLength(0);
});
test("replace one enrollment’s rules, clear the override and preserve the published plan", async ({
  page,
  practice,
}) => {
  const { click, fill, modal, save, api, shot } = practice;
  await setup(page, practice);
  await configure(practice);
  await click("Patient balances");
  await expect(page.locator("#by-balance")).toContainText("$1,500.00");
  await click("Coverage rules");
  const root = page.locator("#bl-coverage");
  await practice.button("Edit", root).click();
  await fill("Through age (optional)", "12");
  await modal.getByLabel("Service frequency").selectOption("");
  await fill("Source or correction reason", "Member policy terms");
  await modal.getByLabel(/full replacement/).check();
  await shot("edit-limits");
  await save("Save rule");
  await expect(root).toContainText("Enrollment override");
  await expect(root).toContainText("Through age 12");
  await project(page, practice, "$0.00");
  await expect(page.locator("#prj-review")).toContainText("Past covered age 12");
  await click("Restore plan rules");
  await modal.getByRole("checkbox").check();
  await fill("Source or correction reason", "Follow plan again");
  await save("Restore rules");
  await expect(root).toContainText("Rule history (2)");
  await expect(root).toContainText("Plan rules");
  await project(page, practice, "$68.00");
  const records = (await api("state")).benefit_limit_editions;
  expect(records.map((x) => x.inherit)).toEqual([false, false, true]);
});
