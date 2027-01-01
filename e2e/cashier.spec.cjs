"use strict";
const { test, expect } = require("./practice.cjs");
test("review a household receipt, transfer an excess credit, hold, release and print statements", async ({
  page,
  practice,
}) => {
  const { api, save, fill, click, modal, shot } = practice;
  const member = await api("patients", { name: "Morgan Rivera", guarantor_id: 1 });
  await api("procedures/3/complete", {});
  await api("ledger", {
    kind: "charge",
    patient_id: member.id,
    amount_cents: 4000,
    description: "Fictional service",
  });
  await page.evaluate(() => load());
  await click("Finance");
  await click("Record payment");
  await fill("Payment total ($)", "105");
  await fill("Alex Rivera payment ($)", "95");
  await fill("Morgan Rivera payment ($)", "10");
  await expect(page.getByText("Split matches payment")).toBeVisible();
  await click("Review payment");
  await expect(page.getByText("$10.00 retained as unapplied credit.")).toBeVisible();
  await shot("family-preview");
  await click("Confirm payment");
  await modal.getByRole("checkbox").check();
  await save("Post payment");
  const s = await api("state");
  expect(s.ledger.map((i) => i.amount_cents)).toEqual([8500, 4000, -9500, -1000]);
  const receipt = s.family_receipts[0];
  await click(`Receipt #${receipt.id}`);
  const paper = page.locator("#work-paper");
  await expect(paper).toContainText("Morgan Rivera");
  await expect(paper).toContainText("Alex Rivera");
  await click("Close preview");
  await click("Move credit");
  await fill("Transfer amount ($)", "10");
  await fill("Reason for transfer", "Apply overpayment to this household.");
  await modal.getByRole("checkbox").check();
  await save("Transfer credit");
  expect((await api("patients/1/account")).balance_cents).toBe(0);
  expect((await api(`patients/${member.id}/account`)).balance_cents).toBe(2000);
  await click("Collections");
  await click("Follow up");
  await modal.getByRole("combobox", { name: "Outcome" }).selectOption("hold");
  await fill("Billing note", "Review with guarantor");
  await save("Save follow-up");
  await click("Statements");
  await expect(page.getByText(/No eligible accounts/)).toBeVisible();
  await click("Collections");
  await click("Follow up");
  await modal.getByRole("combobox", { name: "Outcome" }).selectOption("released");
  await fill("Billing note", "Guarantor confirmed.");
  await save("Save follow-up");
  await api("ledger", {
    kind: "charge",
    patient_id: 1,
    amount_cents: 1000,
    description: "Additional exam",
  });
  await page.evaluate(() => load());
  await click("Statements");
  await click("Select eligible");
  await expect(page.locator("#cash-count")).toHaveText("2 selected · $30.00");
  await click("Prepare statements");
  await fill("Run reference", "Run-101");
  await modal.getByRole("checkbox").check();
  await save("Save statements");
  await page.getByText(/Run-101 ·/).click();
  await click("Print preview");
  await expect(paper.locator("article")).toHaveCount(2);
  await expect(paper.locator("article").first()).toContainText("Morgan Rivera");
  await expect(paper.locator("article").last()).not.toContainText("Fictional service");
  await expect(paper.locator("article").last()).toContainText("Additional exam");
  await shot("statements");
  await page.emulateMedia({ media: "print" });
  await expect(page.locator("aside")).not.toBeVisible();
  await expect(paper).toBeVisible();
  const pdf = await page.pdf({
    format: "Letter",
    margin: { top: "16mm", bottom: "16mm", left: "14mm", right: "14mm" },
  });
  expect(pdf.toString("binary").match(/\/Type\s*\/Page\b/g)).toHaveLength(2);
  await page.emulateMedia({ media: "screen" });
  await click("Close preview");
  await click("Record delivery");
  await fill("Delivery details", "Printed for fictional walkthrough");
  await save("Save status");
  expect((await api("state")).statement_runs[0].status).toEqual("printed");
});
