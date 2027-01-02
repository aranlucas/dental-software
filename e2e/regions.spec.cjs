"use strict";
const { test, expect } = require("./practice.cjs");
async function setup(p, page) {
  const add = (code) => p.api("office/sites", { code, name: `Office ${code}`, active: true });
  const east = await add("EAST"),
    west = await add("WEST");
  for (const [i, s] of [east, west].entries()) {
    await p.api("office/rooms", {
      room: `Room ${i + 1}`,
      site_id: s.id,
      effective: "2020-01-01",
      reason: "Room for demo",
    });
    await p.api("office/home", { patient_id: i ? 4 : 1, site_id: s.id, note: "Example" });
    await p.api("ledger", {
      kind: "charge",
      amount_cents: i ? 25000 : 12500,
      patient_id: i ? 4 : 1,
      description: "Private description",
    });
  }
  await p.api("ledger", {
    kind: "payment",
    amount_cents: 8250,
    patient_id: 1,
    description: "Private counter payment",
  });
  await p.api("ledger", {
    kind: "charge",
    amount_cents: 2500,
    patient_id: 7,
    description: "Another private description",
  });
  const today = (await p.api("state")).appointments[0].start.slice(0, 10);
  await p.api("operatories", { name: "Regional room", active: true });
  await p.api("office/rooms", {
    room: "Regional room",
    site_id: east.id,
    effective: "2020-01-01",
    reason: "Demo capacity",
  });
  await p.api("schedules", {
    provider: "Dr. Green",
    operatory: "Regional room",
    start: today + "T08:00",
    end: today + "T18:00",
    kind: "working",
  });
  await page.evaluate(() => load());
  await p.click("Reports");
  await p.click("Office comparison");
  const area = page.locator("#region-result");
  await expect(area.locator(".rcm-summary")).toContainText("$400.00");
  return { east, west, area, options: page.locator("#region-options") };
}
test("compare locations, review providers and chairs, and export a named reporting region without patient details", async ({
  practice: p,
  page,
}) => {
  const { area, options } = await setup(p, page);
  await expect(area.locator(".rcm-summary")).toContainText("$82.50");
  await expect(area.locator(".rg-item").first()).toContainText("Office WEST");
  await p.click("New region");
  await p.fill("Region name", "City offices");
  await p.modal.getByLabel("Office EAST").check();
  await p.modal.getByLabel("Office WEST").check();
  await p.modal.getByLabel(/reviewed the location/i).check();
  await p.save("Save region");
  await expect(area.locator(".rcm-summary")).toContainText("$375.00");
  await expect(area.locator(".rg-item")).toHaveCount(2);
  await p.shot("region-report");
  await p.click("Office EAST");
  const detail = page.locator("#rg-detail");
  await expect(detail).toContainText("Dr. Morgan");
  await expect(detail).toContainText("Regional room");
  await expect(detail).toContainText("10.00h");
  await p.click("Close detail");
  await p.click("Chair use");
  await expect(area.locator("table")).toContainText("10.00h");
  await p.click("Print comparison");
  await expect(page.locator("#work-paper")).toContainText("City offices");
  await expect(page.locator("#work-paper")).not.toContainText("Rivera");
  await p.click("Close preview");
  const pending = page.waitForEvent("download");
  await p.click("Export office totals");
  const text = await require("node:fs/promises").readFile(await (await pending).path(), "utf8");
  expect(text).toContain("Group total");
  expect(text).toContain('"375"');
  expect(text).not.toContain("Private");
  expect(text).not.toContain("Rivera");
  await options.getByLabel("Provider filter").selectOption("Dr. Morgan");
  await expect(p.button("Chair use", area)).toHaveCount(0);
  await p.click("Visits");
  await expect(area.locator("table")).toContainText("Group total");
  await options.getByLabel("Rank offices by").selectOption("scheduled");
  await expect(area.locator(".rg-ranks")).toContainText("Was 0");
  await p.click("Edit region");
  await p.modal.getByLabel("Office WEST").uncheck();
  await p.modal.getByLabel(/reviewed the location/i).check();
  await p.save("Save region");
  await expect(area.locator(".rg-item")).toHaveCount(1);
  await p.click("Archive region");
  await p.modal.getByRole("checkbox").check();
  await p.save("Archive selection");
  await expect(area.locator(".rg-item")).toHaveCount(3);
});
test("use an ad hoc office selection on a phone, recover after invalid dates and check for changed data before saving", async ({
  practice: p,
  page,
}) => {
  const { area, options } = await setup(p, page);
  await page.setViewportSize({ width: 390, height: 844 });
  await p.click("Choose offices");
  await p.modal.getByLabel("Office WEST").uncheck();
  await p.modal.getByLabel("Unassigned").uncheck();
  await p.click("Compare selected");
  await expect(area.locator(".rcm-summary")).toContainText("$125.00");
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
  await p.shot("region-report-phone");
  await options.getByRole("combobox", { name: "Comparison", exact: true }).selectOption("year");
  await options.getByLabel("Compare from").fill("2020-01-01");
  await expect(area).toContainText("366 days");
  await options.getByLabel("Date range").selectOption("today");
  await expect(area.locator(".rg-item")).toHaveCount(1);
  await p.api("ledger", {
    kind: "payment",
    amount_cents: 2175,
    patient_id: 1,
    description: "Update",
  });
  await p.click("Export office totals");
  await expect(page.locator("#notice")).toContainText("Refresh before saving");
  await p.click("Refresh");
  await expect(area.locator(".rcm-summary")).toContainText("$104.25");
});
