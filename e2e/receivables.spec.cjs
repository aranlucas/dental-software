"use strict";
const { test, expect } = require("./practice.cjs");
async function seed(page, { api, click }) {
  await api("patients/4", { guarantor_id: 1 }, "PUT");
  const line = (patient_id, n) =>
    api("ledger", {
      patient_id,
      kind: n > 0 ? "charge" : "payment",
      amount_cents: n,
      description: "Private ledger line",
    });
  await line(1, -2200);
  await line(4, 10000);
  await line(7, 6500);
  const due_date = await page.evaluate(() => localDate());
  await api("cashier/collections", {
    patient_id: 4,
    status: "promised",
    promise_cents: 3400,
    note: "Private follow-up",
    assignee_id: 1,
    due_date,
    expected_balance_cents: 10000,
    request_id: "browser-receivables-01",
  });
  const payment = await line(4, -4500);
  await page.evaluate(() => load());
  await click("Finance");
  await click("Receivables");
  return payment;
}
test("review payment promises by household, recheck a refund, filter the report and return to a member chart", async ({
  practice,
  page,
}) => {
  const { api, shot, click, modal } = practice;
  const receipt = await seed(page, practice);
  const box = page.locator("#ar-work"),
    cards = box.locator(".ar-card");
  await expect(cards).toHaveCount(2);
  await box.getByLabel("Search receivables").fill("Jamie");
  await expect(cards).toHaveCount(1);
  await expect(cards).toContainText("Alex Rivera");
  await expect(cards).toContainText("$55.00");
  await expect(cards).toContainText("$22.00 separate credit");
  await cards.locator("summary").click();
  await expect(cards).toContainText("Amount reached");
  await expect(cards).toContainText("Task open");
  await expect(cards).not.toContainText("Private follow-up");
  await api("refunds/create", {
    patient_id: 4,
    payment_id: receipt.id,
    amount_cents: 1500,
    reason: "Returned at reception",
    request_id: "browser-receivable-refund-01",
  });
  await click("Refresh");
  await expect(cards).toContainText("$4.00 unmatched");
  await box.getByLabel("Group accounts by").selectOption("patient");
  await expect(cards).toContainText("Jamie Chen");
  await cards.locator("summary").click();
  await expect(cards).toContainText("Due today");
  await expect(cards).toContainText("Net receipts $30.00");
  await cards.scrollIntoViewIfNeeded();
  await shot("ar-promise");
  await click("Print aging");
  const paper = page.locator("#work-paper");
  await expect(paper).toContainText("Jamie Chen");
  await expect(paper).toContainText("$70.00");
  await expect(paper).not.toContainText("Private");
  await expect(paper).not.toContainText("Sam Taylor");
  await click("Close preview");
  const [file] = await Promise.all([page.waitForEvent("download"), click("Export CSV")]);
  const text = await require("node:fs/promises").readFile(await file.path(), "utf8");
  expect(text).toContain("Jamie Chen");
  expect(text).not.toMatch(/Sam Taylor|Private|Returned at reception/);
  await click("Follow up");
  await expect(modal).toContainText("Jamie Chen");
  await page.keyboard.press("Escape");
  await click("Open account");
  await expect(page.locator("#patient-select")).toHaveValue("4");
});
test("age and receipt filters include missing histories and the mobile view can return to credits", async ({
  practice,
  page,
}) => {
  await seed(page, practice);
  const box = page.locator("#ar-work"),
    rows = box.locator(".ar-card");
  await box.locator(".ar-advanced summary").click();
  await box.getByLabel("Last patient payment").selectOption("none");
  await expect(rows).toHaveCount(1);
  await expect(rows).toContainText("Sam Taylor");
  await box.getByLabel("Minimum balance").fill("70");
  await expect(rows).toHaveCount(0);
  await box.getByLabel("Maximum balance").fill("60");
  await expect(box).toContainText("Enter a minimum");
  await practice.click("Clear filters");
  await box.getByLabel("Group accounts by").selectOption("patient");
  await box.getByLabel("Account list").selectOption("credit");
  await expect(rows).toHaveCount(1);
  await expect(rows).toContainText("Alex Rivera");
  await page.setViewportSize({ width: 390, height: 844 });
  await rows.locator("summary").click();
  await rows.scrollIntoViewIfNeeded();
  expect(await box.evaluate((e) => e.scrollWidth <= e.clientWidth + 1)).toBe(true);
  await practice.shot("ar-small");
});
test("assign individual charts on the current page and keep existing billing tasks out of the next assignment", async ({
  page,
  practice,
}) => {
  const { api, click, save, modal, shot } = practice;
  await seed(page, practice);
  await api("ledger", {
    patient_id: 1,
    kind: "charge",
    amount_cents: 9700,
    description: "Details for billing only",
  });
  await click("Refresh");
  await click("Assign reviews");
  const list = modal.locator("#ar-task-list");
  await expect(list).toContainText("Alex Rivera");
  await expect(list).toContainText("Sam Taylor");
  await expect(list).not.toContainText("Jamie Chen");
  await modal.getByLabel("Billing team member").selectOption("1");
  await modal.getByRole("button", { name: "Select page" }).click();
  await expect(modal).toContainText("2 selected");
  await list.getByRole("checkbox", { name: /Alex/ }).uncheck();
  await expect(modal).toContainText("1 selected");
  await modal.getByRole("checkbox", { name: /I reviewed/ }).check();
  await shot("ar-assignment");
  await save("Assign reviews");
  const cards = page.locator("#ar-work .ar-card");
  await expect(cards).toHaveCount(2);
  const sam = cards.filter({ hasText: "Sam Taylor" });
  await sam.locator("summary").click();
  await expect(sam).toContainText("Task open");
  await page.locator("#ar-work .ar-advanced summary").click();
  await page.getByLabel("Task assigned to").selectOption("1");
  await expect(cards).toHaveCount(2);
  await click("Assign reviews");
  await expect(list.getByRole("checkbox")).toHaveCount(1);
  await expect(list).toContainText("Alex Rivera");
  await modal.getByLabel("Billing team member").selectOption("1");
  await modal.getByRole("button", { name: "Select page" }).click();
  await modal.getByRole("checkbox", { name: /I reviewed/ }).check();
  await api("ledger", {
    patient_id: 1,
    kind: "payment",
    amount_cents: -1200,
    description: "Later payment",
  });
  await modal.getByRole("button", { name: "Assign reviews" }).click();
  await expect(modal).toContainText("Refresh receivables");
  await page.keyboard.press("Escape");
  await click("Refresh");
  await expect(cards).toHaveCount(2);
  const tasks = await page.evaluate(() =>
    state.tasks.filter((t) => t.title === "Review this account with the billing team"),
  );
  expect(tasks.map((t) => t.patient_id)).toEqual([7]);
  expect(JSON.stringify(tasks)).not.toMatch(/6500|Private|Alex Rivera/);
});
