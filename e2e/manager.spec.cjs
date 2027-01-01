"use strict";
const { test, expect } = require("./practice.cjs");
const fs = require("node:fs/promises");
test("locate active plans, review contact holds, assign follow-up once and open live balances", async ({
  page,
  practice,
}) => {
  const { api, click, save, modal, shot, button } = practice;
  const { today } = await api("financing/available/1");
  const plans = [];
  for (const pid of [1, 4, 1]) {
    const entry = await api("ledger", {
      patient_id: pid,
      amount_cents: 40000,
      kind: "charge",
      description: "Private ledger details",
    });
    plans.push(
      await api("payment-plans/create", {
        patient_id: pid,
        title: "Open treatment",
        charge_ids: [entry.id],
        installment_count: 4,
        frequency: "monthly",
        first_due_date: today,
      }),
    );
  }
  await api("patients/4", { phone: "415-555-0184" }, "PUT");
  await api("cashier/collections", {
    patient_id: 4,
    expected_balance_cents: 40000,
    status: "hold",
    note: "Staff note",
    request_id: "monthly-payment-hold-0001",
  });
  await page.evaluate(() => load());
  await click("Finance");
  await click("Plan manager");
  const area = page.locator("#pm-page"),
    results = area.locator("#pm-results");
  await expect(results).toContainText("3 active plans · 2 patients");
  await expect(results).toContainText("$300.00");
  await expect(results).toContainText("Statement hold");
  await shot("manager-worklist");
  const [file] = await Promise.all([page.waitForEvent("download"), click("Export CSV")]);
  const csv = await fs.readFile(await file.path(), "utf8");
  expect(csv).toContain("Review account");
  expect(csv).not.toContain("415-555-0184");
  expect(csv).not.toContain("Private ledger details");

  await api("patients/1", { phone: "415-555-0135" }, "PUT");
  await click("Export CSV");
  await expect(page.locator("#notice")).toContainText("Refresh and review");
  await practice.button("Refresh", area).click();
  await expect(results).toContainText("415-555-0135");
  await area.getByLabel("Find a patient or plan").fill("alex");
  await expect(results).toHaveAttribute("inert", "");
  await click("Apply filters");
  await expect(results).toContainText("2 active plans · 1 patient");
  await expect(results).not.toContainText("Jamie Chen");
  await click("Print list");
  const paper = page.locator("#work-paper");
  await expect(paper).toContainText("2 payment plans");
  await expect(paper).not.toContainText("Jamie Chen");
  await click("Close preview");
  await click("Select this page");
  await click("Assign follow-up (2)");
  await expect(modal).toContainText("Create 1 task");
  await modal.getByLabel("Billing team member").selectOption({ label: "Practice Admin" });
  await modal.getByRole("checkbox").check();
  await save("Assign review");
  await expect(results).toContainText("Follow-up · Practice Admin");
  await expect(area.getByLabel(`Select plan #${plans[0].id}`, { exact: true })).toBeDisabled();
  const updated = await api("state");
  expect(updated.tasks.filter((task) => task.patient_id === 1)).toHaveLength(1);
  await page.setViewportSize({ width: 390, height: 840 });
  await area.locator(".pm-filters > summary").click();
  await area.locator(".pm-row").first().scrollIntoViewIfNeeded();
  await shot("manager-mobile");
  expect(await area.evaluate((e) => e.scrollWidth <= e.clientWidth + 1)).toBe(true);
  await button("Open plan", area).first().click();
  await expect(page.getByRole("heading", { name: "Open treatment" })).toBeVisible();
  await expect(page.locator("#content")).toContainText("$400.00");
});
