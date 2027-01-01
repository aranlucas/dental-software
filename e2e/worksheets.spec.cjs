"use strict";
const { test, expect } = require("./practice.cjs");
const fs = require("node:fs/promises");
test("download a name-free worksheet, review mismatches and post a paid and a declined row together", async ({
  page,
  practice,
}) => {
  const { api, click, button, modal, shot, save } = practice;
  const { today } = await api("financing/available/1");
  for (const pid of [1, 4]) {
    const debit = await api("ledger", {
      patient_id: pid,
      kind: "charge",
      description: "Private reason",
      amount_cents: 25000,
    });
    const plan = await api("payment-plans/create", {
      patient_id: pid,
      title: "Installment",
      charge_ids: [debit.id],
      frequency: "monthly",
      first_due_date: today,
      installment_count: 2,
    });
    const entry = (await api("installments/list")).rows.find((r) => r.plan_id === plan.id);
    await api("installments/mandate", {
      patient_id: pid,
      plan_id: entry.plan_id,
      digest: entry.digest,
      action: "enroll",
      method: "eft",
      through: today,
      reference: `DEMO-AUTH-${pid}`,
      limit_cents: 30000,
      request_id: `training-agreement-${pid}`,
      confirm: true,
    });
  }
  await page.evaluate(() => load());
  await click("Finance");
  await click("Payment worksheets");
  const view = page.locator("#op-files"),
    result = view.locator("#ops-result");
  await expect(button("Download worksheet (0)")).toBeDisabled();
  await click("Select first 50");
  const [file] = await Promise.all([
    page.waitForEvent("download"),
    click("Download worksheet (2)"),
  ]);
  const csv = await fs.readFile(await file.path(), "utf8");
  expect(csv).not.toMatch(/Rivera|Alex|Jamie|Chen|AUTH-|Private/);
  const [header, a, b] = csv.trim().split("\r\n");
  const asPaid = a.replace(/,"","","",""$/, `,"${today}","paid","","PAY-ONE"`);
  const asDeclined = b.replace(/,"","","",""$/, `,"${today}","declined","declined","PAY-TWO"`);
  const upload = async (text) => {
    await view
      .getByLabel("Completed worksheet")
      .setInputFiles({ name: "demo.csv", mimeType: "text/csv", buffer: Buffer.from(text) });
    await expect(result).toBeEmpty();
    await click("Review worksheet");
  };
  await upload([header, asPaid, asDeclined.replace("PAY-TWO", "PAY-ONE")].join("\n"));
  await expect(result).toContainText("more than once");
  await expect(button("Save batch")).toHaveCount(0);
  await upload([header, asPaid, asDeclined].join("\n"));
  await expect(result).toContainText("Alex Rivera");
  await expect(result).toContainText("Jamie Chen");
  await expect(result).toContainText("$125.00");
  await expect(result).not.toContainText("Private reason");
  await shot("outside-worksheet");
  await click("Save batch");
  await expect(modal).toContainText("$125.00");
  await modal.getByRole("checkbox").check();
  await save("Post reviewed results");
  const summary = view.locator("summary").filter({ hasText: "Batch #" });
  await expect(summary).toContainText("1 paid · 1 declined");
  await summary.click();
  await expect(view.getByText(/Receipt #/)).toBeVisible();
  const state = await api("state");
  expect(state.family_receipts).toHaveLength(1);
  expect(state.installment_batches).toHaveLength(1);
  expect(state.ledger).toHaveLength(3);
  await page.setViewportSize({ width: 390, height: 840 });
  await shot("outside-sheet-mobile");
  expect(await view.evaluate((e) => e.scrollWidth <= e.clientWidth + 1)).toBe(true);
});
