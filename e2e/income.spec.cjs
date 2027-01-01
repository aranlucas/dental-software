"use strict";
const { test, expect } = require("./practice.cjs");
const fs = require("node:fs/promises");
async function seed(page, practice) {
  const { api, click } = practice;
  const pay = async (n, provider, date) =>
    api("ledger", {
      patient_id: 1,
      description: "Private account memo",
      amount_cents: n,
      kind: n < 0 ? "payment" : "charge",
      provider,
      ...(n < 0 ? { payment_method: "cash" } : {}),
      service_date: date,
    });
  const today = await page.evaluate(() => localDate());
  const d = new Date(today + "T12:00:00Z");
  d.setUTCDate(d.getUTCDate() - 3);
  const old = d.toISOString().slice(0, 10);
  const payment = await pay(-15500, "Front Desk", old);
  for (const [provider, n] of [
    ["Dr Rivera", 7000],
    ["Dr Green", 5500],
  ]) {
    const charge = await pay(n + 500, provider, today);
    await api("allocations/create", {
      patient_id: 1,
      credit_id: payment.id,
      charge_id: charge.id,
      amount_cents: n,
    });
  }
  await page.evaluate(() => load());
  await click("Reports");
  await click("Income allocation");
  await expect(page.locator("#inc-results")).toContainText("Dr Rivera");
  return { today, old };
}
test("reconcile a payment split between providers and keep filtered print and CSV rows in sync", async ({
  page,
  practice,
}) => {
  const { click, shot } = practice;
  await seed(page, practice);
  const results = page.locator("#inc-results");
  await expect(page.locator(".inc-control")).toContainText("Balanced");
  await expect(results.locator(".rcm-summary")).toContainText("$125.00");
  await shot("income-applied");
  await results.locator(".inc-meter").first().scrollIntoViewIfNeeded();
  await shot("income-breakdown");
  await practice.button("Dr Rivera", results).click();
  await expect(results).not.toContainText("Dr Green");
  await click("All groups · Dr Rivera");
  await click("More filters");
  await page.locator("#inc-extra [name=flag]").selectOption("advance");
  await click("More filters");
  await expect(results).toContainText("Paid before service");
  await click("Clear filters");
  await page
    .locator("#inc-work")
    .getByRole("combobox", { name: "Treating provider", exact: true })
    .selectOption({ label: "Dr Green" });
  await expect(results).not.toContainText("Dr Rivera");
  await expect(results.locator(".rcm-summary")).toContainText("$55.00");
  await click("Print report");
  const paper = page.locator("#work-paper");
  await expect(paper).toContainText("$55.00");
  await expect(paper).not.toContainText("Dr Rivera");
  await expect(paper).not.toContainText("Private account memo");
  await page.keyboard.press("Escape");
  const [file] = await Promise.all([page.waitForEvent("download"), click("Export rows")]);
  const csv = await fs.readFile(await file.path(), "utf8");
  expect(csv).toContain("Dr Green");
  expect(csv).toContain("5500");
  expect(csv).not.toMatch(/Dr Rivera|Private account memo/);
  await click("Unapplied cash");
  await expect(results).toContainText("$30.00");
  await expect(results).toContainText("Front Desk");
  await click("Open charges");
  await expect(results).toContainText("$10.00");
  await page.setViewportSize({ width: 390, height: 844 });
  await shot("income-small");
  expect(await page.evaluate(() => document.body.scrollWidth <= innerWidth + 1)).toBe(true);
  await results.getByRole("button", { name: "Alex Rivera #1" }).first().click();
  await expect(page.locator("#patient-select")).toHaveValue("1");
  await expect(page.locator("#income")).toHaveCount(0);
});
test("select a payment date and replay its allocations at two historical cutoffs", async ({
  page,
  practice,
}) => {
  const { click } = practice;
  const { today, old } = await seed(page, practice);
  await page.locator("#inc-basis").selectOption("receipt");
  await page.locator("#inc-from").fill(old);
  await page.locator("#inc-to").fill(old);
  await page.locator("#inc-cutoff").fill(old);
  await click("Run report");
  await expect(page.locator("#inc-results")).toContainText("No matching entries");
  await expect(page.locator(".inc-control")).toContainText("$155.00");
  await page.locator("#inc-cutoff").fill(today);
  await click("Run report");
  await expect(page.locator("#inc-results")).toContainText("$125.00");
  await page.locator("#inc-work").getByLabel("Group by").selectOption("method");
  await expect(page.locator("#inc-results")).toContainText("cash");
  await page.locator("#inc-basis").selectOption("allocation");
  await expect(page.locator("#inc-cutoff")).toBeDisabled();
  await expect(page.locator("#inc-cutoff")).toHaveValue(old);
  await click("Run report");
  await expect(page.locator("#inc-results")).toContainText("No matching entries");
});
