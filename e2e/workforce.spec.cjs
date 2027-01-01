"use strict";
const { test, expect } = require("./practice.cjs");
test("clock punches, approve a missed shift with a break, lock a card and export it", async ({
  page,
  practice,
}) => {
  const { click, fill, modal, save, shot, button } = practice;
  await click("Inbox");
  await click("Time clock");
  await click("Clock in");
  await save("Confirm clock in");
  await click("Start break");
  await save("Confirm start break");
  await expect(page.locator(".wf-clock")).toContainText("On unpaid break");
  await click("End break");
  await save("Confirm end break");
  await click("Clock out");
  await save("Confirm clock out");
  await expect(page.locator(".wf-clock")).toContainText("Clocked out");
  await click("Last week");
  await click("Add missed shift");
  const day = (await modal.locator("[name=start]").inputValue()).slice(0, 10);
  await click("Add break");
  await fill("Break start", day + "T12:00");
  await fill("Break end", day + "T12:30");
  await fill("Reason for correction", "Missed entry");
  await save("Send for review");
  await page.locator("summary").filter({ hasText: "requested" }).click();
  await click("Approve");
  await fill("Review note", "Matched staff log");
  await save("Approve request");
  await expect(page.locator(".rcm-summary")).toContainText("8h 30m");
  await shot("clock");
  await click("Manage");
  await click("Time cards");
  await click("Submit card");
  await modal.getByRole("checkbox").check();
  await save("Submit for approval");
  await page.locator("summary").filter({ hasText: "submitted" }).click();
  await click("Approve card");
  await fill("Base hourly rate ($)", "20");
  await fill("Premium work minutes", "30");
  await fill("Premium hourly rate ($)", "30");
  await expect(page.locator("#wf-estimate")).toHaveText("Estimated gross · $175.00");
  await fill("Decision note", "Reviewed fictional time card");
  await modal.getByRole("checkbox").check();
  await save("Approve time card");
  await expect(page.getByText(/Overlaps approved card/)).toBeVisible();
  await expect(button("Correct")).toHaveCount(0);
  const [download] = await Promise.all([
    page.waitForEvent("download"),
    click("Export approved cards"),
  ]);
  const text = require("node:fs").readFileSync(await download.path(), "utf-8");
  expect(text).toContain('"175"');
  expect(text).toContain("Practice Admin");
  await page
    .locator("summary")
    .filter({ hasText: /8h 30m.*approved/ })
    .click();
  await click("Print card");
  await expect(page.locator("#work-paper")).toContainText("$175.00");
  await shot("time-card");
  await click("Close preview");
  await click("Staff schedule");
  await click("Schedule a shift");
  await fill("Assignment", "Front desk");
  await save("Save shift");
  await expect(page.locator(".wf-shift")).toContainText("Front desk");
  await shot("coverage");
  await page.setViewportSize({ width: 390, height: 844 });
  await shot("coverage-mobile");
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
  await page.locator(".wf-shift button").click();
  await fill("Cancellation note", "Schedule changed");
  await save("Cancel assignment");
  await expect(page.getByText(/No assignments in this week/)).toBeVisible();
});
