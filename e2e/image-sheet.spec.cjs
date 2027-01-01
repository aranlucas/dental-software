"use strict";
const { test, expect } = require("./practice.cjs");
const { readFile } = require("node:fs/promises");
const { store } = require("./dicom-fixture.cjs");
test("export selected mounted positions and recheck changed annotations before saving", async ({
  page,
  practice,
}) => {
  const { api, modal, click, shot } = practice;
  const first = await store(api, {}, "First");
  const second = await store(api, { uid: 12, shade: 33 }, "Second");
  const input = {
    patient_id: 1,
    columns: 2,
    service_date: "2024-08-17",
    provider: "Example clinician",
    title: "Test sheet",
    status: "final",
    body: "Fictional internal findings",
    attest: true,
    request_id: "image-sheet-series-post",
    slots: [
      {
        label: "One",
        document_id: first.display_id,
        document_revision: 1,
        rotation: 90,
        flip_x: true,
      },
      {
        label: "Two",
        document_id: second.display_id,
        document_revision: 1,
        rotation: 0,
        flip_x: false,
      },
    ],
  };
  const series = await api("care/images/series", input);
  await page.evaluate(() => load());
  await click("Imaging");
  await click("Image series");
  await click("Export sheet");
  const preview = modal.locator("#sheet-preview"),
    ok = modal.getByLabel(/I checked all positions/);
  await expect(preview).toContainText("2 images");
  await expect(modal.getByLabel("Show position labels")).not.toBeChecked();
  await ok.check();
  await modal.getByLabel("2 · Two").uncheck();
  await expect(ok).not.toBeChecked();
  await modal.getByLabel(/Include latest saved markings/).check();
  await expect(preview).toContainText("1 image");
  await ok.check();
  await api("care/images/overlays", {
    patient_id: 1,
    document_id: first.display_id,
    document_revision: 1,
    width: 320,
    height: 224,
    previous_id: null,
    attest: true,
    note: "Private annotation note",
    request_id: "overlay-sheet-later-edit",
    marks: [{ kind: "pin", color: "gold", label: "Example marker", points: [{ x: 0.5, y: 0.5 }] }],
  });
  await click("Download PNG");
  await expect(modal.locator("#form-error")).toContainText("annotations changed");
  await page.keyboard.press("Escape");
  await page.evaluate(() => load());
  await click("Export sheet");
  await modal.getByLabel("2 · Two").uncheck();
  await modal.getByLabel(/Include latest saved markings/).check();
  await modal.getByLabel("Show position labels").check();
  await expect(preview).toContainText("1 marked");
  const pixels = await preview.locator("canvas").evaluate((el) => {
    const size = el.width / 2,
      h = el.height - size;
    const at = (x, y) =>
      Array.from(
        el.getContext("2d").getImageData(Math.floor(x * size), Math.floor(h + y * size), 1, 1).data,
      );
    return {
      left: at(0.45, 0.2),
      bottom: at(0.45, 0.84),
      omitted: at(1.55, 0.42),
      other: at(1.33, 0.31),
      url: el.toDataURL().split(",")[1],
    };
  });
  expect(pixels.left[0]).toBeGreaterThan(pixels.bottom[0] + 100);
  expect(pixels.omitted).toEqual(pixels.other);
  await ok.check();
  await shot("image-sheet");
  const wait = page.waitForEvent("download");
  await click("Download PNG");
  const download = await wait;
  expect(download.suggestedFilename()).toBe(`enamel-series-${series.id}-v1.png`);
  const bytes = await readFile(await download.path());
  expect(bytes.toString("base64") === pixels.url).toBe(true);
  await expect(modal).not.toBeVisible();
  await expect(preview.locator("canvas")).toHaveCount(0);
});
