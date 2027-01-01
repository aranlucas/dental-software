"use strict";
const { test, expect } = require("./practice.cjs");
async function create(page, practice) {
  const { api } = practice;
  const extra = await api("procedures", {
    patient_id: 1,
    code: "ADD",
    description: "Additional procedure",
    fee_cents: 24500,
  });
  const c = await api("care/cases", {
    patient_id: 1,
    name: "First choices",
    follow_up: await page.evaluate(() => localDate()),
    options: [
      {
        name: "Routine",
        notes: "Private call notes",
        insurance_cents: 3000,
        lines: [{ procedure_id: 3, phase: 1, fee_cents: 8500 }],
      },
      { name: "Other care", lines: [{ procedure_id: extra.id, phase: 1, fee_cents: 24500 }] },
    ],
  });
  await page.evaluate(() => load());
  return c;
}
async function ink(page) {
  const pad = page.locator(".case-ink canvas");
  await pad.scrollIntoViewIfNeeded();
  const box = await pad.boundingBox();
  const point = (x, y) =>
    page.mouse.move(box.x + box.width * x, box.y + box.height * y, { steps: 4 });
  await point(0.12, 0.66);
  await page.mouse.down();
  await point(0.3, 0.24);
  await point(0.45, 0.68);
  await point(0.51, 0.34);
  await point(0.64, 0.65);
  await point(0.82, 0.4);
  await page.mouse.up();
}
test("retain a guardian signature, clear the drawing and countersign the original choice without private notes", async ({
  page,
  practice,
}) => {
  const { api, button, click, modal, save, fill, shot } = practice;
  await create(page, practice);
  await click("Treatment");
  await click("Cases");
  await button("Accept option").first().click();
  await fill("Patient or representative name", "Fictional adult");
  await modal.getByLabel("Signature method").selectOption("drawn");
  await modal.getByLabel("Signing as").selectOption("guardian");
  await fill("Relationship to patient", "Demo guardian");
  await modal.getByRole("checkbox").check();
  await ink(page);
  await click("Clear drawing");
  await click("Accept treatment");
  await expect(modal.locator("#form-error")).toContainText("Finish the signature");
  await ink(page);
  await expect(modal.locator("#form-error")).toBeEmpty();
  await shot("case-drawing");
  await save("Accept treatment");
  await expect(page.locator(".decision-entry")).toContainText("Drawn signature");
  await click("Review decision");
  await expect(modal.locator(".ci-mark")).toBeVisible();
  await expect(modal).toContainText("Demo guardian");
  await expect(modal).not.toContainText("Private call");
  await expect(modal).toContainText("$55.00");
  await shot("case-review");
  await fill("Your staff display name", "Practice Admin");
  await modal.getByRole("checkbox").check();
  await save("Countersign decision");
  await expect(page.locator(".decision-entry")).toContainText("Countersigned by Practice Admin");
  await expect(page.locator("#fields .ci-mark")).toHaveCount(0);
  await click("Print case");
  const sheet = page.locator("#work-paper");
  await expect(sheet).toContainText("Practice review by Practice Admin");
  await expect(sheet.locator(".ci-mark")).toHaveCount(0);
  await sheet.getByLabel("Signature", { exact: true }).check();
  await expect(sheet.locator(".ci-mark")).toBeVisible();
  await sheet.locator(".ci-mark").scrollIntoViewIfNeeded();
  await shot("case-proof");
  await sheet.locator("#tp-choice").selectOption("1");
  await expect(sheet.locator(".ci-mark")).toHaveCount(0);
  await click("Close preview");
  const s = await api("state");
  expect(s.treatment_decisions).toHaveLength(1);
  expect(s.treatment_decisions[0].signature).toBeUndefined();
  expect(s.ledger).toHaveLength(0);
});
test("share a personal decision receipt alone and keep the other costs out of the kiosk", async ({
  page,
  practice,
  practiceURL,
}) => {
  const { api, click, modal, fill, shot } = practice;
  const c = await create(page, practice);
  await api(`care/cases/${c.id}/decision`, {
    patient_id: 1,
    revision: 1,
    status: "accepted",
    option_index: 0,
    attest: true,
    signer: "Alex Rivera",
    signature: { signature_method: "typed", signer_role: "patient", strokes: [] },
  });
  await page.evaluate(() => load());
  await click("Inbox");
  await click("Patient portal");
  await click("Create patient pass");
  await modal.getByLabel("Personal decision receipt (optional)").selectOption({ index: 1 });
  await click("Issue one-time pass");
  const pass = await page.getByLabel("Patient pass", { exact: true }).inputValue();
  await click("Sign out & open kiosk");
  await expect(page).toHaveURL(practiceURL + "/portal.html");
  await page.setViewportSize({ width: 390, height: 844 });
  await fill("Patient pass", pass);
  await click("Open my portal");
  const receipt = page.locator(".decision-copy");
  await expect(receipt).toContainText("Estimated patient share $55.00");
  await expect(receipt).toContainText("Routine");
  await expect(page.locator("#app")).not.toContainText(
    /245.00|Other care|Private call|Select this option|Current balance/,
  );
  await receipt.scrollIntoViewIfNeeded();
  await shot("case-receipt");
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
});
