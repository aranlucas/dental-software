"use strict";
const { test, expect } = require("./practice.cjs");
test("suggest a handout after treatment, sign, print and record a patient receipt", async ({
  page,
  practice,
}) => {
  const { click, fill, button, modal, api, shot, save } = practice;
  await click("Manage");
  await click("Instruction templates");
  await click("New template");
  await fill("Handout title", "After your visit");
  await fill("Patient instructions", "Please call the office to schedule your next visit.");
  await fill("Procedure codes (optional)", "demo-exam, Demo-Review");
  await modal.getByRole("checkbox").check();
  await save("Publish template");
  await expect(page.locator(".ac-library")).toContainText("DEMO-EXAM");
  await api("procedures/3/complete", {});
  await page.evaluate(() => load());
  await click("Inbox");
  await click("Aftercare review");
  await expect(page.locator(".ac-page")).toContainText("After your visit");
  await click("Open chart");
  await click("Review & sign");
  await expect(modal.getByLabel(/#3 · DEMO-EXAM/)).toBeChecked();
  await expect(
    modal.getByRole("textbox", { name: "Patient instructions", exact: true }),
  ).toHaveValue(/Please call/);
  await modal
    .getByRole("textbox", { name: "Patient instructions", exact: true })
    .fill("Thank you for visiting, Alex.\nPlease call the office about <your next visit>.");
  const today = await modal.locator('[name="day"]').inputValue();
  await fill("Staff follow-up (optional)", today);
  await modal.getByLabel(/I reviewed the completed care/).check();
  await save("Sign instructions");
  await expect(button("Review & sign")).toHaveCount(0);
  await click("Print handout");
  const sheet = page.locator("#work-paper .ac-paper");
  await expect(sheet).toContainText("Alex Rivera");
  await expect(sheet).toContainText("<your next visit>");
  await expect(sheet).not.toContainText("Staff follow-up");
  await expect(sheet).not.toContainText("DEMO-EXAM");
  await shot("aftercare-print");
  await click("Close preview");
  await click("Record follow-up");
  await fill("Outcome", "Confidential office log");
  await modal.getByRole("checkbox").check();
  await save("Record follow-up");
  await page.locator(".ac-letter summary").click();
  await expect(page.locator(".ac-letter")).toContainText("Confidential office log");
  await shot("aftercare-chart");
  await click("Share by pass");
  await expect(modal.getByLabel(/After your visit/)).toBeChecked();
  await click("Issue one-time pass");
  const pass = await page.getByLabel("Patient pass", { exact: true }).inputValue();
  await click("Sign out & open kiosk");
  await page.setViewportSize({ width: 390, height: 844 });
  await fill("Patient pass", pass);
  await click("Open my portal");
  const entry = page.locator(".patient-sheet");
  await expect(entry).toContainText("<your next visit>");
  await expect(page.locator("body")).not.toContainText("Confidential office log");
  await click("Confirm receipt");
  await page.getByLabel(/I received these instructions/).check();
  await click("Record receipt");
  await expect(entry).toContainText("Receipt confirmed");
  await entry.scrollIntoViewIfNeeded();
  await shot("aftercare-mobile");
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
  await click("Refresh");
  await expect(button("Confirm receipt")).toHaveCount(0);
});
test("correct a signed patient copy and withdraw only the newest version", async ({
  page,
  practice,
}) => {
  const { click, fill, modal, api, save } = practice;
  await api("procedures/3/complete", {});
  await page.evaluate(() => load());
  await click("Chart");
  await click("Patient instructions");
  await click("Write instructions");
  await fill("Handout title", "Visit summary");
  await fill("Patient instructions", "First text");
  await modal.getByLabel(/I reviewed the completed/).check();
  await save("Sign instructions");
  await click("Correct");
  await fill("Reason for correction", "Corrected time");
  await modal
    .getByRole("textbox", { name: "Patient instructions", exact: true })
    .fill("Updated text");
  await modal.getByLabel(/I reviewed the completed/).check();
  await save("Sign instructions");
  await expect(page.locator(".ac-letter")).toHaveCount(2);
  await expect(page.locator(".ac-letter").last()).toContainText("superseded");
  await click("Record handoff");
  await fill("Handoff details", "Given at checkout");
  await modal.getByRole("checkbox").check();
  await save("Record handoff");
  await click("Withdraw");
  await fill("Withdrawal reason", "Practice review");
  await modal.getByRole("checkbox").check();
  await save("Withdraw instructions");
  const s = await api("state");
  expect(s.aftercare_letters.map((l) => [l.body, l.status])).toEqual([
    ["First text", "superseded"],
    ["Updated text", "withdrawn"],
  ]);
  expect(s.ledger).toHaveLength(1);
});
