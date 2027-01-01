"use strict";
const { test, expect } = require("./practice.cjs");
async function insurance(practice) {
  const { api } = practice;
  const plan = await api("insurance_plans", {
    carrier: "Example Dental",
    plan_name: "Dental shared",
    annual_max_cents: 100000,
    deductible_cents: 10000,
    coverage_percent: 80,
  });
  const enroll = (pid) =>
    api("enrollments", {
      patient_id: pid,
      plan_id: plan.id,
      subscriber_name: "Alex Rivera",
      subscriber_id: "FAM-PRIVATE",
      relationship: pid === 1 ? "self" : "child",
      effective_date: "2020-01-01",
    });
  const e = await enroll(1),
    family = await enroll(4);
  return { plan, e, family };
}
test("set a plan renewal, consider family limits and distinguish outside usage from pending claims", async ({
  page,
  practice,
}) => {
  const { fill, api, modal, click, save, shot } = practice;
  const { e, family } = await insurance(practice);
  await api("procedures/3/complete", {});
  const claim = await api("claims/create", {
    patient_id: 1,
    enrollment_id: e.id,
    procedure_ids: [3],
  });
  await page.evaluate(() => load());
  await click("Manage");
  await click("Benefit years");
  await click("Edit terms");
  await modal.getByLabel("First month of benefit year").selectOption("7");
  await fill("Family annual maximum ($)", "1500");
  await fill("Family deductible ($)", "120");
  await fill("Source or correction reason", "Plan terms reviewed");
  await modal.getByRole("checkbox").check();
  await save("Save benefit year");
  await expect(page.locator("#content")).toContainText("July 1");
  const context = {
    patient_id: 4,
    enrollment_id: family.id,
    service_date: await page.evaluate(() => localDate()),
  };
  const other = await api("benefits/balance", context);
  await api("benefits/record", {
    ...context,
    digest: other.digest,
    used_cents: 80000,
    deductible_cents: 9000,
    source: "Private other source",
    request_id: "outside-family-event-1",
    confirm: true,
  });
  await click("Patient balances");
  const box = page.locator("#by-balance");
  await expect(box).toContainText("Remaining$700.00");
  await expect(box).toContainText("Deductible left$30.00");
  await expect(box).toContainText("Incomplete figures");
  await click("Record outside usage");
  await fill("Outside benefits used ($)", "100");
  await fill("Outside deductible met ($)", "12");
  await fill("Source or correction reason", "Private outside source");
  await modal.getByRole("checkbox").check();
  await save("Save outside usage");
  await expect(box).toContainText("Remaining$600.00");
  await expect(box).toContainText("Deductible left$18.00");
  await click("Reserve estimate");
  await fill("Expected payment ($)", "50");
  await fill("Expected deductible ($)", "10");
  await fill("Source or correction reason", "Draft calculation");
  await modal.getByRole("checkbox").check();
  await save("Save reserve");
  await expect(box).toContainText("After pending$550.00");
  await expect(box).toContainText("$8.00 after pending");
  await expect(box).not.toContainText("Incomplete figures");
  await expect(box).not.toContainText(/Jamie Chen|Private other source|FAM-PRIVATE/);
  await expect(box.getByText("Reserve history (1)")).toBeVisible();
  await expect(page.getByRole("button", { name: "Revise estimate" })).toBeInViewport();
  await shot("benefit-balances");
  await click("Print summary");
  const sheet = page.locator("#work-paper");
  await expect(sheet).toContainText("Available after pending $550.00");
  await expect(sheet).not.toContainText(/Jamie Chen|Private|Draft calculation|FAM-PRIVATE/);
  await expect(sheet).not.toContainText("$900.00 used");
  await expect(sheet.locator(".by-table th")).toHaveCount(2);
  await shot("benefit-print");
  await click("Close preview");
  await api(`claims/${claim.id}/status`, { status: "void" }, "PUT");
  await click("Review year");
  await expect(box).toContainText("After pending$600.00");
  await expect(box).not.toContainText("Revise estimate");
  await fill("Date in benefit year", "2034-07-01");
  await expect(box).not.toContainText("Outside usage for this enrollment");
  await click("Review year");
  await expect(box).toContainText("2035-06-30");
  await expect(box).toContainText("After pending$1,000.00");
  expect((await api("state")).ledger).toHaveLength(1);
});
test("an open usage editor refuses a concurrent benefit correction and updates the selected patient", async ({
  page,
  practice,
}) => {
  const { api, click, modal, fill, shot } = practice;
  const { e } = await insurance(practice);
  await page.evaluate(() => load());
  await click("Account");
  await click("Benefit balances");
  await click("Record outside usage");
  const ctx = {
    patient_id: 1,
    enrollment_id: e.id,
    service_date: await page.evaluate(() => localDate()),
  };
  const s = await api("benefits/balance", ctx);
  await api("benefits/record", {
    ...ctx,
    used_cents: 1800,
    deductible_cents: 200,
    source: "New chart facts",
    confirm: true,
    request_id: "changed-benefits-test-1",
    digest: s.digest,
  });
  await fill("Outside benefits used ($)", "15");
  await fill("Outside deductible met ($)", "2");
  await fill("Source or correction reason", "Old form");
  await modal.getByRole("checkbox").check();
  await click("Save outside usage");
  await expect(modal.locator("#form-error")).toContainText("changed");
  await click("Cancel");
  await click("Review year");
  await expect(page.locator("#by-balance")).toContainText("New chart facts");
  await page.setViewportSize({ width: 390, height: 844 });
  await shot("mobile-benefits");
  await page.locator("#patient-select").selectOption("4");
  await expect(page.locator("#by-balance")).toContainText("No outside usage recorded");
  await expect(page.locator("#by-balance")).not.toContainText("New chart facts");
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
});
