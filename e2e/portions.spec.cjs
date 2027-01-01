"use strict";
const { test, expect } = require("./practice.cjs");
async function seed(page, api) {
  const today = await page.evaluate(() => localDate());
  const plan_id = (
    await api("insurance_plans", {
      carrier: "Example Dental",
      plan_name: "Sample",
      annual_max_cents: 100000,
      deductible_cents: 10000,
      coverage_percent: 80,
    })
  ).id;
  const enrollment_id = (
    await api("enrollments", {
      patient_id: 1,
      plan_id,
      subscriber_name: "Alex Rivera",
      subscriber_id: "PRIVATE1234",
      relationship: "self",
      effective_date: "2020-01-01",
    })
  ).id;
  await api("procedures/3/complete", {});
  const claim_id = (
    await api("claims/create", { patient_id: 1, enrollment_id, procedure_ids: [3] })
  ).id;
  for (const status of ["ready", "submitted"])
    await api(`claims/${claim_id}/status`, { status }, "PUT");
  const context = { patient_id: 1, enrollment_id, service_date: today };
  const reserve = async (n) => {
    const { digest } = await api("benefits/balance", context);
    await api("benefits/record", {
      ...context,
      digest,
      used_cents: n,
      deductible_cents: 0,
      claim_id,
      source: "Private pending estimate",
      confirm: true,
      request_id: "review-benefit-claim-" + n,
    });
  };
  await reserve(5200);
  const { id } = await api("ledger", {
    patient_id: 1,
    kind: "charge",
    description: "Private plan charge",
    amount_cents: 8000,
  });
  await api("payment-plans/create", {
    patient_id: 1,
    title: "Private plan",
    charge_ids: [id],
    frequency: "monthly",
    first_due_date: today,
    installment_count: 2,
  });
  await page.evaluate(() => load());
  return reserve;
}
test("opt in to reviewed insurance and installment amounts on different charges and recheck the printed estimate", async ({
  page,
  practice,
}) => {
  const { api, click, modal, save, button, shot } = practice;
  const reserve = await seed(page, api);
  await click("Finance");
  await click("Billing cycles");
  const card = page.locator(".bcy-family").filter({ hasText: "Alex Rivera" });
  await button("Set up billing", card).click();
  await modal.getByRole("checkbox", { name: /I reviewed the recipient/ }).check();
  await save("Save billing preferences");
  await expect(card).toContainText("Account review");
  await button("Edit billing", card).click();
  await modal.getByLabel("Include submitted claims", { exact: false }).check();
  await modal.getByLabel("Include payment plans", { exact: false }).check();
  await modal.getByRole("checkbox", { name: /I reviewed the recipient/ }).check();
  await save("Save billing preferences");
  await expect(card).toContainText("$73.00 due now");
  await expect(card).toContainText("$165.00");
  await card.locator("summary").first().click();
  await expect(card).toContainText("Expected insurance $52.00");
  await expect(card).toContainText("Future installments $40.00");
  await click("Prepare families");
  await modal.getByRole("checkbox", { name: /Alex Rivera/ }).check();
  await click("Review copies");
  const result = modal.locator("#fbs-review");
  await expect(result).toContainText("Estimated amount due");
  await expect(result).toContainText("$73.00");
  await expect(result).toContainText("Estimated insurance payment");
  await expect(result).toContainText("Installments due later");
  await expect(result).not.toContainText("Private plan");
  await expect(result).not.toContainText("PRIVATE1234");
  await modal.getByRole("checkbox", { name: /I verified each recipient/ }).check();
  await save("Save family statements");
  await click("Preview for print");
  const copy = page.locator("#work-paper .fbs-page");
  await expect(copy).toContainText("includes $40.00 in installments due");
  await copy.locator("table").scrollIntoViewIfNeeded();
  await shot("statement-portions");
  await reserve(4600);
  await click("Print");
  await expect(page.locator("#notice")).toContainText("statement changed");
  expect((await api("state")).ledger).toHaveLength(2);
});
