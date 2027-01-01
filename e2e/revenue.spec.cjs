"use strict";
const { test, expect } = require("./practice.cjs");
test("preauthorization through claim batches, payer review, receipt and allocation", async ({
  page,
  practice,
}) => {
  const { api, save, fill, click, button, modal, shot } = practice;
  const plan = await api("insurance_plans", {
    carrier: "Harbor Dental",
    plan_name: "Standard PPO",
    coverage_percent: 80,
  });
  await api("enrollments", {
    patient_id: 1,
    plan_id: plan.id,
    subscriber_name: "Alex Rivera",
    subscriber_id: "RIVERA-1",
    effective_date: "2020-01-01",
  });
  await page.evaluate(() => load());
  await click("Claims");
  await click("Preauthorizations");
  await click("Request preauthorization");
  await modal.getByRole("checkbox", { name: /DEMO-EXAM/ }).check();
  await fill("Narrative", "Review the planned examination.");
  await save("Save request");
  await click("Record response");
  await modal.getByRole("combobox", { name: "Response" }).selectOption("partial");
  await fill("Authorization or reference", "P-300");
  await fill("Approved amount ($)", "70.00");
  await fill("Payer response or reason", "Fictional response.");
  await save("Save response");
  await expect(page.getByText("$70.00 approved")).toBeVisible();
  await api("procedures/3/complete", {});
  await page.evaluate(() => load());
  await click("Unbilled");
  await click("Draft claim");
  await save("Save draft");
  const snapshot = await api("state");
  const claim = snapshot.claims[0];
  expect(claim.authorizations[0].reference).toEqual("P-300");
  const select = () =>
    page.getByRole("checkbox", { name: `Claim #${claim.id} for Alex Rivera` }).check();
  await select();
  await click("Mark ready");
  await fill("Batch reference", "Group A");
  await modal.getByRole("checkbox").check();
  await save("Save ready batch");
  await select();
  await click("Record submission");
  await fill("Batch reference", "Submitted B");
  await modal.getByRole("checkbox").check();
  await save("Save submission");
  await click("Batches");
  await page.getByText(/Submitted B ·/).click();
  const [out] = await Promise.all([page.waitForEvent("download"), click("Export batch")]);
  expect(out.suggestedFilename()).toMatch(/enamel-claims-\d+\.json/);
  await click("Claim worklist");
  await click("Activity");
  await modal.getByRole("combobox", { name: "Follow-up type" }).selectOption("denial");
  await fill("Activity note", "Fictional denial for review");
  await fill("Next follow-up", "2031-01-18");
  await save("Record activity");
  await expect(page.locator("summary").getByText("denial", { exact: true })).toBeVisible();
  await shot("claims");
  await select();
  await click("Post remittance");
  await fill("Check or EFT reference", "EFT-1");
  await fill("Deposit total ($)", "61.00");
  await fill("Payment ($)", "60.00");
  await fill("Deductible ($)", "15");
  await fill("Write-off ($)", "10");
  await modal.getByRole("checkbox", { name: /Post reported/ }).check();
  await click("Preview posting");
  await expect(modal.getByRole("alert")).toContainText("control total");
  await fill("Deposit total ($)", "60.00");
  await click("Preview posting");
  await expect(button("Confirm posting")).toBeVisible();
  await shot("remittance");
  expect((await api("state")).ledger).toHaveLength(1);
  await click("Confirm posting");
  await modal.getByRole("checkbox").check();
  await save("Post to ledger");
  const final = await api("state");
  expect(final.claims[0]).toMatchObject({ status: "received", paid_cents: 6000 });
  expect(final.ledger.map((l) => l.amount_cents)).toEqual([8500, -6000, -1000]);
  expect(final.allocations.map((l) => l.amount_cents)).toEqual([1000, 6000]);
  expect(final.claim_outcomes[0].writeoffs_posted).toBeTruthy();
  expect(final.remittances).toHaveLength(1);
  expect((await api("patients/1/account")).balance_cents).toEqual(1500);
  await page.setViewportSize({ width: 390, height: 844 });
  await click("Claim worklist");
  await page.getByRole("combobox", { name: "View", exact: true }).selectOption("received");
  await shot("claims-mobile");
  expect(await page.evaluate(() => document.body.scrollWidth)).toBeLessThanOrEqual(390);
});
