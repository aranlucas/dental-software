"use strict";
const { test, expect } = require("./practice.cjs");
const fs = require("node:fs/promises");
async function setup(page, p) {
  const { api, save, modal, click, fill, shot } = p;
  const { today, old } = await page.evaluate(() => ({
    today: localDate(),
    old: dayOffset(localDate(), -61),
  }));
  await api("patients/4", { guarantor_id: 1 }, "PUT");
  for (const [pid, n] of [
    [4, 13500],
    [4, -3500],
    [1, 5050],
  ])
    await api("ledger", {
      patient_id: pid,
      amount_cents: n,
      kind: n > 0 ? "charge" : "payment",
      description: "Private office memo",
      service_date: old,
    });
  const r = (await api("cycles/board")).rows.find((r) => r.patient_id === 1);
  await api("cycles/preferences", {
    patient_id: 1,
    identity: r.identity,
    last_id: null,
    confirm: true,
    request_id: "monthly-setup-fee-rule-01",
    settings: {
      billing_type: "Monthly",
      method: "hand",
      starts_on: today,
      interval_days: 15,
      due_days: 30,
      activity_days: 90,
      minimum_cents: 100,
    },
  });
  await page.evaluate(() => load());
  await click("Finance");
  await click("Charge rules");
  await click("New charge rule");
  await fill("Billing type", "Monthly");
  await modal.locator("#lf-method").selectOption("annual");
  await fill("Annual rate (%)", "12");
  await fill("Minimum charge ($)", "1.99");
  await fill("Maximum charge ($)", "20");
  await fill("Revision note", "Reviewed example");
  await modal.getByRole("checkbox").check();
  await shot("fees-rule");
  await save("Save charge rule");
  await click("Overdue charge list");
  await page.locator("#lf-search").fill("Jamie");
  await expect(page.locator("#lf-list")).toContainText("Alex Rivera");
  await expect(page.locator("#lf-list")).toContainText("Needs setup");
  await click("Enable charges");
  await fill("Agreement reference", "Example terms");
  await modal.getByRole("checkbox").check();
  await save("Save household terms");
  await expect(page.locator("#lf-list")).toContainText("$1.99");
}
test("record fictional terms and a rounded monthly minimum, export the household entry and correct it using an offset", async ({
  page,
  practice,
}) => {
  const { api, click, shot, save, modal, fill } = practice;
  await setup(page, practice);
  const work = page.locator("#lf-list");
  await expect(work).toContainText("$150.50");
  await click("Inspect");
  const paper = page.locator("#work-paper");
  await expect(paper).toContainText("Before limits $1.51");
  await expect(paper).toContainText("Example terms");
  await expect(paper).not.toContainText("Private office memo");
  await click("Close preview");
  await click("Select ready on page");
  await shot("fees-queue");
  await click("Review 1 · $1.99");
  await expect(modal).toContainText("Before limits $1.51");
  await expect(modal).toContainText("$100.00");
  await modal.getByRole("checkbox").check();
  await shot("fees-preview");
  await save("Post charges");
  await expect(work).toContainText("Already posted");
  const s = await api("state");
  const fee = s.overdue_charges[0];
  expect(fee.amount_cents).toBe(199);
  expect(fee.patient_id).toBe(1);
  await click("Posted charges");
  await click(`Review #${fee.id}`);
  await expect(paper).toContainText(`Ledger #${fee.ledger_id}`);
  await click("Close preview");
  await click("Correct");
  await fill("Correction reason", "Correction after review");
  await modal.getByRole("checkbox").check();
  await save("Post offset");
  await expect(page.locator(".lf-host")).toContainText("-$1.99");
  const [file] = await Promise.all([page.waitForEvent("download"), click("Export register")]);
  const csv = await fs.readFile(await file.path(), "utf8");
  expect(csv).toContain("-199");
  expect(csv).not.toContain("Correction after review");
  const current = await api("state");
  expect(current.ledger.slice(0, -1)).toEqual(s.ledger);
  expect(current.ledger.at(-1).amount_cents).toBe(-199);
  expect((await api("patients/1/account")).balance_cents).toBe(5050);
});
test("recheck a reviewed fee when another payment arrives and let staff stop future charges", async ({
  page,
  practice,
}) => {
  const { click, api, modal, shot, fill, save } = practice;
  await setup(page, practice);
  await page.setViewportSize({ width: 390, height: 844 });
  await click("Select ready on page");
  await click("Review 1 · $1.99");
  await expect(modal).toContainText("Before limits $1.51");
  await shot("fees-mobile");
  expect(await modal.evaluate((n) => n.scrollWidth <= n.clientWidth + 1)).toBe(true);
  await api("ledger", {
    patient_id: 4,
    kind: "payment",
    description: "Additional receipt",
    amount_cents: 300,
  });
  await modal.getByRole("checkbox").check();
  await click("Post charges");
  await expect(modal).toContainText("account changed");
  await page.keyboard.press("Escape");
  await page.locator(".lf-host").getByRole("button", { name: "Refresh", exact: true }).click();
  await click("Stop charges");
  await fill("Reason to stop", "Example hold");
  await modal.getByRole("checkbox").check();
  await save("Stop charges");
  await expect(page.locator("#lf-list")).toContainText("Needs setup");
  expect((await api("state")).overdue_charges).toEqual([]);
});
