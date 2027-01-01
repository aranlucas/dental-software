"use strict";
const { test, expect } = require("./practice.cjs");
test("reconcile a declined installment then confirm the exact receipt and retain authorization history", async ({
  page,
  practice,
}) => {
  const { api, click, modal, fill, save, shot, button } = practice;
  const { today } = await api("financing/available/1");
  const charge = await api("ledger", {
    patient_id: 1,
    kind: "charge",
    description: "Staff ledger details",
    amount_cents: 50000,
  });
  const p = await api("payment-plans/create", {
    patient_id: 1,
    title: "Restoration agreement",
    charge_ids: [charge.id],
    first_due_date: today,
    installment_count: 2,
    frequency: "monthly",
  });
  await page.evaluate(() => load());
  await click("Finance");
  await click("Outside payments");
  const area = page.locator("#op-page");
  await expect(area).toContainText("No current authorization");
  await click("Record authorization");
  await fill("Authorization reference", "MASK-AGREE");
  await fill("Valid through", today);
  await fill("Limit per installment ($)", "250");
  await modal.getByRole("checkbox").check();
  await save("Record authorization");
  await click("Record result");
  await modal.getByLabel("Outside outcome").selectOption("declined");
  await modal.getByLabel("Reason").selectOption("expired");
  await fill("Transaction reference", "DEMO-REF-A");
  await fill("Confirmed amount ($)", "20");
  await click("Review result");
  await expect(modal).toContainText("exactly the due amount");
  await fill("Confirmed amount ($)", "250.00");
  await click("Review result");
  await expect(modal.locator("#op-summary")).toContainText("Expired method");
  await modal.getByRole("checkbox").check();
  await save("Save result");
  await expect(area).toContainText("Review the declined attempt");
  await expect(button("Record result")).toHaveCount(0);
  expect((await api("state")).ledger).toHaveLength(1);
  await click("Resolve decline");
  await modal.getByLabel("Resolution").selectOption("updated");
  await modal.getByRole("checkbox").check();
  await save("Resolve decline");
  await click("Record result");
  await modal.getByLabel("Outside outcome").selectOption("paid");
  await fill("Transaction reference", "DEMO-REF-B");
  await fill("Confirmed amount ($)", "250.00");
  await click("Review result");
  const proof = modal.locator("#op-summary");
  await expect(proof).toContainText(`#${charge.id} · $250.00`);
  await fill("Transaction reference", "DEMO-REF-C");
  await expect(proof).toBeEmpty();
  await click("Review result");
  await expect(proof).toContainText("DEMO-REF-C");
  await modal.getByRole("checkbox").check();
  await shot("installment-posting");
  await save("Save result");
  await expect(area).toContainText("Upcoming");
  const now = await api("state");
  expect(now.ledger).toHaveLength(2);
  expect(now.installment_results.map((r) => r.status)).toEqual(["declined", "resolved", "paid"]);
  expect(now.payment_plan_payments[0].plan_id).toBe(p.id);
  await area.locator(".op-item summary").click();
  await expect(area.getByText(/Payment recorded/)).toBeVisible();
  await expect(area).not.toContainText("Staff ledger details");
  await page.setViewportSize({ width: 390, height: 840 });
  await area.locator(".op-item").scrollIntoViewIfNeeded();
  await shot("installment-mobile");
  expect(await area.evaluate((el) => el.scrollWidth <= el.clientWidth + 1)).toBe(true);
  await click("View plan");
  await expect(page.getByRole("heading", { name: "Restoration agreement" })).toBeVisible();
});
