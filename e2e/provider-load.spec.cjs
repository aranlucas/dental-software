"use strict";
const { test, expect } = require("./practice.cjs");
async function setup(p, page) {
  const date = await page.evaluate(() => dayOffset(localDate(), 3));
  const clinic = await p.api("office/sites", { code: "EAST", name: "East practice", active: true });
  async function chair(operatory, provider) {
    await p.api("operatories", { name: operatory, active: true });
    await p.api("office/rooms", {
      site_id: clinic.id,
      room: operatory,
      effective: date,
      reason: "First assignment",
    });
    await p.api("schedules", {
      provider,
      operatory,
      start: date + "T09:00",
      end: date + "T13:00",
      kind: "working",
      status: "active",
      reason: "Private hours",
    });
  }
  await chair("Suite A", "Dr. Lane");
  await chair("Suite B", "Dr. Lane");
  await chair("Hygiene chair", "Cameron");
  await p.api("appointments", {
    patient_id: 4,
    provider: "Dr. Lane",
    secondary_provider: "Cameron",
    is_hygiene: true,
    operatory: "Hygiene chair",
    start: date + "T09:00",
    end: date + "T10:00",
    status: "scheduled",
    reason: "Private visit",
    time_locked: true,
    pattern: "XXXXXXXXXXXX",
    pattern_secondary: "XX//////////",
  });
  await page.evaluate(() => load());
  await p.click("Reports");
  await p.click("Provider workload");
  const form = page.locator("#provider-load-controls"),
    report = page.locator("#provider-report");
  await form.getByLabel("Workload office").selectOption(String(clinic.id));
  await expect(report.locator(".rcm-summary")).toContainText("8h 00m");
  return { report, date, form, clinic };
}
test("review the visiting dentist's time once across chairs and find staffed appointments in a gap", async ({
  page,
  practice: p,
}) => {
  const { report, date, form, clinic } = await setup(p, page);
  await p.click("Visit time");
  await expect(
    report.locator("table").first().getByRole("row").filter({ hasText: "Dr. Lane" }),
  ).toContainText("0h 10m");
  await expect(
    report.locator("table").first().getByRole("row").filter({ hasText: "Cameron" }),
  ).toContainText("1h 00m");
  await p.shot("load-hours");
  await form.getByRole("combobox", { name: "Provider name", exact: true }).selectOption("Dr. Lane");
  await expect(report.locator(".rcm-summary")).toContainText("3h 50m");
  await p.click("Coverage");
  await p.click("Check openings");
  const search = page.locator("#co-search");
  await expect(search.getByLabel("From date")).toHaveValue(date);
  await expect(search.getByLabel("Earliest start")).toHaveValue("09:10");
  await expect(search.getByLabel("Finish by")).toHaveValue("13:00");
  await expect(search.locator("[name=site][value='" + clinic.id + "']")).toBeChecked();
  await expect(search.getByLabel("Treating provider")).toHaveValue("Dr. Lane");
  await expect(page.locator("#co-results")).toContainText("09:10–09:40");
  await p.button("Book opening", page.locator("#co-results")).first().click();
  await p.modal.locator('[name="reason"]').fill("Workload review booking");
  await p.save();
  const booking = (await p.api("state")).appointments.at(-1);
  expect(booking).toMatchObject({
    start: date + "T09:10",
    end: date + "T09:40",
    patient_id: 1,
    provider: "Dr. Lane",
  });
  await p.click("Reports");
  await p.click("Provider workload");
  await expect(report.locator(".rcm-summary")).toContainText("3h 20m");
});
test("inspect staff aggregates on mobile, print and export free time without appointment details", async ({
  page,
  practice: p,
}) => {
  const { report, form, date } = await setup(p, page);
  await form.getByLabel("Group time by").selectOption("day");
  await p.click("Production");
  await expect(report).toContainText("posted provider");
  await page.setViewportSize({ width: 390, height: 840 });
  await p.shot("load-hours-phone");
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
  await p.click("Print workload");
  const print = page.locator("#work-paper");
  await expect(print).toContainText("East practice");
  await expect(print).not.toContainText("Private visit");
  await p.click("Close preview");
  for (const [label, expected] of [
    ["Export workload", "Net production USD"],
    ["Export free times", "09:10"],
  ]) {
    const d = page.waitForEvent("download");
    await p.click(label);
    const text = await require("node:fs/promises").readFile(await (await d).path(), "utf8");
    expect(text).toContain(date);
    expect(text).toContain(expected);
    expect(text).not.toContain("Private");
    expect(text).not.toContain("Chen");
  }
  await p.api("tasks", { title: "Staff update", status: "open", due_date: date });
  await p.click("Export workload");
  await expect(page.locator("#notice")).toContainText("Refresh the workload");
});
