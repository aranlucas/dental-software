"use strict";
const { test, expect } = require("./practice.cjs");
async function seed(page, practice) {
  const { api } = practice;
  const post = (pid, n, p) =>
    api("ledger", {
      patient_id: pid,
      amount_cents: n,
      kind: n < 0 ? "payment" : "charge",
      provider: p,
      description: "Confidential receipt note",
      ...(n < 0 ? { payment_method: "cash" } : {}),
    });
  const a = await post(1, 3000, "Dr Garcia");
  const b = await post(1, 4500, "Dr Hall");
  await post(1, -5000, "Dr Hall");
  await post(4, -4500, "Dr Hall");
  await post(4, 2700, "Dr Young");
  await post(7, -1900, "Dr Young");
  await page.evaluate(() => load());
  return { a, b };
}
test("review suggestions for multiple accounts, confirm provider priority and print the original allocation", async ({
  page,
  practice,
}) => {
  const { click, api, shot, save, modal } = practice;
  const { a, b } = await seed(page, practice);
  const before = await api("state");
  await click("Reports");
  await click("Income allocation");
  await click("Apply credits");
  const panel = page.locator("#cm-list");
  await expect(panel).toContainText("Jamie Chen");
  await expect(panel).toContainText("No open charges");
  await page.locator("#cm-mode").selectOption("provider");
  await click("Select eligible on page");
  await expect(practice.button("Review 2 · $77.00")).toBeVisible();
  await page.locator("#cm-search").fill("Alex");
  await expect(panel).not.toContainText("Jamie Chen");
  await expect(practice.button("Review 0 · $0.00")).toBeDisabled();
  await page.locator("#cm-search").clear();
  await click("Select eligible on page");
  await shot("credits-board");
  await click("Review 2 · $77.00");
  await expect(modal).toContainText("Match provider first");
  const first = modal.locator("tbody tr").first();
  await expect(first).toContainText(`#${b.id} · Charge`);
  await expect(first).toContainText("$45.00");
  await expect(modal.locator("tbody tr").nth(1)).toContainText(`#${a.id} · Charge`);
  await expect(modal).not.toContainText("Confidential receipt note");
  await modal.getByRole("checkbox").check();
  await shot("credits-bulk");
  await save("Apply credits");
  await expect(panel).not.toContainText("Alex Rivera");
  const after = await api("state");
  expect(after.ledger).toEqual(before.ledger);
  expect(after.allocations).toHaveLength(3);
  await click("Allocation history");
  const paper = page.locator("#work-paper");
  await expect(paper).toContainText("Practice Admin");
  await click(`Review #${after.credit_allocation_runs[0].id}`);
  await expect(paper).toContainText("Dr Garcia");
  await expect(paper).toContainText("Dr Young");
  await expect(paper).not.toContainText("Invalid Date");
  await expect(paper).not.toContainText("Confidential receipt note");
  await click("Close preview");
  await click("Income report");
  await expect(page.locator("#inc-results")).toContainText("$77.00");
});
test("split a credit on the selected chart and require a fresh review after every amount edit", async ({
  page,
  practice,
}) => {
  const { click, api, shot, save, modal } = practice;
  const { a, b } = await seed(page, practice);
  await click("Account");
  await click("Payment credits");
  const area = page.locator("#credit-manager");
  await expect(area).toContainText("Alex Rivera");
  await expect(area).not.toContainText("Jamie Chen");
  await page.setViewportSize({ width: 390, height: 844 });
  await shot("credits-mobile");
  expect(await page.evaluate(() => document.body.scrollWidth <= innerWidth + 1)).toBe(true);
  await click("Choose charges");
  await modal.getByLabel(`Apply to #${a.id}`).fill("11.10");
  const other = modal.getByLabel(`Apply to #${b.id}`);
  await other.fill("40");
  await click("Preview split");
  await expect(page.locator("#cm-preview")).not.toBeEmpty();
  await expect(modal.getByRole("checkbox")).toBeDisabled();
  await other.fill("20");
  await click("Preview split");
  await expect(page.locator("#cm-preview")).toContainText("$31.10");
  await modal.getByRole("checkbox").check();
  await other.fill("21");
  await expect(modal.getByRole("checkbox")).toBeDisabled();
  await expect(modal.getByRole("checkbox")).not.toBeChecked();
  await expect(page.locator("#cm-preview")).toBeEmpty();
  await click("Preview split");
  await expect(page.locator("#cm-preview")).toContainText("$32.10");
  await modal.getByRole("checkbox").check();
  await expect(modal.locator(".cm-proof tr").last()).toBeInViewport();
  expect(
    await modal
      .locator(".cm-proof .table-wrap")
      .evaluate((el) => el.scrollWidth <= el.clientWidth + 1),
  ).toBe(true);
  await shot("credits-m-split");
  await save("Apply credit");
  await expect(area).toContainText("$17.90");
  expect((await api("state")).allocations.map((x) => x.amount_cents)).toEqual([1110, 2100]);
});
