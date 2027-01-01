"use strict";
const { test, expect } = require("./practice.cjs");
const { join } = require("node:path");
test("select staff-only routing sections and print distinct sheets with a final balance recheck", async ({
  page,
  practice,
}) => {
  const { api, click, shot, modal } = practice;
  await click("Visit preparation");
  await expect(page.locator("#vp-board")).toBeVisible();
  await click("Routing slips");
  await expect(modal.locator('[name="visit_2"]')).toBeChecked();
  await expect(modal.locator('[name="visit_5"]')).not.toBeChecked();
  await modal.locator('[name="visit_5"]').check();
  await modal.getByLabel("Patient balance and guarantor").check();
  await modal.getByLabel("Chart alert field").check();
  await modal.getByLabel("Other unbooked care").check();
  await modal.getByLabel(/I reviewed the recipients/).check();
  await click("Preview slips");
  const paper = page.locator("#work-paper"),
    pages = paper.locator(".rs-sheet");
  await expect(pages).toHaveCount(2);
  await expect(pages.first()).toContainText("Alex Rivera");
  await expect(pages.first()).toContainText("penicillin");
  await expect(pages.first()).toContainText("DEMO-EXAM");
  await expect(pages.first()).toContainText("$0.00");
  await expect(pages.last()).toContainText("Jamie Chen");
  await expect(pages.last()).not.toContainText("Alex");
  await expect(pages.last()).not.toContainText("penicillin");
  await expect(paper).not.toContainText("Sam Taylor");
  await expect(paper).not.toContainText("555-");
  await expect(paper).not.toContainText("example.com");
  await shot("route-slips");
  const pdf = await page.pdf({
    format: "Letter",
    ...(process.env.ENAMEL_EVIDENCE
      ? { path: join(process.env.ENAMEL_EVIDENCE, "route-slips.pdf") }
      : {}),
  });
  expect(pdf.toString("latin1").match(/\/Type\s*\/Page\b/g)).toHaveLength(2);
  await page.evaluate(() => {
    window.slipPrints = 0;
    window.print = () => window.slipPrints++;
  });
  await click("Print");
  await expect.poll(() => page.evaluate(() => window.slipPrints)).toBe(1);
  await api("ledger", {
    patient_id: 4,
    kind: "payment",
    description: "Payment during staff preview",
    amount_cents: -750,
  });
  await click("Print");
  await expect(paper).toBeHidden();
  await expect(page.locator("#notice")).toContainText("Prepare the routing slips again");
  expect(await page.evaluate(() => window.slipPrints)).toBe(1);
});
test("a filtered routing list never reselects a different patient without staff action", async ({
  page,
  practice,
}) => {
  const { api, click, modal } = practice;
  const visit = (await api("state")).appointments[1];
  const board = await api("preparation/day?day=" + visit.start.slice(0, 10));
  const step = board.rows[1].steps.find((x) => x.key === "contact");
  await api("preparation/update", {
    patient_id: 4,
    appointment_id: 5,
    day: visit.start.slice(0, 10),
    key: step.key,
    digest: step.digest,
    action: "assign",
    priority: "urgent",
    assignee_id: 1,
    due_date: visit.start.slice(0, 10),
    request_id: "routing-slip-task-e2e-001",
    confirm: true,
  });
  await click("Visit preparation");
  await page.getByLabel("Show preparation").selectOption("mine");
  await expect(page.locator("#patient-select")).toHaveValue("1");
  await click("Routing slips");
  await expect(modal.getByText(/Jamie Chen/)).toBeVisible();
  await expect(modal).not.toContainText("Alex Rivera");
  await expect(modal.locator('[name^="visit_"]:checked')).toHaveCount(0);
  await modal.locator('[name="visit_5"]').check();
  await modal.getByLabel(/I reviewed the recipients/).check();
  await click("Preview slips");
  await expect(page.locator(".rs-sheet")).toContainText("Jamie Chen");
  await expect(page.locator(".rs-sheet")).not.toContainText("Alex Rivera");
});
