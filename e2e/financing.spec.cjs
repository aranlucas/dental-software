"use strict";
const { test, expect } = require("./practice.cjs");
const fs = require("node:fs/promises");
test("compare terms on posted charges, refresh after edits and release patient-only schedules", async ({
  page,
  practice,
}) => {
  const { api, button, click, modal, save, fill, shot } = practice;
  await api("ledger", {
    patient_id: 1,
    kind: "charge",
    amount_cents: 120000,
    description: "Desk only · lab note",
  });
  await click("Account");
  await click("Financing");
  await click("Compare terms");
  await expect(modal).toContainText("Selected principal · $1,200.00");
  await fill("Option 1 name", "Monthly over one year");
  await fill("Option 1 annual rate (%)", "12");
  await fill("Option 1 down payment ($)", "200");
  await fill("Option 1 installments", "12");
  await fill("Option 2 name", "Shorter term");
  await modal.getByLabel("Option 2 set by").selectOption("amount");
  await modal.getByLabel("Option 2 frequency").selectOption("biweekly");
  await fill("Option 2 payment ($)", "200");
  await modal.getByLabel("Options to compare").selectOption("3");
  await fill("Option 3 name", "Quarterly");
  await modal.getByLabel("Option 3 frequency").selectOption("quarterly");
  await fill("Option 3 installments", "4");
  await click("Preview options");
  const view = modal.locator("#fn-result");
  await expect(view).toContainText("$1,266.19");
  await expect(view).toContainText("Every two weeks · 6 installments");
  await expect(view).toContainText("Quarterly · 4 installments");
  await view.getByText("Installment schedule").first().click();
  await expect(view.locator("tbody").first().locator("tr")).toHaveCount(12);
  await fill("Offer title", "Reviewed options");
  await expect(view).toBeEmpty();
  await click("Preview options");
  await expect(view).toContainText("Reviewed options");
  await shot("finance-preview");
  await view.getByRole("checkbox").check();
  await save("Save offer");
  await expect(page.locator(".fn-page")).toContainText("Reviewed options");
  await click("Print comparison");
  const paper = page.locator("#work-paper");
  await expect(paper).toContainText("Alex Rivera");
  await expect(paper).not.toContainText("Desk only");
  await expect(paper).not.toContainText("Jamie Chen");
  await expect(paper.locator(".fn-paper")).toHaveCount(4);
  await page.emulateMedia({ media: "print" });
  const pdf = await page.pdf({
    format: "Letter",
    margin: { top: "12mm", bottom: "12mm", left: "12mm", right: "12mm" },
  });
  if (process.env.ENAMEL_EVIDENCE)
    await fs.writeFile(
      require("node:path").join(process.env.ENAMEL_EVIDENCE, "payment-options.pdf"),
      pdf,
    );
  expect(pdf.toString("latin1").match(/\/Type\s*\/Page\b/g)).toHaveLength(4);
  await page.emulateMedia({ media: "screen" });
  await click("Close preview");
  await api("ledger", {
    patient_id: 1,
    kind: "payment",
    description: "New payment",
    amount_cents: -10000,
  });
  await click("Print comparison");
  await expect(page.locator("#notice")).toContainText("Prepare a fresh offer");
  await expect(paper).not.toBeVisible();
  await page.setViewportSize({ width: 390, height: 840 });
  await click("Revise as new");
  await expect(modal).toContainText("$1,100.00 available");
  await expect(modal.getByLabel("Option 2 payment ($)")).toHaveValue("200.00");
  await expect(modal.getByLabel("Option 3 name")).toHaveValue("Quarterly");
  await shot("finance-mobile");
  expect(await modal.evaluate((e) => e.scrollWidth <= e.clientWidth + 1)).toBe(true);
  await page.keyboard.press("Escape");
  await click("Withdraw offer");
  await fill("Reason for withdrawal", "Fresh payment");
  await modal.getByRole("checkbox").check();
  await save("Withdraw offer");
  await expect(page.locator(".fn-history")).toContainText("withdrawn");
  await expect(button("Print comparison")).toHaveCount(0);
  const state = await api("state");
  expect(state.ledger).toHaveLength(2);
  expect(state.payment_plans).toHaveLength(0);
});
