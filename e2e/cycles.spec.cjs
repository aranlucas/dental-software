"use strict";
const { test, expect } = require("./practice.cjs");
async function setup(page, { api, click }) {
  await api("patients/4", { guarantor_id: 1 }, "PUT");
  await api("ledger", {
    patient_id: 4,
    amount_cents: 14350,
    kind: "charge",
    description: "Office comment",
  });
  await api("ledger", {
    patient_id: 1,
    amount_cents: -2900,
    kind: "payment",
    description: "Other private comment",
  });
  await page.evaluate(() => load());
  await click("Finance");
  await click("Billing cycles");
}
test("search family balances by dependent, set a reviewed monthly cycle and inspect the saved setup", async ({
  practice,
  page,
}) => {
  const { button, click, modal, save, api, shot } = practice;
  await setup(page, practice);
  const search = page.getByLabel("Find a family member"),
    cards = page.locator(".bcy-family");
  await search.fill("Jamie");
  await expect(cards).toHaveCount(1);
  await expect(cards).toContainText("Alex Rivera");
  await expect(cards).toContainText("$143.50");
  await expect(cards).toContainText("$29.00 separate credit");
  await click("Set up billing");
  await expect(modal).toContainText("Jamie Chen");
  await modal.getByLabel("Billing type").fill("Household monthly");
  await modal.getByLabel("Minimum balance").fill("10.00");
  await modal.getByLabel("Message on statement").fill("Questions welcome");
  await modal.getByRole("checkbox", { name: /I reviewed the recipient/ }).check();
  await save("Save billing preferences");
  await expect(cards).toContainText("Household monthly");
  await expect(cards).toContainText("Ready");
  await cards.locator("summary").first().click();
  await expect(cards).toContainText("Questions welcome");
  await expect(cards).toContainText("Jamie Chen");
  await expect(cards).not.toContainText("Office comment");
  await cards.scrollIntoViewIfNeeded();
  await shot("billing-families");
  await click("Print worklist");
  const paper = page.locator("#work-paper");
  await expect(paper).toContainText("Alex Rivera");
  await expect(paper).not.toContainText("Jamie Chen");
  await expect(paper).not.toContainText("Questions welcome");
  await click("Close preview");
  const [file] = await Promise.all([page.waitForEvent("download"), click("Export CSV")]);
  const text = await require("node:fs/promises").readFile(await file.path(), "utf8");
  expect(text).toContain("Household monthly");
  expect(text).not.toMatch(/Questions welcome|Jamie Chen|Other private/);
  await api("patients/4", { name: "Jamie C." }, "PUT");
  await click("Refresh");
  await expect(cards).toContainText("Confirm changed household or address");
  await page.setViewportSize({ width: 390, height: 844 });
  await expect(button("Edit billing")).toBeVisible();
  await cards.scrollIntoViewIfNeeded();
  await shot("billing-small");
  expect(
    await page.locator("#bcy-work").evaluate((el) => el.scrollWidth <= el.clientWidth + 1),
  ).toBe(true);
  expect((await api("state")).statements).toHaveLength(0);
});
test("flag incomplete mail setup and keep a draft when another staff member changes the household", async ({
  practice,
  page,
}) => {
  const { button, click, save, modal, api } = practice;
  await setup(page, practice);
  const first = page.locator(".bcy-family").filter({ hasText: "Alex Rivera" });
  await button("Set up billing", first).click();
  await modal.getByLabel("Statement method").selectOption("mail");
  await modal.getByRole("checkbox", { name: /I reviewed the recipient/ }).check();
  await save("Save billing preferences");
  await expect(first).toContainText("Incomplete mailing address");
  await button("Edit billing", first).click();
  await modal.getByLabel("Billing type").fill("Monthly test");
  await api("patients/1", { address: "123 Demo St" }, "PUT");
  await modal.getByRole("checkbox", { name: /I reviewed the recipient/ }).check();
  await click("Save billing preferences");
  await expect(modal.locator("#form-error")).toContainText(
    "family, address or preferences changed",
  );
  await expect(modal.getByLabel("Billing type")).toHaveValue("Monthly test");
  expect((await api("state")).billing_cycles).toHaveLength(1);
});
