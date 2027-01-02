"use strict";
const { test, expect } = require("./practice.cjs");
async function start(p, page) {
  const plans = [];
  for (const name of ["Alabaster", "Berry", "Citron"]) {
    const x = await p.api("insurance_plans", {
      carrier: "Acorn",
      plan_name: name,
      coverage_percent: 80,
      deductible_cents: 0,
      annual_max_cents: 125000,
      is_medical: name === "Citron",
    });
    plans.push(x);
  }
  const version = await p.api("insurance/fee-schedules", {
    purpose: "allowed",
    name: "Practice fee table",
    reason: "Example figures",
    fees: [
      { code: "FIX", cents: 18000, effective_from: "2020-01-01", effective_through: "" },
      { code: "ALT", cents: 10000, effective_from: "2020-01-01", effective_through: "" },
    ],
  });
  const { after } = await p.api("insurance/fee-schedules/assign", {
    plan_id: plans[0].id,
    expected: plans[0],
    version_id: version.id,
    reason: "Test rates",
  });
  await page.evaluate(() => load());
  await p.click("Manage");
  await p.click("Benefit years");
  await p.click("Shared substitutions");
  await expect(p.modal.getByText("Citron", { exact: false })).toHaveCount(0);
  await p.modal.getByLabel(/Alabaster/).check();
  await p.click("Add substitution");
  await p.fill("Charted code", "FIX");
  await p.fill("Substitute code", "ALT");
  await p.fill("Source or reason", "Example practice handbook");
  return { plan: after, other: plans[1] };
}
test("publish shared defaults, keep plans selected across filtering and check the actual plan allowance", async ({
  practice: p,
  page,
}) => {
  const { plan, other } = await start(p, page);
  await p.fill("Find a dental plan", "berry");
  await expect(p.modal.getByLabel(/Alabaster/)).toBeHidden();
  await p.modal.getByLabel(/Berry/).check();
  await expect(p.modal.locator("[data-bs-count]")).toHaveText(
    "2 selected across all plans · 1 shown",
  );
  await p.click("Review changes");
  const proof = p.modal.locator("#bs-proof");
  await expect(proof).toContainText("2 selected, 2 affected");
  await expect(proof).toContainText("All dates priced");
  await expect(proof).toContainText("1 with missing prices");
  await p.shot("shared-price-review");
  await proof.getByRole("checkbox").check();
  await p.save("Publish rules");
  await p.click("Shared history");
  const paper = page.locator("#work-paper");
  await expect(paper).toContainText("Example practice handbook");
  await expect(paper).toContainText("Alabaster");
  await expect(paper).toContainText("Berry");
  await p.click("Close preview");
  await p
    .button("Substitutions", page.locator("#content tr").filter({ hasText: "Alabaster" }))
    .click();
  await expect(page.locator(".bs-sheet")).toContainText("Shared defaults · Edition 1");
  await p.click("Test allowance");
  await p.fill("Service code", "FIX");
  await p.fill("Billed fee ($)", "200");
  await p.click("Check allowance");
  await expect(proof).toContainText("Shared · All sites");
  await expect(proof).toContainText("Current allowance$100.00");
  await p.click("Done");
  await p.click("Shared substitutions");
  await p.modal.getByLabel(/Berry/).uncheck();
  await p.fill("Source or reason", "Berry changed coverage");
  await p.click("Review changes");
  await expect(proof).toContainText("1 selected, 1 affected");
  await expect(proof).toContainText("Unchanged");
  await expect(proof).toContainText("Removed");
  await proof.getByRole("checkbox").check();
  await p.save("Publish rules");
  const editions = (await p.api("state")).benefit_substitution_versions;
  expect(editions[1].plan_ids).toEqual([plan.id]);
  expect(editions[1].affected).toEqual([other.id]);
});
test("a phone-sized review loses approval after a plan selection changes and rejects a concurrent price assignment", async ({
  practice: p,
  page,
}) => {
  const { plan, other } = await start(p, page);
  await page.setViewportSize({ width: 375, height: 810 });
  await p.click("Review changes");
  const proof = p.modal.locator("#bs-proof");
  await proof.getByRole("checkbox").check();
  await p.modal.getByLabel(/Berry/).check();
  await expect(proof).toBeEmpty();
  await p.click("Review changes");
  await expect(proof.getByRole("checkbox")).not.toBeChecked();
  await expect(proof).toContainText("1 with missing prices");
  await p.shot("shared-price-phone");
  expect(await p.modal.evaluate((x) => x.scrollWidth - x.clientWidth)).toBeLessThanOrEqual(1);
  await proof.getByRole("checkbox").check();
  await p.api("insurance/fee-schedules/assign", {
    plan_id: other.id,
    expected: other,
    version_id: plan.fee_schedule_version_id,
    reason: "Another workstation",
  });
  await p.click("Publish rules");
  await expect(page.locator("#form-error")).toContainText("Review the changed allowance rules");
  await p.click("Review changes");
  await expect(proof).not.toContainText("missing prices");
  await proof.getByRole("checkbox").check();
  await p.save("Publish rules");
  expect((await p.api("state")).benefit_substitution_versions).toHaveLength(1);
});
