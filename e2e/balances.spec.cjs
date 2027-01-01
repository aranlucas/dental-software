"use strict";
const { test, expect } = require("./practice.cjs");
async function seed(api) {
  const roster = {
    source: "Example practice",
    rows: [
      { external_id: "001", name: "Marley Gardner", dob: "1986-06-12" },
      { external_id: "002", name: "Sunny Gardner", dob: "2014-01-13", guarantor_id: "001" },
    ],
  };
  const scan = await api("migration/scan", roster);
  const plan = {
    ...roster,
    digest: scan.digest,
    decisions: roster.rows.map(() => ({ action: "create" })),
  };
  const { digest } = await api("migration/preview", plan);
  const batch = await api("migration/apply", {
    plan,
    digest,
    confirm: true,
    request_id: "opening-e2e-roster-import-01",
  });
  return batch.items[0].patient_id;
}
test("reconcile an aged opening, review a linked correction and see the same balance on the chart", async ({
  page,
  practice,
}) => {
  const { api, click, fill, save, modal, shot } = practice;
  const id = await seed(api);
  await click("Patients");
  await page.evaluate(async () => load());
  await click("Manage");
  await click("Opening balances");
  const today = await page.locator("#balance-date").inputValue();
  const old = await page.evaluate(() => dayOffset(localDate(), -110));
  const content = `external_id,line_id,aging_date,amount\n001,F1,${old},175.00\n002,F2,${today},-10.00`;
  await page
    .locator("#balance-file")
    .setInputFiles({ name: "opening.csv", mimeType: "text/csv", buffer: Buffer.from(content) });
  await fill("Prior system net total ($)", "155");
  await click("Review balances");
  await expect(page.locator("#notice")).toContainText("Check against the previous system");
  await fill("Prior system net total ($)", "165");
  await click("Review balances");
  await expect(modal).toContainText("Marley Gardner");
  await expect(modal).toContainText("$165.00");
  expect((await api("state")).ledger).toHaveLength(0);
  await shot("opening-review");
  await modal.getByRole("checkbox").check();
  await save("Post opening balances");
  await page
    .locator(".migration details")
    .filter({ hasText: "2 entries" })
    .locator("summary")
    .click();
  const item = page.getByRole("row").filter({ hasText: "Marley Gardner" });
  await item.getByRole("button", { name: "Correct", exact: true }).click();
  await fill("Correct opening ($)", "130.00");
  await fill("Reason for correction", "Corrected legacy export");
  await click("Review correction");
  await expect(modal).toContainText("$45.00");
  await modal.getByRole("checkbox").check();
  await save("Post adjustment");
  const acct = await api(`patients/${id}/account`);
  expect(acct.balance_cents).toBe(13000);
  expect(acct.net_aging.days_91_plus_cents).toBe(13000);
  expect(acct.ledger.map((l) => l.amount_cents)).toEqual([17500, -4500]);
  await page
    .locator(".migration details")
    .filter({ hasText: "2 entries" })
    .locator("summary")
    .click();
  await item.getByRole("button", { name: "Account", exact: true }).click();
  await expect(page.locator("#content")).toContainText("$130.00");
  await expect(page.locator("#content")).toContainText("Opening adjustment");
});
