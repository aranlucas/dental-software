"use strict";
const fs = require("node:fs/promises");
const { test, expect } = require("./practice.cjs");
test("build nested analysis, inspect underlying records, share layout, export and rerun on fresh visits", async ({
  page,
  practice,
}) => {
  const { click, fill, modal, save, api, shot } = practice;
  await click("Reports");
  await click("Report builder");
  const root = page.locator("#pv-page"),
    choose = (label, value) =>
      root.getByRole("combobox", { name: label, exact: true }).selectOption(value);
  await expect(root.locator("#pv-output")).toContainText("4 source records");
  await choose("Then group by", "room");
  await choose("Across columns", "status");
  await click("Add value");
  await choose("Value 2", "people");
  await click("Add filter");
  await choose("Field 1", "provider");
  await choose("Match 1", "contains");
  await fill("Filter text 1", "MORGAN");
  await click("Build report");
  await expect(root.locator(".pv-table")).toContainText("Dr. Morgan");
  await click("Expand all");
  await expect(root.locator(".pv-child")).toHaveCount(2);
  await shot("analysis-results");
  await root.locator(".pv-parent .pv-cell").first().click();
  await expect(page.locator("#pv-detail")).toContainText("Alex Rivera");
  await expect(page.locator("#pv-detail")).toContainText("Jamie Chen");
  const [csv] = await Promise.all([page.waitForEvent("download"), click("Save source CSV")]);
  const lines = (await fs.readFile(await csv.path(), "utf8")).trim().split(/\r?\n/);
  expect(lines).toHaveLength(5);
  await click("Close records");
  const [groups] = await Promise.all([page.waitForEvent("download"), click("Save group CSV")]);
  const body = (await fs.readFile(await groups.path(), "utf8")).trim().split(/\r?\n/);
  expect(body).toHaveLength(3);
  expect(body[0]).toContain("scheduled");
  await click("Save layout");
  await fill("Report name", "Visits per operatory");
  await modal.getByRole("checkbox").check();
  await save("Save analysis");
  const view = (await api("state")).analysis_views[0];
  expect(view.shared).toBe(true);
  await expect(root.locator("#pv-output")).toContainText("Visits per operatory");
  await click("Print analysis");
  await expect(page.locator("#work-paper")).toContainText("Room 1");
  await click("Close preview");
  await click("Start over");
  const date = await page.evaluate(() => localDate());
  await api("appointments", {
    patient_id: 1,
    provider: "Dr. Morgan",
    operatory: "Room 2",
    reason: "Added visit",
    start: date + "T16:30",
    end: date + "T17:15",
  });
  await page.evaluate(() => load());
  await choose("Saved reports", String(view.id));
  await expect(root.locator("#pv-output")).toContainText("5 source records");
  const totals = root.locator(".pv-total .pv-cell");
  await expect(totals.last()).toHaveText("4");
  await page.setViewportSize({ width: 390, height: 844 });
  await expect
    .poll(() => page.evaluate(() => document.documentElement.scrollWidth <= innerWidth))
    .toBe(true);
  await root.locator(".pv-chart").scrollIntoViewIfNeeded();
  await shot("analysis-mobile");
  await click("Remove saved report");
  await modal.getByRole("checkbox").check();
  await save("Remove report");
  expect((await api("state")).analysis_views).toHaveLength(0);
});
test("show net production, signed adjustments and empty periods without stale data", async ({
  page,
  practice,
}) => {
  const { api, click, shot } = practice;
  await api("procedures/3/complete", {});
  await api("ledger", {
    kind: "adjustment",
    patient_id: 1,
    description: "Example adjustment",
    amount_cents: -100,
  });
  await page.evaluate(() => load());
  await click("Reports");
  await click("Report builder");
  const root = page.locator("#pv-page");
  await root.getByRole("combobox", { name: "Report source", exact: true }).selectOption("ledger");
  await click("Add value");
  await root.getByRole("combobox", { name: "Value 2", exact: true }).selectOption("adjustments");
  await click("Build report");
  await expect(root.locator(".pv-total")).toContainText("$84.00");
  await expect(root.locator(".pv-total")).toContainText("-$1.00");
  await root.getByRole("combobox", { name: "Value 1", exact: true }).selectOption("collections");
  await expect(root.locator(".pv-total")).toHaveCount(0);
  await root.getByRole("combobox", { name: "Value 1", exact: true }).selectOption("charges");
  await root.getByRole("combobox", { name: "Value 2", exact: true }).selectOption("production");
  await root.getByRole("combobox", { name: "Value 1", exact: true }).selectOption("adjustments");
  await click("Build report");
  await expect(root.locator(".pv-negative")).toHaveCount(1);
  await shot("analysis-ledger");
  await root.getByRole("combobox", { name: "Period", exact: true }).selectOption("previous");
  await click("Build report");
  await expect(root.locator("#pv-output")).toContainText("No matching records");
});
