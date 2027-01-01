"use strict";
const { test, expect } = require("./practice.cjs");
async function setup(page, practice) {
  const { api, click } = practice;
  const p = await api("insurance_plans", {
    carrier: "Example Dental",
    plan_name: "Evergreen",
    annual_max_cents: 25000,
    deductible_cents: 5000,
    coverage_percent: 80,
  });
  const e = await api("enrollments", {
    patient_id: 1,
    plan_id: p.id,
    subscriber_name: "Alex Rivera",
    subscriber_id: "PRIVATE-555",
    relationship: "self",
    effective_date: "2020-01-01",
  });
  await api("procedures", {
    patient_id: 1,
    code: "MOCK",
    fee_cents: 11000,
    description: "Second service",
    tooth: "8",
    surfaces: "M",
  });
  await page.evaluate(() => load());
  if (await practice.button("Menu").isVisible()) await click("Menu");
  await click("Account");
  await click("Benefit balances");
  await expect(page.locator("#by-balance")).toContainText("$250.00");
  await click("Estimate services");
  return {
    patient_id: 1,
    enrollment_id: e.id,
    service_date: await page.evaluate(() => localDate()),
  };
}
test("order office calculations, save the reviewed terms, check private print and withdraw stale offers", async ({
  page,
  practice,
}) => {
  const { click, save, modal, shot, api, button, fill } = practice;
  const ctx = await setup(page, practice);
  const items = page.locator("#prj-items"),
    review = page.locator("#prj-review");
  await items.getByLabel(/Demonstration examination/).check();
  await items.getByLabel(/Second service/).check();
  await click("Calculate estimate");
  await expect(review.locator("tbody tr").first()).toContainText("$28.00");
  await click("Move MOCK earlier");
  await expect(review).toBeEmpty();
  await click("Calculate estimate");
  await expect(review.locator("tbody tr").first()).toContainText("$48.00");
  await expect(review).toContainText("Estimated patient share$79.00");
  await shot("ordered-estimate");
  await page.getByLabel("Reserve pending claim estimates").uncheck();
  await expect(review).toBeEmpty();
  await click("Calculate estimate");
  await click("Save projection");
  await expect(modal).toContainText("Pending claims excluded");
  await modal.getByRole("checkbox").check();
  await save("Save projection");
  await page.locator(".prj-saved summary").click();
  await click("Print projection");
  const sheet = page.locator("#work-paper");
  await expect(sheet).toContainText("Estimated patient share $79.00");
  await expect(sheet).toContainText("Pending claims excluded");
  await expect(sheet).not.toContainText(/PRIVATE|Plan rate|Practice Admin|Jamie Chen/);
  await shot("projection-copy");
  await click("Close preview");
  const s = await api("benefits/balance", ctx);
  await api("benefits/record", {
    ...ctx,
    digest: s.digest,
    used_cents: 9900,
    deductible_cents: 5000,
    source: "Updated balance",
    confirm: true,
    request_id: "adjust-office-usage-1",
  });
  await click("Print projection");
  await expect(page.locator("#notice")).toContainText("no longer current");
  await expect(sheet).not.toBeVisible();
  await click("Withdraw projection");
  await fill("Reason", "Review restored usage");
  await modal.getByRole("checkbox").check();
  await save("Withdraw projection");
  await expect(page.locator(".prj-saved summary")).toContainText("Withdrawn");
  await expect(button("Print projection")).toHaveCount(0);
  await page.locator(".prj-saved summary").click();
  await expect(page.locator(".prj-saved")).toContainText("Review restored usage");
});
test("apply a saved office projection to one exact treatment option and hold the case on withdrawal", async ({
  page,
  practice,
}) => {
  const { api, click, save, modal, button, fill, shot } = practice;
  await setup(page, practice);
  await page
    .locator("#prj-items")
    .getByLabel(/examination/)
    .check();
  await click("Calculate estimate");
  await click("Save projection");
  await modal.getByRole("checkbox").check();
  await save("Save projection");
  await expect(page.locator(".prj-saved summary")).toContainText("Current");
  const [v] = (await api("state")).office_projections;
  await click("Treatment");
  await click("Cases");
  await click("New case");
  await fill("Case name", "Planned visit");
  await fill("Option name", "Exam");
  await modal.getByLabel(/Demonstration examination/).check();
  const choice = modal.getByRole("combobox", { name: /office projection/i });
  await choice.selectOption(`${v.id}-1`);
  await expect(modal).toContainText("Office projection · ");
  await expect(modal).toContainText("Est. patient $57.00");
  await modal.getByLabel(/Second service/).check();
  await expect(choice.locator("option")).toHaveCount(1);
  await modal.getByLabel(/Second service/).uncheck();
  await choice.selectOption(`${v.id}-1`);
  await save("Present case");
  await expect(button("Accept option")).toBeVisible();
  await click("Print case");
  await expect(page.locator("#work-paper")).toContainText("Office projection for services");
  await shot("office-case-copy");
  await click("Close preview");
  await api("benefits/withdraw", {
    patient_id: 1,
    projection_id: v.id,
    reason: "Changed payer details",
    request_id: "withdraw-office-offer-2",
    confirm: true,
  });
  await page.evaluate(() => load());
  await expect(button("Accept option")).toHaveCount(0);
  await expect(page.locator(".work-option")).toContainText("estimate needs review");
});
test("a compact quote refreshes after a change of service date without holding stale services", async ({
  page,
  practice,
}) => {
  const { click, fill, shot } = practice;
  await page.setViewportSize({ width: 405, height: 880 });
  await setup(page, practice);
  await page
    .locator("#prj-items")
    .getByLabel(/examination/)
    .check();
  await click("Calculate estimate");
  await expect(page.locator("#prj-review")).toContainText("$57.00");
  await expect(page.locator("#prj-review tbody tr:first-child [data-key=Patient]")).toBeInViewport({
    ratio: 1,
  });
  await shot("mobile-projection");
  expect(await page.evaluate(() => document.body.scrollWidth)).toBeLessThanOrEqual(405);
  await fill("Date in benefit year", "2030-01-01");
  await expect(page.locator("#prj-review")).toHaveCount(0);
  await click("Review year");
  await expect(page.locator("#by-balance")).toContainText("$250.00");
  await click("Estimate services");
  await expect(page.locator("#prj-items input:checked")).toHaveCount(0);
});
