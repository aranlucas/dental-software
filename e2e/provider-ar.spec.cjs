"use strict";
const { test, expect } = require("./practice.cjs");
const fs = require("node:fs/promises");
async function setup(page, practice) {
  const { api, click } = practice;
  const day = await page.evaluate(() => localDate());
  const date = new Date(day + "T12:00:00Z");
  date.setUTCDate(date.getUTCDate() - 94);
  const old = date.toISOString().slice(0, 10);
  const post = (n, p, service_date = day) =>
    api("ledger", {
      amount_cents: n,
      provider: p,
      patient_id: 1,
      kind: n < 0 ? "payment" : "charge",
      description: "Private memo",
      service_date,
    });
  const charge = await post(5000, "Dr Other", old);
  const receipt = await post(-7000, "Desk", old);
  await api("procedures/3", { provider: "Dr Morgan" }, "PUT");
  await api("procedures/3/complete", {});
  const exam = (await api("state")).ledger.find((l) => l.procedure_id === 3);
  const use = await api("allocations/create", {
    patient_id: 1,
    credit_id: receipt.id,
    charge_id: exam.id,
    amount_cents: 6000,
  });
  await page.evaluate(() => load());
  await click("Reports");
  await click("Provider A/R");
  await expect(page.locator(".par-check")).toContainText("Ledger reconciled");
  return { day, old, charge, exam, receipt, use };
}
test("inspect provider receivables from opening to closing, drill into the applied payment and export the filtered entries", async ({
  page,
  practice,
}) => {
  const { click, shot, button } = practice;
  const { exam, receipt } = await setup(page, practice);
  const group = page.locator("#par-results");
  await expect(group).toContainText("$65.00");
  await expect(group).toContainText("70.6%");
  await expect(group).toContainText("Unapplied credits");
  await shot("par-overview");
  await click("Dr Morgan");
  await expect(group).not.toContainText("Dr Other");
  await expect(group.locator(".rcm-summary")).toContainText("$25.00");
  await click(`#${exam.id} · DEMO-EXAM`);
  const paper = page.locator("#work-paper");
  await expect(paper).toContainText("Applied");
  await expect(paper).toContainText(`Receipt #${receipt.id}`);
  await expect(paper).toContainText("-$60.00");
  await expect(paper).not.toContainText("Private memo");
  await shot("par-detail");
  await click("Close preview");
  await click("All groups · Dr Morgan");
  await click("Aging");
  await expect(group).toContainText("91+ days");
  await click("Limit report");
  await practice.modal.getByLabel("Dr Other", { exact: true }).check();
  await button("Apply filters", practice.modal).click();
  await expect(group).not.toContainText("Dr Morgan");
  await expect(group).not.toContainText("Unapplied credits");
  await expect(group).toContainText("$50.00");
  await expect(page.locator(".par-check")).toContainText("$65.00");
  await click("Print report");
  await expect(paper).toContainText("Dr Other");
  await expect(paper).not.toContainText("Dr Morgan");
  await click("Close preview");
  const [file] = await Promise.all([page.waitForEvent("download"), click("Export entries")]);
  const list = await fs.readFile(await file.path(), "utf8");
  expect(list).toContain("Dr Other");
  expect(list).not.toMatch(/Private memo|Dr Morgan/);
  await click("Clear filters");
  await expect(group).toContainText("Dr Morgan");
  await group.getByRole("button", { name: "Alex Rivera #1" }).first().click();
  await expect(page.locator("#patient-select")).toHaveValue("1");
  await expect(page.locator("#par-report")).toHaveCount(0);
});
test("use a historical cutoff with a net credit and switch dates and aging groups on a phone", async ({
  page,
  practice,
}) => {
  const { click, shot } = practice;
  const { old } = await setup(page, practice);
  await page.setViewportSize({ width: 390, height: 844 });
  const range = page.locator("#par-period");
  await range.getByLabel("From", { exact: true }).fill(old);
  await range.getByLabel("Through", { exact: true }).fill(old);
  await expect(page.locator("#par-results")).toHaveCount(0);
  await click("Run report");
  const result = page.locator("#par-results");
  await expect(result.locator(".rcm-summary")).toContainText("-$20.00");
  await expect(result).not.toContainText("Dr Morgan");
  await shot("par-mobile");
  expect(await page.evaluate(() => document.body.scrollWidth <= innerWidth + 1)).toBe(true);
  await range.getByRole("combobox", { name: "Period", exact: true }).selectOption("today");
  await click("Run report");
  await page
    .locator("#par-filters")
    .getByRole("combobox", { name: "Closing age", exact: true })
    .selectOption("3");
  await expect(result).not.toContainText("Dr Morgan");
  await expect(result).toContainText("Dr Other");
  await click("Aging");
  await result.locator(".panel").first().scrollIntoViewIfNeeded();
  await shot("par-mobile-aging");
  expect(await page.evaluate(() => document.body.scrollWidth <= innerWidth + 1)).toBe(true);
});
