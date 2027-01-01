"use strict";
const { test, expect } = require("./practice.cjs");
const fs = require("node:fs/promises");
async function prepare(page, p) {
  await p.api("procedures/3", { provider: "Dr. Morgan" }, "PUT");
  await p.api("procedures/3/complete", {});
  await page.evaluate(() => load());
  await p.click("Manage");
  await p.click("Pay profiles");
  await p.click("New pay profile");
  await p.fill("Share (%) · 1", "25");
  await p.click("Add tier");
  await p.fill("From ($) · 2", "50");
  await p.fill("Share (%) · 2", "40");
  await p.fill("Daily minimum ($)", "30");
  await p.fill("Version note", "Training agreement");
  await p.modal.getByRole("checkbox").check();
  await p.shot("comp-profile");
  await p.save("Save profile");
  await expect(page.locator(".pp-host")).toContainText("2 marginal tiers");
  await p.click("Provider pay report");
}
test("review pay with two marginal rates and a daily guarantee, approve it, check sources, then void the estimate", async ({
  page,
  practice,
}) => {
  const { click, save, shot, api, modal, fill } = practice;
  await prepare(page, practice);
  const before = await api("state");
  await click("New estimate");
  await click("Calculate estimate");
  const preview = page.locator("#pp-preview");
  await expect(preview).toContainText("$26.50");
  await expect(preview.locator(".pp-total")).toHaveText("$30.00");
  await modal.getByText("One-time pay adjustment").click();
  await fill("Amount ($)", "3.15");
  await expect(preview).toBeEmpty();
  await expect(modal.getByRole("checkbox")).toBeDisabled();
  await fill("Adjustment reason", "Training adjustment");
  await click("Calculate estimate");
  await expect(preview.locator(".pp-total")).toHaveText("$33.15");
  await modal.locator(".pp-lines summary").click();
  await expect(preview).toContainText("DEMO-EXAM");
  await expect(preview).not.toContainText("Alex Rivera");
  await modal.getByRole("checkbox").check();
  await shot("comp-review");
  await save("Save for approval");
  const run = (await api("state")).provider_pay_reviews[0];
  await expect(page.locator("#pp-board")).toContainText("$33.15");
  await shot("comp-board");
  const [dl] = await Promise.all([page.waitForEvent("download"), click("Export list")]);
  const listing = await fs.readFile(await dl.path(), "utf8");
  expect(listing).toContain("3315");
  const paper = page.locator("#work-paper");
  await click(`View #${run.id}`);
  await expect(paper).toContainText("Training adjustment");
  await shot("comp-statement");
  await expect(paper).not.toContainText("Alex Rivera");
  await click("Approve estimate");
  await fill("Decision note", "Checked source entries");
  await modal.getByRole("checkbox").check();
  await save("Approve estimate");
  await expect(page.locator("#pp-board")).toContainText("1 signed off");
  await click("Check changes");
  await expect(paper).toContainText("Source events match");
  await click("Original estimate");
  await expect(paper).toContainText("Checked source entries");
  const [file] = await Promise.all([page.waitForEvent("download"), click("Source CSV")]);
  const csv = await fs.readFile(await file.path(), "utf8");
  expect(csv).toContain("DEMO-EXAM");
  expect(csv).not.toContain("Alex Rivera");
  await click("Void estimate");
  await fill("Decision note", "Replace the reviewed period");
  await modal.getByRole("checkbox").check();
  await save("Void estimate");
  await expect(page.locator("#pp-board")).toContainText("Voided");
  expect((await api("state")).ledger).toEqual(before.ledger);
});
test("show a stale estimate after a new payment allocation and retain the previous terms", async ({
  page,
  practice,
}) => {
  const { api, click, save, shot, modal } = practice;
  await prepare(page, practice);
  await page.setViewportSize({ width: 390, height: 844 });
  await click("New estimate");
  await click("Calculate estimate");
  await expect(page.locator("#pp-preview")).toContainText("$30.00");
  await shot("comp-mobile");
  expect(await modal.evaluate((n) => n.scrollWidth <= n.clientWidth + 1)).toBe(true);
  await modal.getByRole("checkbox").check();
  await save("Save for approval");
  const s = await api("state");
  const pay = await api("ledger", {
    patient_id: 1,
    kind: "payment",
    description: "Fictional receipt",
    amount_cents: 5000,
  });
  await api("allocations/create", {
    patient_id: 1,
    credit_id: pay.id,
    charge_id: s.ledger[0].id,
    amount_cents: 1000,
  });
  await click("Check changes");
  const paper = page.locator("#work-paper");
  await expect(paper).toContainText("Source events changed");
  await expect(paper).toContainText("$10.00");
  await click("Close preview");
  await click("Manage pay profiles");
  await click("Revise");
  await practice.fill("Share (%) · 1", "24");
  await practice.fill("Version note", "Example update");
  await modal.getByRole("checkbox").check();
  await save("Save new version");
  await click("History");
  await expect(paper).toContainText("Example update");
  await expect(paper).toContainText("Training agreement");
});
