"use strict";
const { test, expect } = require("./practice.cjs");
async function setup(p, page, missing = false) {
  const plan = await p.api("insurance_plans", {
    carrier: "Fictional PPO",
    plan_name: "Green group",
    annual_max_cents: 99900,
    deductible_cents: 1000,
    coverage_percent: 80,
  });
  await p.api("enrollments", {
    patient_id: 1,
    plan_id: plan.id,
    subscriber_name: "Alex Rivera",
    subscriber_id: "PLAN-GREEN",
    relationship: "self",
    effective_date: "2020-01-01",
  });
  const fee = await p.api("insurance/fee-schedules", {
    purpose: "allowed",
    name: "Covered prices",
    reason: "Fictional contract",
    fees: [
      {
        code: missing ? "NEW" : "DEMO-EXAM",
        cents: 8000,
        effective_from: "2020-01-01",
        effective_through: "",
      },
      { code: "ALT", cents: 6000, effective_from: "2020-01-01", effective_through: "" },
    ],
  });
  const { after } = await p.api("insurance/fee-schedules/assign", {
    plan_id: plan.id,
    expected: plan,
    version_id: fee.id,
    reason: "Fixture",
  });
  const selection = {
    plan_id: plan.id,
    expected_plan: after,
    previous_id: null,
    rules: [
      {
        code: "DEMO-EXAM",
        area: "all",
        substitute: "ALT",
        effective_from: "2020-01-01",
        effective_through: null,
      },
    ],
  };
  const { digest } = await p.api("benefits/substitutions/check", selection);
  await p.api("benefits/substitutions/save", {
    selection,
    digest,
    source: "Practice policy",
    confirm: true,
    request_id: "substitute-sample-setup",
  });
  await page.evaluate(() => load());
  await p.click("Manage");
  await p.click("Benefit years");
  await p.click("Contract reductions");
  await expect(page.locator("#bc-plan")).toContainText("Covered prices");
  await p.click("Edit contract");
  await p.modal.getByLabel("Alternate benefits", { exact: true }).check();
  await p.fill("Source or reason", "Private clause 42");
  return after;
}
async function publish(p, page) {
  await p.click("Review contract");
  const review = page.locator("#bc-check");
  await expect(review).toContainText("1 enrollment");
  await review.getByRole("checkbox").check();
  await p.save("Publish contract");
  await expect(page.locator("#bc-plan")).toContainText("Contract edition 1");
}
async function project(p, page) {
  await p.click("Account");
  await p.click("Benefit balances");
  await p.click("Estimate services");
  await page
    .locator("#prj-items")
    .getByLabel(/examination/)
    .check();
  await p.click("Calculate estimate");
  return page.locator("#prj-review");
}
async function quote(p, page) {
  await p.click("Save projection");
  await p.modal.getByRole("checkbox").check();
  await p.save("Save projection");
  await expect(page.locator(".prj-saved summary")).toContainText("Current");
  await page.locator(".prj-saved summary").click();
  await p.click("Print projection");
  const paper = page.locator("#work-paper");
  await expect(paper).toContainText("Est. reduction");
  await expect(paper).toContainText("Estimated patient share $40.00");
  await expect(paper).toContainText("$5.00");
  for (const hidden of ["Private clause", "ALT", "PLAN-GREEN", "Covered prices"])
    await expect(paper).not.toContainText(hidden);
  return paper;
}
test("base the contractual reduction on the original price, apply the alternate allowance to insurance and carry both to a case", async ({
  practice: p,
  page,
}) => {
  await setup(p, page);
  await p.click("Review contract");
  const box = page.locator("#bc-check");
  await box.getByRole("checkbox").check();
  await p.modal.getByLabel("Excluded services", { exact: true }).check();
  await expect(box).toBeEmpty();
  await p.modal.getByLabel("Excluded services", { exact: true }).uncheck();
  await publish(p, page);
  const area = await project(p, page);
  await expect(area).toContainText("Est. reduction $5.00 · Contract fee $80.00");
  await expect(area).toContainText("ALT reduces the estimate basis by $20.00");
  await expect(area).toContainText("Estimated patient share$40.00");
  await p.shot("contract-benefits");
  await quote(p, page);

  const paper = page.locator("#work-paper");
  expect(
    await paper.getByRole("columnheader", { name: "Deductible" }).evaluate((th) => {
      const range = document.createRange();
      range.selectNodeContents(th);
      return range.getClientRects().length;
    }),
  ).toBe(1);
  await page.setViewportSize({ width: 385, height: 836 });
  expect(await paper.evaluate((x) => x.scrollWidth - x.clientWidth)).toBeLessThanOrEqual(1);
  await p.shot("contract-copy-phone");
  await page.setViewportSize({ width: 1280, height: 720 });
  await p.shot("contract-copy");
  await p.click("Close preview");
  const [offer] = (await p.api("state")).office_projections;
  await p.click("Treatment");
  await p.click("Cases");
  await p.click("New case");
  await p.fill("Case name", "Review visit");
  await p.fill("Option name", "Exam");
  await p.modal.getByLabel(/Demonstration examination/).check();
  await p.modal.getByRole("combobox", { name: /office projection/i }).selectOption(`${offer.id}-1`);
  await expect(p.modal).toContainText("Est. patient $40.00");
  await p.save("Present case");
  await p.click("Print case");
  const handout = page.locator("#work-paper");
  await expect(handout).toContainText("$5.00");
  await expect(handout).toContainText("$40.00");
  await expect(handout).not.toContainText("Private clause");
  expect((await p.api("state")).ledger).toEqual([]);
});
test("retiring a contract blocks a print already on screen", async ({ practice: p, page }) => {
  const plan = await setup(p, page);
  await publish(p, page);
  await project(p, page);
  const paper = await quote(p, page);
  const [rule] = (await p.api("state")).benefit_contract_versions;
  const selection = { plan_id: plan.id, expected_plan: plan, previous_id: rule.id, periods: [] };
  const { digest } = await p.api("benefits/contracts/check", selection);
  await p.api("benefits/contracts/save", {
    selection,
    digest,
    source: "Expired plan",
    confirm: true,
    request_id: "contract-close-another-desk",
  });
  await page.evaluate(() => {
    window.print = () => {
      window.calledPrint = true;
    };
  });
  await p.button("Print", paper).click();
  await expect(paper).toBeHidden();
  await expect(page.locator("#notice")).toContainText("no longer current");
  expect(await page.evaluate(() => !!window.calledPrint)).toBe(false);
});
test("overlapping dates block publication, and missing original prices hold an estimate on a phone", async ({
  practice: p,
  page,
}) => {
  await setup(p, page, true);
  await page.setViewportSize({ width: 390, height: 844 });
  await p.click("Add period");
  await p.click("Review contract");
  await expect(page.locator("#form-error")).toContainText("cannot overlap");
  await p.modal.getByRole("button", { name: "Remove period" }).last().click();
  await p.click("Review contract");
  await expect(page.locator("#bc-check")).toContainText("Alternate benefits");
  await p.shot("contract-phone");
  expect(await p.modal.evaluate((n) => n.scrollWidth - n.clientWidth)).toBeLessThanOrEqual(1);
  await publish(p, page);
  await p.click("Menu");
  const area = await project(p, page);
  await expect(area).toContainText("Missing contract fee for the original service");
  await expect(p.button("Save projection")).toHaveCount(0);
});
