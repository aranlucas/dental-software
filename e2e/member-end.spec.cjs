"use strict";
const { test, expect } = require("./practice.cjs");
const { enroll } = require("./membership.cjs");
test("end a dependent’s benefits without rewriting household billing, then inspect the dated copy", async ({
  page,
  practice,
}) => {
  const { click, modal, fill, api, save, shot } = practice;
  await enroll(practice, page, true);
  await click("Benefits · Jamie Chen");
  await click("End benefits");
  const impact = modal.locator("#member-end-impact");
  await expect(impact).toContainText("Jamie Chen · #4");
  await expect(impact).toContainText("without crediting the fee");
  await modal.getByRole("combobox", { name: "Action", exact: true }).selectOption("household");
  await expect(impact).toContainText("Alex Rivera · #1");
  await modal.getByRole("combobox", { name: "Action", exact: true }).selectOption("member");
  await expect(impact).not.toContainText("Alex Rivera · #1");
  await fill("Reason for ending", "Private end request");
  await modal.getByRole("checkbox").check();
  await shot("end-membership");
  await save("Confirm end");
  await expect(page.locator(".mbt-card")).toContainText("original fee retained");
  await click("Agreement history");
  await click("Print agreement");
  const doc = page.locator("#work-paper");
  await expect(doc).toContainText("Ended ");
  await expect(doc).not.toContainText("Private end request");
  await click("Close preview");
  await click("Benefits · Alex Rivera");
  await expect(page.locator(".mbt-card")).toContainText("Current");
  const state = await api("state");
  expect(state.ledger).toHaveLength(1);
  expect(state.payment_plans[0].status).toBe("active");
});
test("void an unused fee and leave an auditable offset with the original schedule closed", async ({
  page,
  practice,
}) => {
  const { click, modal, api, fill, save } = practice;
  await enroll(practice, page);
  await click("Member benefits");
  await click("End benefits");
  await modal.getByRole("combobox", { name: "Action", exact: true }).selectOption("void");
  await expect(modal).toContainText("Post $150.00 in credit");
  await fill("Reason for ending", "Duplicate signup review");
  await modal.getByRole("checkbox").check();
  await save("Confirm end");
  await expect(page.locator(".mbt-card")).toContainText("Offset in full");
  await expect(page.locator(".mbt-card")).toContainText("Voided");
  await click("Agreement history");
  await click("Print agreement");
  await expect(page.locator("#work-paper")).toContainText("original fee was offset in full");
  const state = await api("state");
  expect(state.ledger.map((l) => l.amount_cents)).toEqual([15000, -15000]);
  expect(state.payment_plans[0].status).toBe("closed");
});
