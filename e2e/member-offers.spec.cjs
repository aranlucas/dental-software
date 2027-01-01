"use strict";
const { test, expect } = require("./practice.cjs");
const { prepare } = require("./membership.cjs");
test("a member sees their offer, all payments and their decision with no internal account details", async ({
  page,
  practice,
  practiceURL,
}) => {
  const { click, modal, api, button, shot } = practice;
  await prepare(practice, page);
  await click("Open patient portal");
  await click("Create patient pass");
  const input = modal.getByLabel("Membership offer (optional)");
  await expect(input).toHaveValue("");
  await input.selectOption({ index: 1 });
  await click("Issue one-time pass");
  const pass = await page.getByLabel("Patient pass", { exact: true }).inputValue();
  await click("Done");
  await click("Account");
  await click("Membership offers");
  const other = await page.context().newPage(),
    errors = [];
  other.on("pageerror", (e) => errors.push(e.message));
  try {
    await other.setViewportSize({ width: 390, height: 844 });
    await other.goto(practiceURL + "/portal.html");
    await other.getByLabel("Patient pass").fill(pass);
    await button("Open my portal", other).click();
    const card = other.locator("#my-membership");
    await expect(card).toContainText("Parkway care");
    await expect(card).toContainText("up to 2 uses");
    await expect(card.locator("li")).toHaveCount(12);
    await expect(other.locator("#app")).not.toContainText(
      /Private setup note|Jamie Chen|Current balance|Practice Admin/,
    );
    expect(await card.evaluate((e) => e.scrollWidth <= e.clientWidth + 1)).toBe(true);
    await button("Review & accept", other).click();
    await other.getByLabel("Your full name").fill("Alex Rivera");
    await other.locator("#modal").getByRole("checkbox").check();
    await button("Sign membership", other).click();
    await expect(card).toContainText("Signed for review");
    await button("Refresh", page.locator("#mbo-page")).click();
    await expect(page.locator("#mbo-list")).toContainText("Signature received");
    await shot("membership-signed");
    await click("Print agreement");
    const doc = page.locator("#work-paper");
    await expect(doc).toContainText("Accepted");
    await expect(doc).toContainText("Alex Rivera");
    await expect(doc).not.toContainText("Private setup note");
    await click("Close preview");
    await click("Withdraw offer");
    await modal.getByLabel("Reason for withdrawal").fill("Patient changed plan");
    await modal.getByRole("checkbox").check();
    await practice.save("Withdraw offer");
    await button("Refresh", other).click();
    await expect(card).toHaveCount(0);
    const s = await api("state");
    expect(s.ledger).toHaveLength(0);
    expect(s.membership_decisions).toHaveLength(1);
    expect(errors).toEqual([]);
  } finally {
    await other.close();
  }
});
test("a household signs on paper and keeps internal references out of the agreement", async ({
  page,
  practice,
}) => {
  const { click, modal, save, fill, shot } = practice;
  await prepare(practice, page, true);
  await expect(page.locator("#mbo-page")).toContainText("Use a paper agreement");
  await expect(page.getByRole("button", { name: "Open patient portal" })).toHaveCount(0);
  await click("Print agreement");
  const doc = page.locator("#work-paper");
  await expect(doc).toContainText("Jamie Chen");
  await expect(doc).toContainText("Signature ___");
  await shot("membership-household");
  await click("Close preview");
  await click("Record decision");
  await modal.getByRole("combobox", { name: "Decision", exact: true }).selectOption("signed");
  await fill("Signer’s full name", "Alex Rivera");
  await fill("Signed form reference", "LOCAL-FORM");
  await modal.getByRole("checkbox").check();
  await save("Record decision");
  await click("Print agreement");
  await expect(doc).toContainText("Accepted");
  await expect(doc).not.toContainText("LOCAL-FORM");
  await expect(doc).toContainText("$255.00");
});
