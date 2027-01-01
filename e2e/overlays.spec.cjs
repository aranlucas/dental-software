"use strict";
const { test, expect } = require("./practice.cjs");
test("compare originals, measure on a manual reference, recover prior marks and export", async ({
  page,
  practice,
}) => {
  const { modal, api, save, click, shot, button, fill } = practice;
  const files = await page.evaluate(() =>
    ["#70b69d", "#e8b578"].map((color, i) => {
      const c = document.createElement("canvas");
      c.width = 600;
      c.height = 400;
      const ctx = c.getContext("2d");
      ctx.fillStyle = "#314842";
      ctx.fillRect(0, 0, 600, 400);
      ctx.fillStyle = color;
      ctx.fillRect(100, 100, 400, 200);
      ctx.fillStyle = "#19382c";
      ctx.fillRect(150, 130, 300, 140);
      ctx.fillStyle = "#faf9ed";
      ctx.font = "bold 30px sans-serif";
      ctx.fillText(`DEMO ${i + 1}`, 225, 210);
      return c.toDataURL().split(",")[1];
    }),
  );
  const ids = [];
  for (const [i, data] of files.entries())
    ids.push(
      (
        await api("documents", {
          patient_id: 1,
          name: "Synthetic " + i + ".png",
          media_type: "image/png",
          content_base64: data,
        })
      ).id,
    );
  await page.evaluate(() => load());
  await click("Imaging");
  await click("Compare & measure");
  const left = page.locator('[data-ov-canvas="0"]'),
    right = page.locator('[data-ov-canvas="1"]');
  await expect(left).toHaveAttribute("data-ready", "yes");
  await page.locator('[data-ov-file="1"]').selectOption(String(ids[0]));
  await expect(right).toHaveAttribute("data-ready", "yes");
  await click("Left");
  const spot = async (el, x, y) => {
    await el.scrollIntoViewIfNeeded();
    const rect = await el.boundingBox();
    await page.mouse.click(rect.x + rect.width * x, rect.y + rect.height * y);
  };
  await click("Set scale");
  await spot(left, 0.25, 0.38);
  await spot(left, 0.5, 0.38);
  await fill("Known length in mm", "10");
  await modal.getByRole("checkbox").check();
  await button("Apply scale", modal).click();
  await spot(left, 0.25, 0.63);
  await spot(left, 0.75, 0.63);
  await expect(page.locator("#ov-editor")).toContainText("20.00 mm");
  await click("Angle");
  await spot(left, 0.28, 0.43);
  await spot(left, 0.48, 0.43);
  await spot(left, 0.48, 0.57);
  await expect(page.locator("#ov-editor")).toContainText("90.0°");
  await click("Zoom in");
  await expect(page.locator(".ov-meta")).toHaveText([/1\.40×/, /1\.40×/]);
  await click("Mirror");
  await expect(page.locator(".ov-meta")).toHaveText([/Mirrored/, /Mirrored/]);
  await click("Fit");
  await click("Save overlay");
  await fill("Reason or description", "Initial review");
  await modal.getByRole("checkbox").check();
  await save("Save version");
  await expect(left).toHaveAttribute("data-ready", "yes");
  await expect(page.locator("#ov-editor")).toContainText("Overlay v1");
  await expect(page.locator(".ov-meta")).toHaveText([/Mirrored/, /Mirrored/]);
  await left.scrollIntoViewIfNeeded();
  await shot("measure");
  await click("Print view");
  await expect(page.locator("#work-paper")).toContainText("Image review");
  await expect(page.locator("#work-paper .ov-print img")).toHaveCount(2);
  await click("Close preview");
  await click("Right");
  await expect(page.locator("#ov-editor")).toContainText("no marks");
  await click("Left");
  await click("Remove scale");
  await expect(page.locator("#ov-editor")).toContainText("px");
  await click("Undo");
  await expect(page.locator("#ov-editor")).toContainText("20.00 mm");
  await click("Redo");
  await click("Save overlay");
  await fill("Reason or description", "Use source pixels");
  await modal.getByRole("checkbox").check();
  await save("Save version");
  await expect(left).toHaveAttribute("data-ready", "yes");
  await page.getByText("Saved overlays", { exact: false }).first().click();
  await button("Preview", page.getByRole("row").filter({ hasText: "Initial review" })).click();
  await expect(page.locator("#work-paper")).toContainText("20.00 mm");
  await click("Close preview");
  const [file] = await Promise.all([page.waitForEvent("download"), click("Export PNG")]);
  expect(file.suggestedFilename()).toMatch(/review\.png$/);
  const records = (await api("state")).image_overlays;
  expect(records).toHaveLength(2);
  expect(records[0].marks[0].mm).toBeCloseTo(20, 1);
  expect(records[1].marks[0].mm).toBeNull();
  expect(records[0].document_id).toBe(ids[1]);
});
