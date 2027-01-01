"use strict";
const { test, expect } = require("./practice.cjs");
async function message(practice) {
  const { click, modal, save } = practice;
  await click("New rule");
  await modal.getByLabel("Internal rule name").fill("Private family rule");
  await modal.getByLabel("Oldest open balance").selectOption("current");
  await modal
    .getByLabel("Reminder on statement")
    .fill("Please review {amount} by {due_date}. <sample>");
  await modal.getByLabel("Appearance").selectOption("strong");
  await expect(modal.locator("#stm-example")).toContainText("Please review $75.00");
  await modal.getByRole("checkbox", { name: /I reviewed/ }).check();
  await save("Publish rule");
}
test("opt in a household, preview the current priority rule and print only the reviewed patient wording", async ({
  page,
  practice,
}) => {
  const { api, button, click, save, modal, shot } = practice;
  await api("ledger", {
    kind: "charge",
    patient_id: 1,
    description: "Internal claim note",
    amount_cents: 6700,
  });
  await page.evaluate(() => load());
  await click("Finance");
  await click("Statement messages");
  await message(practice);
  const card = page.locator(".stm-card");
  await expect(card).toContainText("Private family rule");
  await expect(card).not.toContainText("Alex Rivera");
  await click("Billing cycles");
  const family = page.locator(".bcy-family").filter({ hasText: "Alex Rivera" });
  await button("Set up billing", family).click();
  const optIn = modal.getByLabel("Add one matching practice reminder");
  await expect(optIn).not.toBeChecked();
  await optIn.check();
  await modal.getByLabel("Message on statement").fill("Questions welcome.");
  await modal.getByRole("checkbox", { name: /I reviewed the recipient/ }).check();
  await save("Save billing preferences");
  await family.locator("summary").first().click();
  await expect(family.locator(".stm-selected")).toContainText("Please review $67.00");
  await click("Statement messages");
  await card.locator("summary").filter({ hasText: "ready to review" }).click();
  await expect(card).toContainText("Alex Rivera");
  await shot("stm-board");
  await click("Billing cycles");
  await click("Prepare families");
  await click("Select first 50");
  await click("Review copies");
  const review = modal.locator("#fbs-review");
  await expect(review).toContainText("Please review $67.00");
  await expect(review).not.toContainText("Private family rule");
  await modal.getByLabel("I verified each recipient, family, statement and amount due.").check();
  await save("Save family statements");
  await click("Preview for print");
  const paper = page.locator("#work-paper");
  await expect(paper.locator(".stm-bold")).toContainText("Please review $67.00");
  await expect(paper).toContainText("Questions welcome.");
  await expect(paper).toContainText("<sample>");
  await expect(paper.locator("sample")).toHaveCount(0);
  await expect(paper).not.toContainText("Private family rule");
  await shot("stm-paper");
});
test("message revisions preserve retired wording and reject priority collisions", async ({
  page,
  practice,
}) => {
  const { click, save, modal, button, shot } = practice;
  await click("Finance");
  await click("Statement messages");
  await message(practice);
  await click("Duplicate");
  await modal.getByLabel("Internal rule name").fill("Another note");
  await modal.getByLabel("Priority (1 goes first)").fill("10");
  await modal.getByRole("checkbox", { name: /I reviewed/ }).check();
  await click("Publish rule");
  await expect(modal).toContainText("priority is in use");
  await modal.getByLabel("Priority (1 goes first)").fill("1");
  await save("Publish rule");
  const cards = page.locator(".stm-card");
  await expect(cards.first()).toContainText("Another note");
  await button("Retire", cards.first()).click();
  await modal.getByRole("checkbox", { name: /I reviewed/ }).check();
  await save("Retire rule");
  await page.locator(".stm-retired>summary").click();
  await click("Restore rule");
  await modal.getByLabel("Reminder on statement").fill("Revised wording");
  await modal.getByRole("checkbox", { name: /I reviewed/ }).check();
  await save("Publish rule");
  await expect(cards.first()).toContainText("Edition 3");
  await page.setViewportSize({ width: 390, height: 844 });
  await cards.first().locator("summary").last().click();
  await expect(cards.first()).toContainText("Please review {amount}");
  expect(
    await page.locator("#stm-work").evaluate((el) => el.scrollWidth <= el.clientWidth + 1),
  ).toBe(true);
  await shot("stm-small");
});
