"use strict";
const { test, expect } = require("./practice.cjs");
const { sheetData } = require("./instrument-fixture.cjs");
async function start(p, page) {
  const data = await sheetData(p, page);
  await p.api("appointments/2/attendance", { action: "arrive", revision: 0 });
  await p.api("appointments/2/attendance", { action: "seat", revision: 1 });
  await page.evaluate(() => load());
  await p.click("Chart");
  await p.click("Instrument packs");
  await p.click("Scan packs");
  return data;
}
test("add two codes, review the visit, retract a scan and verify appointment and label links", async ({
  page,
  practice: p,
}) => {
  const { click, fill, save, button, modal, shot } = p;
  await start(p, page);
  await fill("Pack code", "exam-42");
  await modal.locator("#iv-code").press("Enter");
  await expect(button("Remove EXAM-42")).toBeVisible();
  await fill("Pack code", "EXAM-42");
  await click("Add code");
  await expect(page.locator("#form-error")).toContainText("already in the list");
  await fill("Pack code", "scan-me-04");
  await click("Review packs");
  await expect(modal.locator("#iv-review")).toContainText("Exam kit");
  await expect(modal.locator("#iv-review")).toContainText("Alex Rivera");
  await click("Remove EXAM-42");
  await expect(modal.locator("#iv-review")).toBeEmpty();
  await fill("Pack code", "EXAM-42");
  await click("Review packs");
  await fill("Private staff note", "Demo scanner check");
  await modal.locator("[name=confirm]").check();
  await shot("pack-confirm");
  await save("Sign pack record");
  await expect(button("Correct")).toHaveCount(2);
  await click("Print history");
  const preview = page.locator("#work-paper");
  await expect(preview).toContainText("SCAN-ME-04");
  await expect(preview).not.toContainText(/Jamie|Demo scanner check/);
  await click("Close preview");
  await button("Correct").first().click();
  await fill("Re-enter pack code", "EXAM-42");
  await fill("Private reason", "Incorrect scan");
  await modal.locator("[name=confirm]").check();
  await save("Retract link");
  await expect(page.locator(".inst")).toContainText("Superseded");
  await expect(page.locator(".inst")).toContainText("Retracted");
  await shot("pack-visit");
  await button("Load").first().click();
  await expect(page.locator(".inst")).toContainText("LOAD-101");
  await expect(button("Prepare labels")).toHaveCount(0);
  await click("Chart");
  await click("Instrument packs");
  await button("Visit").first().click();
  await expect(page.locator(".cal-detail")).toContainText("Alex Rivera");
  await click("Instrument packs");
  await page.setViewportSize({ width: 375, height: 845 });
  await shot("pack-visit-phone");
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(375);
});
test("prevent expired codes and stale reviewed packs after a concurrent hold", async ({
  page,
  practice: p,
}) => {
  const { release, decide } = await start(p, page);
  await p.fill("Pack code", "EXPIRED");
  await p.click("Review packs");
  await expect(page.locator("#form-error")).toContainText("expired");
  await p.click("Remove EXPIRED");
  await p.fill("Pack code", "EXAM-42");
  await p.click("Review packs");
  await p.modal.locator("[name=confirm]").check();
  await decide("held", release.id);
  await p.click("Sign pack record");
  await expect(page.locator("#form-error")).toContainText("on hold");
  expect((await p.api("state")).instrument_pack_events).toEqual([]);
});
