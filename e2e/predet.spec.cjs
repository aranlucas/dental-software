"use strict";
const { test, expect } = require("./practice.cjs");
async function draft(page, practice, second = true) {
  const { api, modal, click, fill, save } = practice;
  const plan = await api("insurance_plans", {
    carrier: "Example Benefits",
    plan_name: "North PPO",
  });
  const enrollment = await api("enrollments", {
    patient_id: 1,
    plan_id: plan.id,
    subscriber_name: "Alex Rivera",
    subscriber_id: "TEST-PD-1",
    effective_date: "2020-01-01",
  });
  if (second)
    await api("procedures", {
      patient_id: 1,
      code: "DEMO-ADD",
      description: "Follow-up service",
      fee_cents: 4500,
      tooth: "8",
    });
  await page.evaluate(() => load());
  await click("Claims");
  await click("Predeterminations");
  await click("Request estimate");
  await modal.getByLabel(/DEMO-EXAM/).check();
  if (second) await modal.getByLabel(/DEMO-ADD/).check();
  await fill("Request narrative", "Fictional request for planned services.");
  await modal.getByLabel(/checked the treatment/).check();
  await save("Save estimate request");
  return { plan, enrollment };
}
test("request benefits, review two services, amend the patient estimate and match a later claim", async ({
  page,
  practice,
}) => {
  const { click, fill, save, modal, api, shot } = practice;
  const { enrollment } = await draft(page, practice);
  const expand = async () => {
    const entry = page.locator(".pde-entry");
    if (!(await entry.evaluate((el) => el.open))) await entry.locator(":scope > summary").click();
  };
  await expand();
  await click("Print request");
  const sheet = page.locator("#work-paper");
  await expect(sheet).toContainText("Predetermination");
  await expect(sheet).toContainText("Fictional request for planned services.");
  await expect(sheet).toContainText("$130.00");
  await click("Close preview");
  await click("Record handoff");
  await fill("Handoff reference", "Simulated 8");
  await fill("Staff note", "Private handoff note.");
  await modal.getByLabel(/reviewed the request/).check();
  await save("Record handoff");
  await expand();
  await click("Request more information");
  await fill("Staff note", "Waiting on test documentation.");
  await modal.getByLabel(/reviewed the request/).check();
  await save("Record information request");
  await expand();
  await click("Enter estimate");
  await fill("Payer reference", "TEST-REF-07");
  await fill("Expiration date", await page.evaluate(() => dayOffset(localDate(), 120)));
  await fill("Plan estimate 1 ($)", "52.00");
  await fill("Estimated reduction 1 ($)", "8.00");
  await fill("Deductible 1 ($)", "12.00");
  await modal.getByRole("combobox", { name: "Result 2" }).selectOption("excluded");
  await fill("Plan estimate 2 ($)", "0");
  await fill("Payer explanation 2", "Internal reason from the payer");
  await fill("Staff note", "Internal response explanation");
  await expect(modal.locator("#pde-total")).toContainText("Estimated patient share $70.00");
  await shot("predet-entry");
  await modal.getByLabel(/reviewed the request/).check();
  await save("Save payer estimate");
  await expand();
  await expect(page.locator(".pde-entry")).toContainText("Waiting on test documentation.");
  await shot("predet-review");
  await click("Print estimate");
  await expect(sheet).toContainText("Estimated patient share · $70.00");
  await expect(sheet).toContainText("Includes $12.00");
  await expect(sheet).not.toContainText("Internal");
  await expect(sheet).not.toContainText("Private handoff note");
  await expect(sheet).not.toContainText("TEST-PD-1");
  await expect(sheet).toContainText("No payment due");
  await shot("predet-print");
  await click("Close preview");
  await click("Amend estimate");
  await fill("Plan estimate 1 ($)", "51.00");
  await fill("Reason for amendment", "Updated payer correspondence");
  await modal.getByLabel(/reviewed the request/).check();
  await save("Save payer estimate");
  const state = await api("state");
  expect(state.ledger).toHaveLength(0);
  expect(state.preauthorizations).toHaveLength(0);
  expect(state.predeterminations[0].estimate.patient_cents).toBe(7100);
  await api("procedures/3/complete", {});
  const claim = await api("claims/create", {
    patient_id: 1,
    enrollment_id: enrollment.id,
    procedure_ids: [3],
  });
  expect(claim.authorizations).toEqual([]);
  expect(claim.predeterminations[0].procedure_ids).toEqual([3]);
  await page.evaluate(() => load());
  await click("Claim worklist");
  await page.locator(".rcm-entry summary").click();
  await expect(page.locator(".rcm-detail")).toContainText("Predetermination TEST-REF-07");
  await click("Predeterminations");
  await page.setViewportSize({ width: 390, height: 844 });
  await expand();
  await shot("predet-mobile");
  expect(await page.evaluate(() => document.body.scrollWidth)).toBeLessThanOrEqual(390);
});
