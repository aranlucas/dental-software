"use strict";
const { test, expect } = require("./practice.cjs");
test("goals, period comparisons, source drill, shortcut privacy and chair openings", async ({
  page,
  practice,
}) => {
  const { api, modal, click, save, shot, button } = practice;
  const today = (await api("state")).appointments[0].start.slice(0, 10);
  await api("ledger", {
    patient_id: 1,
    amount_cents: 2975,
    kind: "payment",
    description: "Counter payment",
  });
  await api("ledger", {
    patient_id: 4,
    amount_cents: 8400,
    kind: "charge",
    description: "Example fee",
  });
  // The seeded provider has visits in two different rooms. Adding a single
  // window for that provider is unsafe while those visits are still ahead.
  await api("schedules", {
    provider: "Dr. Green",
    operatory: "Review room",
    start: today + "T08:00",
    end: today + "T18:00",
    kind: "working",
  });
  await page.evaluate(() => load());
  await click("Reports");
  await click("Performance");
  await expect(button("Net collections")).toContainText("$29.75");
  await expect(button("Net production")).toContainText("$84.00");
  await click("Monthly goals");
  await click("Set goal");
  await modal.getByLabel("Production target ($)").fill("1000");
  await modal.getByLabel("Completed visit target").fill("80");
  await save("Save target");
  await expect(page.locator("#content")).toContainText("$1,000.00");
  await click("View performance");
  await expect(page.locator(".ins-goal").first()).toContainText("$84.00 / $1,000.00");
  await click("Net collections");
  await shot("performance");
  await page.locator(".ins-plot").scrollIntoViewIfNeeded();
  await expect(page.locator(".ins-bar.ins-zero:visible")).toHaveCount(0);
  await expect(page.locator(".ins-bar:visible")).toHaveCount(1);
  await shot("collections-chart");
  await page
    .locator(".ins-column")
    .filter({ has: page.locator(".ins-bar:not(.ins-zero)") })
    .first()
    .click();
  await expect(page.locator("#ins-detail")).toContainText("Counter payment");
  await expect(page.locator("#ins-detail")).not.toContainText("Example fee");
  const [file] = await Promise.all([page.waitForEvent("download"), click("Export source rows")]);
  expect(file.suggestedFilename()).toBe("enamel-report-source.csv");
  await click("Hide rows");
  await click("Save report");
  await modal.getByLabel("Report name").fill("Month view");
  await save("Save report");
  await click("Net production");
  await click("Month view");
  await expect(button("Net collections")).toHaveAttribute("aria-pressed", "true");
  await click("Print report");
  await expect(page.locator("#work-paper")).toContainText("$29.75");
  await click("Close preview");
  await click("Chair capacity");
  await expect(page.locator("#ins-gaps")).toContainText("08:00");
  await expect(page.locator(".rcm-summary")).toContainText("10h 0m");
  await shot("capacity");
  await button("Draft visit").first().click();
  await expect(modal.getByLabel("Start", { exact: true })).toHaveValue(today + "T08:00");
  await expect(modal.getByLabel("End", { exact: true })).toHaveValue(today + "T08:30");
  await expect(modal.getByLabel("Operatory", { exact: true })).toHaveValue("Review room");
  await expect(modal.getByLabel("Dentist / primary provider", { exact: true })).toHaveValue(
    "Dr. Green",
  );
  await click("Cancel");
  await click("Treatment follow-up");
  await expect(page.locator(".rcm-summary")).toContainText("$340.00");
  await button("Book visit").first().click();
  await expect(modal.getByLabel(/Demonstration examination/)).toBeChecked();
  await click("Cancel");
  await page.setViewportSize({ width: 390, height: 844 });
  await click("Menu");
  await click("Reports");
  await click("Performance");
  expect(
    await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth),
  ).toBeTruthy();
  await shot("performance-mobile");
});
