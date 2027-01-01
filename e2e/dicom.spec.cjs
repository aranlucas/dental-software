"use strict";
const { test, expect } = require("./practice.cjs");
const { file, store } = require("./dicom-fixture.cjs");
const { readFile } = require("node:fs/promises");
test("review a DICOM ramp, preserve its source and open the matching display image", async ({
  page,
  practice,
}) => {
  const { click, save, modal, fill, api, shot } = practice;
  await click("Imaging");
  await click("DICOM studies");
  await click("Import DICOM");
  const chooser = modal.getByLabel("DICOM file", { exact: true });
  await chooser.setInputFiles(file({ name: "Other^Person" }));
  await expect(modal.locator("#dc-preview").getByRole("alert")).toContainText(
    "name does not match",
  );
  expect((await api("state")).documents).toHaveLength(0);
  const source = file();
  await chooser.setInputFiles(source);
  await expect(modal.getByAltText("DICOM grayscale preview")).toHaveJSProperty("naturalWidth", 320);
  await expect(modal.getByLabel("Image date")).toHaveValue("2024-08-17");
  await expect(modal.getByLabel("Image date")).not.toBeEditable();
  await fill("Image label", "Synthetic bitewing");
  await fill("Tooth (optional)", "8");
  await modal.getByRole("checkbox").check();
  await shot("dicom-preview");
  await save("Import image");
  const card = page.locator(".dc-card");
  await expect(card).toContainText("Synthetic bitewing");
  await expect(card.locator("img")).toHaveJSProperty("naturalWidth", 320);
  await expect(modal.locator("#dc-preview")).toBeEmpty();
  await shot("dicom");
  const result = page.waitForEvent("download");
  await card.getByRole("link", { name: "Download DICOM" }).click();
  const download = await result;
  expect(download.suggestedFilename()).toBe("Synthetic bitewing.dcm");
  expect((await readFile(await download.path())).equals(source.buffer)).toBe(true);
  const data = await api("state");
  expect(data.documents).toHaveLength(2);
  expect(data.dicom_instances).toHaveLength(1);
  await click("Import DICOM");
  await chooser.setInputFiles(source);
  await expect(modal.locator("#dc-preview").getByRole("alert")).toContainText(
    "already been imported",
  );
  await page.keyboard.press("Escape");
  await click("View image");
  await expect(page.locator("#content")).toContainText("Synthetic bitewing");
});
test("check incomplete identity, filter studies, and remove the prior chart on patient change", async ({
  page,
  practice,
}) => {
  const { click, modal, save, fill, api, shot } = practice;
  await store(api, { uid: 6, study: 2, series: 12, date: "20230102" }, "Earlier ramp");
  await page.evaluate(() => load());
  await click("Imaging");
  await click("DICOM studies");
  await click("Import DICOM");
  await modal.locator("#dc-file").setInputFiles(file({ dob: "" }));
  await expect(modal.getByLabel("Verify external patient ID")).toBeVisible();
  await fill("Verify external patient ID", "001-DEMO");
  await modal.getByRole("checkbox").check();
  await save("Import image");
  await expect(page.locator(".dc-card")).toHaveCount(2);
  await page.getByLabel("Filter by study").selectOption("2.25.3.2");
  await expect(page.locator(".dc-card")).toHaveCount(1);
  await expect(page.locator(".dc-card")).toContainText("Earlier ramp");
  await page.setViewportSize({ width: 390, height: 840 });
  await expect
    .poll(() => page.evaluate(() => document.documentElement.scrollWidth))
    .toBeLessThanOrEqual(390);
  await shot("dicom-mobile");
  await page.locator("#patient-select").selectOption("4");
  await expect(page.locator(".dc-card")).toHaveCount(0);
  await expect(page.locator("#content")).toContainText("No studies yet");
});
