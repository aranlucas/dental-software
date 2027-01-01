"use strict";
const { test, expect } = require("./practice.cjs");
test("close a day, deposit a receipt, balance the journal and reconcile without touching patient balances", async ({
  page,
  practice,
}) => {
  const { api, save, fill, click, modal, shot } = practice;
  const ok = () => modal.getByRole("checkbox").check();
  await api("procedures/3/complete", {});
  await api("ledger", {
    kind: "payment",
    payment_method: "cash",
    patient_id: 1,
    amount_cents: -8500,
    description: "Fictional day sheet payment",
  });
  await page.evaluate(() => load());
  await click("Finance");
  await click("Day close");
  await expect(page.getByText("Missing charges", { exact: false })).toHaveCount(0);
  await click("Close day");
  await fill("Counted cash ($)", "85");
  await ok();
  await save("Save closeout");
  await expect(page.getByText(/Reviewed · version 1/)).toBeVisible();
  await shot("daily-review");
  await click("Deposits");
  await page.locator("[data-deposit]").check();
  await expect(page.locator("#deposit-count")).toHaveText("1 selected · $85.00");
  await click("Prepare deposit");
  await fill("Deposit reference", "Clinic-001");
  await fill("Verified deposit total ($)", "85");
  await ok();
  await save("Save deposit");
  await page.getByText(/Clinic-001 ·/).click();
  await click("Print slip");
  await expect(page.locator("#work-paper")).toContainText("Alex Rivera");
  await click("Close preview");
  await click("Day close");
  await expect(page.getByText(/New activity since/)).toBeVisible();
  await click("Revise closeout");
  await fill("Counted cash ($)", "85");
  await fill("Closeout note", "Matched the deposit");
  await ok();
  await save("Save closeout");
  await expect(page.getByText(/Reviewed · version 2/)).toBeVisible();
  await click("Books");
  await click("Add account");
  await fill("Four-digit code", "5500");
  await fill("Account name", "Courier service");
  await modal.getByRole("combobox", { name: "Account type" }).selectOption("expense");
  await save("Create account");
  await click("New journal entry");
  await fill("Journal reference", "Office-001");
  await fill("Memo", "Fictional delivery");
  await modal.getByRole("combobox", { name: "Account 1" }).selectOption("5500");
  await fill("Debit 1 ($)", "10");
  await fill("Credit 2 ($)", "10");
  await click("Add line");
  await click("Remove");
  await expect(page.locator("#journal-total")).toContainText("Difference $0.00");
  await save("Post entry");
  await expect(page.locator(".rcm-summary")).toContainText("$75.00");
  await shot("journal");
  await click("Reconcile");
  await page.getByRole("checkbox", { name: "Clinic-001" }).check();
  await page.getByRole("checkbox", { name: "Office-001" }).check();
  await fill("Ending balance ($)", "75");
  await expect(page.locator("#bank-difference")).toContainText("Difference $0.00");
  await shot("bank");
  await click("Review reconciliation");
  await fill("Statement reference", "Close-001");
  await ok();
  await save("Lock statement");
  await expect(page.getByText(/This period has been reconciled/)).toBeVisible();
  const s = await api("state");
  expect(s.ledger).toHaveLength(2);
  expect(s.reconciliations[0].closing_cents).toEqual(7500);
  await page.setViewportSize({ width: 390, height: 844 });
  await page.locator("summary").filter({ hasText: "Close-001" }).click();
  await shot("bank-mobile");
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
});
