"use strict";
const { test, expect } = require("./practice.cjs");
test("review permanent and primary dentition and confirm selected statuses in a new periodontal chart", async ({
  page,
  practice,
}) => {
  const { click, fill, button, modal, shot, save, api } = practice;
  await click("Chart");
  await click("Dentition");
  const area = page.locator(".dt-area");
  await click("Toggle upper primary");
  await expect(page.locator("#dt-count")).toHaveText("10 selected");
  await click("Clear");
  for (const t of ["1", "13", "G"]) await click(`Tooth ${t} · Unrecorded`);
  await click("Review statuses");
  await fill("Recording provider", "Dr. Example");
  const choose = (name, value) =>
    modal.getByRole("combobox", { name, exact: true }).selectOption(value);
  await choose("Set all selected teeth", "missing");
  await click("Apply to selection");
  await choose("Status for 13", "unerupted");
  await modal.getByLabel("Exclude G from claim review").check();
  await fill("Review note", "Fictional mixed dentition");
  await modal.getByLabel(/I reviewed each tooth/).check();
  await shot("dentition-review");
  await save("Sign review");
  await expect(area).toContainText("Fictional mixed dentition");
  await expect(button("Tooth 13 · Unerupted")).toBeVisible();
  await expect(button("Tooth 1 · Missing")).toBeVisible();
  await expect(button("Tooth G · Missing")).toBeVisible();
  await area.locator(".dt-legend").scrollIntoViewIfNeeded();
  await shot("dentition");
  await click("Print review");
  await expect(page.locator("#work-paper")).toContainText("Excluded");
  await click("Close preview");
  await click("Open tooth chart");
  await expect(page.locator('[data-chart-tooth="1"]').first()).toHaveAttribute(
    "aria-label",
    /missing/i,
  );
  await page.locator('[data-chart-tooth="1"]').first().press("Enter");
  await click("Review dentition");
  await expect(page.locator("#dt-count")).toHaveText("1 selected");
  await click("Start perio exam");
  await fill("Provider", "Dr. Example");
  await expect(modal.locator("[data-status-id]")).toHaveCount(2);
  await modal.getByLabel(/Tooth 1 · Missing/).check();
  await modal.getByLabel(/Tooth 13 · Unerupted/).check();
  await modal.getByLabel(/enter gingival margins/).check();
  await shot("dentition-perio");
  await save("Start chart");
  await expect(button("Tooth 1")).toHaveAttribute("title", /Missing/);
  await expect(button("Tooth 13")).toHaveAttribute("title", /Unerupted/);
  await expect(button("Tooth 2 DB Depth")).toBeVisible();
  const db = await api("state");
  expect(db.perio_exams[0].teeth).toHaveLength(2);
  expect(db.ledger).toEqual([]);
});
test("resolve two overlapping observations with a signed reason on a phone", async ({
  page,
  practice,
}) => {
  const { api, shot, click, fill, modal, button, save } = practice;
  for (const finding of ["present", "missing", "restoration"])
    await api("tooth_findings", {
      patient_id: 1,
      tooth: "3",
      finding,
      observed_date: "2021-02-07",
    });
  await page.evaluate(() => load());
  await click("Chart");
  await click("Dentition");
  await page.setViewportSize({ width: 390, height: 844 });
  await expect(button("Tooth 3 · Review · Present, Missing")).toBeVisible();
  await click("Update 3");
  await fill("Recording provider", "Dr. Example");
  await modal.getByRole("combobox", { name: "Status for 3", exact: true }).selectOption("present");
  await fill("Reason for status changes", "Consolidating fictional observations");
  await modal.getByLabel(/I reviewed each tooth/).check();
  await save("Sign review");
  await expect(button("Tooth 3 · Present")).toBeVisible();
  await button("Tooth 3 · Present").scrollIntoViewIfNeeded();
  await shot("mobile-dentition");
  expect(
    await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth),
  ).toBeTruthy();
  expect(await page.evaluate(() => currentFindings().map((f) => f.finding))).toEqual([
    "restoration",
    "present",
  ]);
});
