"use strict";
const { test, expect } = require("./practice.cjs");
async function fixture(practice) {
  const { api } = practice;
  const all = [];
  for (const [carrier, priority] of [
    ["Example Dental", 2],
    ["Vista Benefits", 5],
  ]) {
    const plan = await api("insurance_plans", { carrier, plan_name: "Fictional PPO" });
    all.push(
      await api("enrollments", {
        patient_id: 1,
        plan_id: plan.id,
        priority,
        subscriber_name: "Alex Rivera",
        subscriber_id: `DEMO-${priority}`,
        effective_date: "2020-01-01",
      }),
    );
  }
  await api("procedures/3/complete", {});
  return all;
}
test("draft and hold a second claim, review its earlier payer and freeze coordination in the batch", async ({
  page,
  practice,
}) => {
  const { api, click, fill, button, modal, save, shot } = practice;
  const [first] = await fixture(practice);
  const claim = await api("claims/create", {
    patient_id: 1,
    enrollment_id: first.id,
    procedure_ids: [3],
  });
  await page.evaluate(() => load());
  await click("Claims");
  await click("Coordination");
  await click("Draft secondary claim");
  await modal.getByLabel(/I verified/).check();
  await save("Create next claim");
  await expect(page.locator(".cob-entry")).toContainText("Waiting for results");
  await expect(button("Review results")).toHaveCount(0);
  const path = `claims/${claim.id}`;
  for (const status of ["ready", "submitted"]) await api(path + "/status", { status }, "PUT");
  const paid = await api(path + "/receive", { amount_cents: 5000 });
  await api(path + "/outcomes", {
    expected: paid,
    revision: 0,
    note: "Primary response",
    lines: [{ procedure_id: 3, payment_cents: 5000, writeoff_cents: 1000, deductible_cents: 500 }],
  });
  await click("Refresh");
  await expect(page.locator(".cob-entry")).toContainText("$35.00");
  await shot("cob-review");
  await click("Review results");
  await fill("Coordination review note", "Confirmed prior payer.");
  await modal.getByLabel(/I verified/).check();
  await save("Review and mark ready");
  await expect(page.locator(".cob-status")).toHaveText("Reviewed");
  await click("Print review");
  await expect(page.locator("#work-paper")).toContainText("Example Dental");
  await click("Close preview");
  await click("Claim worklist");
  const s = await api("state");
  const id = s.claims[1].id;
  await page.getByRole("checkbox", { name: `Claim #${id} for Alex Rivera` }).check();
  await click("Record submission");
  await fill("Batch reference", "SECOND-123");
  await modal.getByRole("checkbox").check();
  await save("Save submission");
  const final = await api("state");
  expect(final.claim_batches[0].claims[0].coordination.assessment.prior_paid_cents).toBe(5000);
  expect(final.ledger.map((l) => l.amount_cents)).toEqual([8500, -5000]);
});
test("record an external explanation of benefits without creating another patient payment", async ({
  page,
  practice,
}) => {
  const { api, click, fill, modal, save, shot } = practice;
  const [, second] = await fixture(practice);
  await api("claims/create", { patient_id: 1, enrollment_id: second.id, procedure_ids: [3] });
  await page.evaluate(() => load());
  await click("Claims");
  await click("Coordination");
  await click("Outside EOB · Example Dental");
  await fill("EOB reference", "Fictional EOB 7");
  await fill("Payment ($)", "42.25");
  await fill("Write-off ($)", "10");
  await fill("Source or correction reason", "Test documentation");
  await modal.getByLabel(/I checked/).check();
  await save("Record EOB");
  await expect(page.locator(".cob-entry")).toContainText("$42.75");
  await page.setViewportSize({ width: 390, height: 860 });
  await shot("cob-mobile");
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
  const s = await api("state");
  expect(s.external_eobs).toHaveLength(1);
  expect(s.ledger.map((l) => l.amount_cents)).toEqual([8500]);
});
