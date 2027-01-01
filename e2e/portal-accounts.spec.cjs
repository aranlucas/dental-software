"use strict";
const { test, expect } = require("./practice.cjs");
test("a personal pass shows the selected schedule and payments until a statement hold", async ({
  page,
  practice,
  practiceURL,
}) => {
  const { click, api, modal, button, shot } = practice;
  const { today } = await api("financing/available/1");
  const entry = await api("ledger", {
    kind: "charge",
    patient_id: 1,
    description: "Private charge detail",
    amount_cents: 45000,
  });
  const plan = await api("payment-plans/create", {
    patient_id: 1,
    charge_ids: [entry.id],
    title: "Staff-only label",
    installment_count: 3,
    frequency: "monthly",
    first_due_date: today,
  });
  const paid = await api("ledger", {
    kind: "payment",
    patient_id: 1,
    description: "Private credit memo",
    amount_cents: 3500,
  });
  await api(`payment-plans/${plan.id}/payments`, {
    payment_id: paid.id,
    amount_cents: 3500,
    request_id: "apply-portal-test-01",
  });
  await page.evaluate(() => load());
  await click("Inbox");
  await click("Patient portal");
  await click("Create patient pass");
  const schedule = modal.getByLabel("Active payment plan (optional)");
  await expect(schedule).toHaveValue("");
  await schedule.selectOption(String(plan.id));
  await modal.getByLabel(/Include up to 50 payments/).check();
  await expect(modal.getByLabel(/Include current balance/)).not.toBeChecked();
  await click("Issue one-time pass");
  const pass = await page.getByLabel("Patient pass", { exact: true }).inputValue();
  await expect(page.locator("dialog[open]")).toContainText(`Plan #${plan.id}`);
  await click("Done");
  await page.goto(practiceURL + "/portal.html");
  await page.setViewportSize({ width: 390, height: 840 });
  await page.getByLabel("Patient pass").fill(pass);
  await click("Open my portal");
  const report = page.locator("#my-plan"),
    history = page.locator("#my-payments");
  await expect(report).toContainText("$115.00");
  await expect(report).toContainText("$415.00");
  await report.locator("summary").click();
  await expect(report.locator("li")).toHaveCount(3);
  await report.scrollIntoViewIfNeeded();
  await shot("portal-payment-plan");
  expect(await report.evaluate((e) => e.scrollWidth <= e.clientWidth + 1)).toBeTruthy();
  await history.locator("summary").click();
  await expect(history).toContainText("$35.00");
  await expect(page.locator("#app")).not.toContainText(
    /Current balance|Private|Staff-only label|Jamie Chen|Practice Admin/,
  );
  await click("Ask about my plan");
  await expect(page.getByLabel("Subject")).toHaveValue("My payment plan");
  await click("Cancel");
  await api("cashier/collections", {
    patient_id: 1,
    status: "hold",
    expected_balance_cents: 41500,
    note: "Staff only",
    request_id: "hold-for-review-123",
  });
  await button("Refresh").click();
  await expect(report).toHaveCount(0);
  await expect(history).toHaveCount(0);
  await expect(page.getByRole("heading", { name: "Appointments" })).toBeVisible();
});
