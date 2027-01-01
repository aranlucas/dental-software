"use strict";
const { test, expect } = require("./practice.cjs");
const { store } = require("./dicom-fixture.cjs");
test("render a new grayscale window from native samples and compare the saved view", async ({
  page,
  practice,
}) => {
  const { api, fill, modal, save, click, shot } = practice;
  const record = await store(api, {}, "Demo ramp");
  await page.evaluate(() => load());
  await click("Imaging");
  await click("DICOM studies");
  await click("Window image");
  const surface = modal.locator("#dw-canvas");
  await expect(surface).toHaveAttribute("data-ready", "true");
  const color = () =>
    surface.evaluate((el) => el.getContext("2d").getImageData(170, 75, 1, 1).data[0]);
  expect(await color()).toBe(131);
  await surface.hover({ position: { x: 80, y: 54 } });
  await expect(modal.locator("#dw-probe")).toContainText("Stored value");
  await modal.getByLabel("Grayscale window").selectOption("observed");
  await expect(modal.locator("#dw-width")).toHaveValue("4071");
  await surface.press("Shift+ArrowRight");
  await expect(modal.locator("#dw-width")).toHaveValue("4072");
  await fill("Window center", "2160");
  await fill("Window width", "240");
  await expect.poll(color).toBe(64);
  await modal.getByLabel("Reverse display polarity").check();
  await expect.poll(color).toBe(191);
  await fill("New view name", "Narrow range");
  await modal.getByLabel(/Save this window/).check();
  await shot("dicom-window");
  await save("Save window");
  await expect(page.locator(".dc-saved")).toContainText("Narrow range");
  const data = await api("state");
  expect(data.dicom_instances[0]).toEqual(record);
  expect(data.dicom_views).toHaveLength(1);
  const [view] = data.dicom_views;
  expect(view).toMatchObject({ center: 2160, width: 240, invert: true });
  expect(
    await page.evaluate(async (id) => {
      const response = await fetch(`/api/documents/${id}/file`);
      const img = await createImageBitmap(await response.blob());
      const c = document.createElement("canvas");
      c.width = 320;
      c.height = 224;
      const ctx = c.getContext("2d");
      ctx.drawImage(img, 0, 0);
      return ctx.getImageData(170, 75, 1, 1).data[0];
    }, view.display_id),
  ).toBe(191);
  await click("Adjust saved view");
  await expect(surface).toHaveAttribute("data-ready", "true");
  expect(await color()).toBe(191);
  await modal.getByLabel("Grayscale window").selectOption("default");
  await expect.poll(color).toBe(131);
  await modal.getByLabel(/Save this window/).check();
  await modal.getByRole("button", { name: "Save window" }).click();
  await expect(modal.locator("#form-error")).toContainText("already exists");
  await page.keyboard.press("Escape");
  await click("Compare with initial");
  await expect(page.getByRole("combobox", { name: "Original image", exact: true })).toHaveValue(
    String(record.display_id),
  );
  await expect(page.getByRole("combobox", { name: "Comparison image", exact: true })).toHaveValue(
    String(view.display_id),
  );
  await expect(page.locator("[data-ov-canvas][data-ready]")).toHaveCount(2);
  await shot("dicom-compare");
});
test("close the window, clear its samples and keep the study unmodified on mobile", async ({
  page,
  practice,
}) => {
  const { api, modal, click, shot } = practice;
  await store(api, {}, "Phone example");
  await page.evaluate(() => load());
  await click("Imaging");
  await click("DICOM studies");
  await page.setViewportSize({ width: 390, height: 850 });
  await click("Window image");
  const surface = modal.locator("#dw-canvas");
  await expect(surface).toHaveAttribute("data-ready", "true");
  expect(await modal.evaluate((d) => d.scrollWidth - d.clientWidth)).toBeLessThanOrEqual(1);
  await shot("dicom-window-mobile");
  await page.keyboard.press("Escape");
  await expect(surface).toHaveJSProperty("width", 0);
  expect((await api("state")).dicom_views).toEqual([]);
});
