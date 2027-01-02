"use strict";
const { test, expect } = require("./practice.cjs");
async function sites(p, page) {
  const office = (code) => p.api("office/sites", { name: `Clinic ${code}`, code, active: true });
  const west = await office("WEST"),
    east = await office("EAST");
  await page.evaluate(() => load());
  async function choose(s) {
    await page.getByRole("button", { name: /^Switch office,/ }).click();
    await p.modal.getByLabel("Working location").selectOption(String(s.id));
    await p.click("Use location");
    await expect(p.modal).toBeHidden();
  }
  return { west, east, choose };
}
test("clock in at the selected location and retain it through an office switch, break and clock-out", async ({
  practice: p,
  page,
}) => {
  const { west, east, choose } = await sites(p, page);
  await choose(west);
  await p.click("Inbox");
  await p.click("Time clock");
  await p.click("Clock in");
  await expect(p.modal.getByLabel("Work office")).toHaveValue(String(west.id));
  await p.save("Confirm clock in");
  await choose(east);
  await expect(page.locator(".wf-clock")).toContainText("Clinic WEST");
  await p.click("Start break");
  await expect(p.modal).toContainText("Clinic WEST");
  await p.save("Confirm start break");
  await p.click("End break");
  await p.save("Confirm end break");
  await p.click("Clock out");
  await p.save("Confirm clock out");
  await p.click("Details");
  await expect(page.locator("#work-paper")).toContainText("Clinic WEST");
  await p.click("Close preview");
  await p.click("Clock in");
  await expect(p.modal.getByLabel("Work office")).toHaveValue(String(east.id));
  await p.click("Cancel");
});
test("approve a missed shift, group the actual time by office and filter or export the result without notes", async ({
  practice: p,
  page,
}) => {
  const { west, east } = await sites(p, page);
  await p.click("Inbox");
  await p.click("Time clock");
  await p.click("Last week");
  await p.click("Add missed shift");
  const day = (await p.modal.locator("[name=start]").inputValue()).slice(0, 10);
  await p.modal.getByLabel("Work office").selectOption(String(west.id));
  await p.click("Add break");
  await p.fill("Break start", day + "T12:00");
  await p.fill("Break end", day + "T12:30");
  await p.fill("Reason for correction", "Private payroll note");
  await p.save("Send for review");
  await page.locator("summary").filter({ hasText: "requested" }).click();
  await expect(page.locator(".work-options")).toContainText("Clinic WEST");
  await p.click("Approve");
  await p.fill("Review note", "Review only");
  await p.save("Approve request");
  await p.click("Manage");
  await p.click("Hours by office");
  const area = page.locator("#office-labor");
  await area.getByLabel("Report from").fill(day);
  await area.getByLabel("Report through").fill(day);
  await expect(area.locator("table")).toContainText("Clinic WEST");
  await expect(area.locator("table")).toContainText("8h 30m 00s");
  await expect(area).not.toContainText("Private payroll note");
  await p.shot("labor-summary");
  await area.getByRole("combobox", { name: "Office filter" }).selectOption(String(east.id));
  await expect(area).toContainText("No shifts");
  await area.getByRole("combobox", { name: "Office filter" }).selectOption(String(west.id));
  await area.getByLabel("Group hours by").selectOption("day");
  await p.click("Print hours by office");
  await expect(page.locator("#work-paper")).toContainText(day);
  await p.click("Close preview");
  const wait = page.waitForEvent("download");
  await p.click("Export office hours");
  const output = await wait;
  const text = await require("node:fs/promises").readFile(await output.path(), "utf8");
  expect(text).toContain("Clinic WEST");
  expect(text).toContain("30600");
  expect(text).not.toContain("Private payroll note");
  await page.setViewportSize({ width: 390, height: 820 });
  await expect(area.locator("table")).toContainText("Clinic WEST");
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
  await p.shot("labor-phone");
});
test("a roster shift carries its office separately from its room or assignment note", async ({
  page,
  practice: p,
}) => {
  const { east } = await sites(p, page);
  await p.click("Manage");
  await p.click("Staff schedule");
  await p.button("Add").first().click();
  await p.modal.getByLabel("Work office").selectOption(String(east.id));
  await p.fill("Assignment", "Reception");
  await p.fill("Location", "Welcome desk");
  await p.save("Save shift");
  await expect(page.locator(".wf-shift")).toContainText("Clinic EAST · Welcome desk");
  await p.click("Print roster");
  await expect(page.locator("#work-paper")).toContainText("Clinic EAST");
  await p.click("Close preview");
  await p.click("Hours by office");
  await expect(page.locator("#office-labor table")).toContainText("9h 00m 00s");
});
