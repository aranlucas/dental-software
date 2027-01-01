"use strict";
const fs = require("node:fs/promises");
const { test, expect } = require("./practice.cjs");
test("trace chart activity to a staff workstation, export filtered history and page through concurrent changes", async ({
  page,
  practice,
}) => {
  const { api, click, button, shot } = practice;
  await api("access/label", { station: "North reception" });
  for (let i = 0; i < 31; i++)
    await api("tasks", { title: `Private task body ${i}`, patient_id: i < 30 ? 1 : 4 });
  await page.evaluate(() => load());
  const view = page.waitForResponse((r) => r.url().endsWith("/api/activity/section"));
  await click("Chart");
  await view;
  await click("Manage");
  await click("Audit trail");
  const root = page.locator("#ah-page"),
    results = root.locator("#ah-result");
  const choose = (name, value) =>
    root.getByRole("combobox", { name, exact: true }).selectOption(value);
  await expect(results).toContainText("view chart");
  await expect(results).toContainText("North reception");
  await choose("Activity group", "reads");
  await click("Search activity");
  await expect(results).toContainText("view chart");
  await expect(results).not.toContainText("Private task");
  await click("Reset search");
  await root.locator("summary").first().click();
  await choose("Record type", "tasks");
  await choose("Performed by", "1");
  await choose("Workstation", "North reception");
  await choose("Patient chart", "1");
  await choose("Page size", "25");
  await click("Search activity");
  await expect(results).toContainText("1–25 of 30");
  await expect(root).not.toContainText("undefined");
  await shot("activity");
  await api("tasks", { patient_id: 1, title: "Concurrent task" });
  await button("Next events").first().click();
  await expect(results).toContainText("26–30 of 30");
  await expect(results).not.toContainText("Jamie Chen");
  const [csv] = await Promise.all([page.waitForEvent("download"), click("Save audit CSV")]);
  const text = await fs.readFile(await csv.path(), "utf8");
  expect(text.trim().split(/\r?\n/)).toHaveLength(31);
  expect(text).toContain("Alex Rivera");
  expect(text).not.toContain("Private task");
  await click("Print page");
  await expect(page.locator("#work-paper")).toContainText("26–30 of 30");
  await click("Close preview");
  await click("Search activity");
  await expect(results).toContainText("1–25 of 31");
  await results
    .getByRole("button", { name: /tasks #/ })
    .first()
    .click();
  await expect(results).toContainText("1–1 of 1");
  await page.setViewportSize({ width: 390, height: 844 });
  await expect
    .poll(() => page.evaluate(() => document.documentElement.scrollWidth <= innerWidth))
    .toBe(true);
});
