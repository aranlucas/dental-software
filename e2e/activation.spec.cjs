"use strict";
const { test, expect } = require("./practice.cjs");
async function ready(practice) {
  const { api } = practice;
  const ch = await api("ledger", {
    patient_id: 1,
    amount_cents: 120000,
    kind: "charge",
    description: "Completed care",
  });
  const { today } = await api("financing/available/1");
  const selection = {
    title: "Visit agreement",
    patient_id: 1,
    charge_ids: [ch.id],
    valid_through: today,
    options: [
      {
        label: "One year",
        frequency: "monthly",
        rate_bps: 1200,
        count: 12,
        first: today,
        grace: 0,
        down_cents: 20000,
      },
    ],
  };
  const { digest } = await api("financing/preview", selection);
  const x = await api("financing/offer", {
    selection,
    digest,
    request_id: "terms-review-001",
    confirm: true,
  });
  const decision = await api("financing/paper", {
    patient_id: 1,
    offer_id: x.id,
    revision: 1,
    choice: 1,
    signer_name: "Alex Rivera",
    reference: "Fictional file",
    confirm: true,
    request_id: "signed-choice-001",
  });
  return { patient_id: 1, offer_id: x.id, revision: 2, decision_id: decision.id };
}
test("activate exact terms and post due interest once without reposting principal", async ({
  page,
  practice,
}) => {
  const { click, save, modal, fill, api, button, shot } = practice;
  await ready(practice);
  await page.evaluate(() => load());
  await click("Account");
  await click("Financing");
  await click("Review activation");
  await expect(modal).toContainText("$1,266.19");
  await expect(modal).toContainText("$200.00");
  await modal.getByRole("checkbox").check();
  await save("Activate plan");
  const area = page.locator(".fn-active");
  await expect(area).toContainText("Signed terms · One year");
  await expect(area).toContainText("For review");
  await expect(area).toContainText("$10.00");
  const plan = (await api("state")).payment_plans[0];
  await expect(button("Post interest")).toHaveCount(1);
  await click("Post interest");
  await expect(modal).toContainText("$1,000.00");
  await fill("Review note", "Reviewed installment 1");
  await modal.getByRole("checkbox").check();
  await save("Post interest");
  await expect(area).toContainText("Interest history · 1");
  await shot("plan-signed");
  await click("Print plan");
  const print = page.locator("#work-paper");
  await expect(print).toContainText("$288.85");
  await expect(print).toContainText("$1,210.00");
  await expect(print).not.toContainText("Completed care");
  await expect(print).not.toContainText("Reviewed installment 1");
  await expect(print).not.toContainText("Practice Admin");
  await page.emulateMedia({ media: "print" });
  const pdf = await page.pdf({
    format: "Letter",
    margin: { left: "12mm", right: "12mm", top: "12mm", bottom: "12mm" },
  });
  if (process.env.ENAMEL_EVIDENCE)
    await require("node:fs/promises").writeFile(
      require("node:path").join(process.env.ENAMEL_EVIDENCE, "plan-statement.pdf"),
      pdf,
    );
  expect(pdf.toString("latin1").match(/\/Type\s*\/Page\b/g)).toHaveLength(1);
  await page.emulateMedia({ media: "screen" });
  await click("Close preview");
  await expect(button("Post interest")).toHaveCount(0);
  const before = await api("state");
  expect(before.ledger).toHaveLength(2);
  expect(before.ledger[1].amount_cents).toBe(1000);
  expect((await api("payment-plans/" + plan.id)).remaining_cents).toBe(121000);
  await click("Reverse interest");
  await fill("Review note", "Correct example");
  await modal.getByRole("checkbox").check();
  await save("Reverse interest");
  await expect(area).toContainText("Interest history · 2");
  await expect(area).toContainText("Reversed");
  const reversed = await api("state");
  expect(reversed.ledger[1]).toEqual(before.ledger[1]);
  expect(reversed.ledger[2].amount_cents).toBe(-1000);
  await click("Close plan");
  await fill("Reason for closure", "No further periods");
  await save();
  await click("Financing");
  await expect(page.locator(".fn-history")).toContainText("closed");
  await click(`Open plan #${plan.id}`);
  await expect(area).toContainText("frozen");
  await expect(button("Post interest")).toHaveCount(0);
  await expect(area).not.toContainText("For review");
});
test("a newly allocated payment invalidates the old interest review and allows a new waiver", async ({
  page,
  practice,
}) => {
  const { click, save, modal, fill, api } = practice,
    q = await ready(practice);
  const { digest } = await api("financing/activation", q);
  const plan = await api("financing/activate", {
    ...q,
    digest,
    confirm: true,
    request_id: "activate-account-002",
  });
  await page.evaluate(() => load());
  await click("Account");
  await click("View plan");
  await click("Post interest");
  const payment = await api("ledger", {
    patient_id: 1,
    kind: "payment",
    description: "Payment",
    amount_cents: -50000,
  });
  await api(`payment-plans/${plan.id}/payments`, {
    payment_id: payment.id,
    amount_cents: 50000,
    request_id: "receipt-of-payment-0002",
  });
  await fill("Review note", "Stale");
  await modal.getByRole("checkbox").check();
  await practice.button("Post interest", modal).click();
  await expect(modal.locator("#form-error")).toContainText("Refresh before reviewing");
  await page.keyboard.press("Escape");
  await click("Back to account");
  await click("View plan");
  await click("Waive");
  await expect(modal).toContainText("$7.00");
  await fill("Review note", "Fictional waiver");
  await modal.getByRole("checkbox").check();
  await save("Waive interest");
  await expect(page.locator(".fn-active")).toContainText("Waived");
  expect((await api("state")).ledger).toHaveLength(2);
});
