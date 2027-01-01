"use strict";
const { test, expect } = require("./practice.cjs");
const { sheetData } = require("./instrument-fixture.cjs");
const { join } = require("node:path");
test("review QR pack labels across a sheet break, recheck approval and block printing after a hold", async ({
  page,
  practice: p,
}) => {
  const { click, modal, save, fill, shot, api } = p;
  const { release, decide } = await sheetData(p, page);
  await click("Supplies");
  await click("Instrument loads");
  await click("Open");
  await click("Prepare labels");
  await expect(modal).not.toContainText("EXPIRED");
  await modal.locator("[name=start]").selectOption("30");
  await fill("Approval note", "Initial release");
  await modal.locator("[name=confirm]").check();
  await save("Approve labels");
  const preview = page.locator("#work-paper");
  await expect(preview).toBeVisible();
  await expect(preview.locator(".mail-sheet")).toHaveCount(2);
  await expect(preview.locator(".ip-label")).toHaveCount(2);
  await expect(preview.locator(".mail-sheet").first().locator(".mail-cell").last()).toContainText(
    "EXAM-42",
  );
  await expect(preview.locator(".mail-sheet").last().locator(".mail-cell").first()).toContainText(
    "SCAN-ME-04",
  );
  await expect(preview).not.toContainText(
    /Fictional operator|A private record|EXPIRED|Initial release/,
  );
  await page.evaluate(() =>
    Promise.all([...document.querySelectorAll("#work-paper img")].map((i) => i.decode())),
  );
  await expect(preview.locator(".ip-label").first()).toBeInViewport();
  await shot("pack-label-sheet");
  const bytes = await page.pdf({
    preferCSSPageSize: true,
    ...(process.env.ENAMEL_EVIDENCE
      ? { path: join(process.env.ENAMEL_EVIDENCE, "pack-labels.pdf") }
      : {}),
  });
  expect(bytes.toString("latin1").match(/\/MediaBox\s*\[0 0 612 792\]/g)).toHaveLength(2);
  await page.evaluate(() => {
    window.countPrints = 0;
    window.print = () => window.countPrints++;
  });
  await click("Print");
  await expect.poll(() => page.evaluate(() => window.countPrints)).toBe(1);
  await click("Close preview");
  await expect(page.locator(".inst")).toContainText("First issue");
  await click("Prepare labels");
  await expect(modal.locator("[name=item_0]")).not.toBeChecked();
  await modal.locator("[name=item_0]").check();
  await fill("Approval note", "Replace torn label");
  await modal.locator("[name=confirm]").check();
  await click("Approve labels");
  await expect(page.locator("#form-error")).toContainText("already approved");
  await modal.locator("[name=reprint]").check();
  await save("Approve labels");
  await expect(preview.locator(".ip-label")).toHaveCount(1);
  await decide("held", release.id);
  await click("Print");
  await expect(preview).not.toBeVisible();
  await expect(page.locator("#notice")).toContainText("Refresh before printing");
  expect(await page.evaluate(() => window.countPrints)).toBe(1);
  expect((await api("state")).instrument_label_sheets).toHaveLength(2);
});
