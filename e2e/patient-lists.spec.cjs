"use strict";
const { test, expect } = require("./practice.cjs");
const { readFileSync } = require("node:fs");
test("save live patient criteria, select rows, export only the selection and assign an internal review", async ({
  page,
  practice,
}) => {
  const { click, fill, api, save, modal, shot } = practice;
  await click("Patients");
  await click("Patient lists");
  const root = page.locator("#pl-page");
  await root.locator("summary").filter({ hasText: "Treatment" }).click();
  await fill("Procedure code", "DEMO-EXAM");
  await page
    .getByRole("combobox", { name: "Treatment status", exact: true })
    .selectOption("planned");
  await root.locator("summary").filter({ hasText: "Displayed columns" }).click();
  await root.getByRole("checkbox", { name: "Planned services" }).check();
  await root.getByRole("checkbox", { name: "Phone", exact: true }).uncheck();
  await click("Show matches");
  await expect(root).toContainText("4 matching charts");
  await expect(root.getByRole("columnheader", { name: "Phone" })).toHaveCount(0);
  await click("Save list");
  await fill("List name", "Planned exams");
  await save("Save criteria");
  await click("Edit filters");
  await page.locator("#pl-saved").selectOption({ label: "Planned exams" });
  await click("Open saved list");
  await root.getByLabel("Select Alex Rivera chart 1").check();
  await expect(root).toContainText("1 selected");
  await expect(root).toContainText(await page.evaluate(() => localDate()));
  await click("Patient name ↑");
  await expect(root.getByRole("button", { name: "Patient name ↓" })).toBeVisible();
  await expect(root.getByLabel("Select Alex Rivera chart 1")).toBeChecked();
  await shot("patient-lists-results");
  const download = page.waitForEvent("download");
  await click("Export CSV");
  const csv = readFileSync(await (await download).path(), "utf8");
  expect(csv).toContain("Alex Rivera");
  expect(csv).not.toContain("Jamie Chen");
  expect(csv).not.toContain("Phone");
  await click("Print list");
  await expect(page.locator("#work-paper")).toContainText("1 of 4 matching charts");
  await click("Close preview");
  await click("Assign follow-up");
  await modal
    .getByRole("combobox", { name: "Assign to" })
    .selectOption({ label: "Practice Admin" });
  await modal.getByRole("checkbox").check();
  await save("Create tasks");
  await expect(root).toContainText("Created 1 follow-up task");
  const state = await api("state");
  expect(state.tasks.at(-1)).toMatchObject({
    patient_id: 1,
    assignee: { name: "Practice Admin" },
    title: "Review patient follow-up",
  });
  expect(state.communications).toHaveLength(0);
  await page.setViewportSize({ width: 390, height: 844 });
  await expect(root).toContainText("Alex Rivera");
  await shot("patient-lists-phone");
  expect(
    await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth + 1),
  ).toBeTruthy();
  await click("Alex Rivera · #1");
  await expect(page.locator("#patient-select")).toHaveValue("1");
});
