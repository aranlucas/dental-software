"use strict";
const { test, expect } = require("./practice.cjs"),
  fs = require("node:fs/promises"),
  path = require("node:path");
async function eligible({ api, click }, page) {
  await api("patients/4", { guarantor_id: 1 }, "PUT");
  for (const [id, amount] of [
    [4, 12900],
    [1, -2500],
    [7, 5500],
  ]) {
    await api("ledger", {
      patient_id: id,
      kind: amount > 0 ? "charge" : "payment",
      description: "Keep comments internal",
      amount_cents: amount,
    });
  }
  const view = await api("cycles/board");
  for (const id of [1, 7]) {
    const { identity } = view.rows.find((r) => r.patient_id === id);
    await api("cycles/preferences", {
      patient_id: id,
      identity,
      last_id: null,
      confirm: true,
      request_id: `family-bills-test-${id}`,
      settings: {
        billing_type: "General",
        method: "hand",
        starts_on: view.as_of,
        minimum_cents: 1,
        interval_days: 21,
        due_days: 30,
        activity_days: 60,
        message: `Please contact the office. <demo-${id}>`,
      },
    });
  }
  await page.evaluate(() => load());
  await click("Finance");
  await click("Billing cycles");
  await click("Prepare families");
  await click("Select first 50");
  await click("Review copies");
  await expect(page.locator("#fbs-review")).toContainText("$184.00");
}
async function sign({ modal, save }) {
  await modal.getByLabel("I verified each recipient, family, statement and amount due.").check();
  await save("Save family statements");
}
test("prepare two independent household bills, print separated copies and record a single outside handoff", async ({
  practice,
  page,
}) => {
  const { click, api, modal, save, shot } = practice;
  await eligible(practice, page);
  const review = modal.locator("#fbs-review");
  await expect(review.locator("details")).toHaveCount(2);
  await expect(review).toContainText("Jamie Chen");
  await expect(review).not.toContainText("$25.00");
  await expect(review).not.toContainText("Keep comments internal");
  await modal.getByLabel("Activity period").selectOption("since_zero");
  await expect(review).toBeEmpty();
  await click("Review copies");
  await expect(review).toContainText("last had a zero balance");
  await sign(practice);
  const list = page.locator(".fbs-record");
  await expect(list).toHaveCount(2);
  await shot("household-bills");
  await click("Preview 2 copies");
  const paper = page.locator("#work-paper"),
    pages = paper.locator(".fbs-page");
  await expect(pages).toHaveCount(2);
  await expect(pages.first()).not.toContainText("Jamie Chen");
  await expect(pages.last()).toContainText("Jamie Chen");
  await expect(pages.last()).not.toContainText("Sam Taylor");
  await expect(pages.last()).toContainText("Please contact the office. <demo-1>");
  await expect(pages.last()).toContainText("Due ");
  await expect(paper).not.toContainText("Keep comments internal");
  await expect(paper.locator("demo-1")).toHaveCount(0);
  await shot("statement-paper");
  await page.emulateMedia({ media: "print" });
  const pdf = await page.pdf({
    format: "Letter",
    margin: { top: "12mm", bottom: "12mm", left: "12mm", right: "12mm" },
  });
  if (process.env.ENAMEL_EVIDENCE)
    await fs.writeFile(path.join(process.env.ENAMEL_EVIDENCE, "family-statements.pdf"), pdf);
  expect(pdf.length).toBeGreaterThan(5000);
  await page.emulateMedia({ media: "screen" });
  await click("Close preview");
  await page.getByLabel("Find a statement").fill("Jamie Chen");
  await expect(list).toHaveCount(1);
  await click("Record handling");
  await modal.getByLabel("Handling action").selectOption("delivered");
  await modal.getByLabel("Internal handoff note").fill("Given at the desk");
  await modal.getByRole("checkbox").check();
  await save("Record action");
  await expect(list.first()).toContainText("delivered");
  await expect(list.getByRole("button", { name: "Preview for print" })).toHaveCount(0);
  expect((await api("state")).family_statement_events).toHaveLength(1);
  await page.getByLabel("Find a statement").fill("");
  await expect(list).toHaveCount(2);
  await page.setViewportSize({ width: 390, height: 844 });
  await expect(list.first()).toContainText("Sam Taylor");
  expect(
    await page.locator("#fbs-work").evaluate((el) => el.scrollWidth <= el.clientWidth + 1),
  ).toBe(true);
  await click("Preview for print");
  await expect(paper).toContainText("Sam Taylor");
  await shot("statement-paper-mobile");
});
test("block printing and delivery after a late payment, withdraw only the affected copy and review its cycle", async ({
  practice,
  page,
}) => {
  const { api, modal, click, save } = practice;
  await eligible(practice, page);
  await sign(practice);
  await page.getByLabel("Find a statement").fill("Jamie");
  await click("Preview for print");
  await expect(page.locator("#work-paper")).toContainText("Jamie Chen");
  await page.evaluate(() => {
    window.print = () => {
      window.didPrint = true;
    };
  });
  await api("ledger", {
    patient_id: 4,
    kind: "payment",
    description: "Late cash receipt",
    amount_cents: -2500,
  });
  await click("Print");
  await expect(page.locator("#notice")).toContainText("statement changed");
  expect(await page.evaluate(() => !!window.didPrint)).toBe(false);
  await expect(page.locator("#work-paper")).not.toBeVisible();
  await click("Record handling");
  await modal.getByLabel("Handling action").selectOption("delivered");
  await modal.getByLabel("Internal handoff note").fill("Receipt changed");
  await modal.getByRole("checkbox").check();
  await click("Record action");
  await expect(modal.locator("#form-error")).toContainText("statement changed");
  await modal.getByLabel("Handling action").selectOption("withdrawn");
  await save("Record action");
  const r = await api("cycles/board");
  expect(r.rows.find((x) => x.patient_id === 1).status).toBe("ready");
  expect(r.rows.find((x) => x.patient_id === 1).net_due_cents).toBe(10400);
  expect(r.rows.find((x) => x.patient_id === 7).status).toBe("later");
});
