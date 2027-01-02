"use strict";
const { test, expect } = require("./practice.cjs");
async function setup(p, page) {
  const [first, target] = await page.evaluate(() => [3, 10].map((n) => dayOffset(localDate(), n)));
  const room = "Surgery",
    provider = "Dr. Lane";
  await p.api("operatories", { name: room, active: true });
  const office = await p.api("office/sites", { code: "WEST", name: "West Wing", active: true });
  await p.api("office/rooms", { room, site_id: office.id, effective: first, reason: "Open" });
  const add = (date, from, to, kind = "working", reason = "Provider hours") =>
    p.api("schedules", {
      operatory: room,
      provider,
      start: date + "T" + from,
      end: date + "T" + to,
      status: "active",
      kind,
      reason,
    });
  await add(first, "08:00", "12:00");
  await add(first, "13:00", "17:00");
  await add(first, "15:00", "16:00", "block", "Records");
  await page.evaluate(() => load());
  await p.click("Manage");
  await p.click("Provider hours");
  const area = page.locator("#hours-provider");
  await area.getByLabel("Starting date").fill(first);
  await expect(area.locator(".hours-grid")).toContainText("Records");
  return { first, target, area, add, provider, room };
}
async function sign(p) {
  await p.modal.getByRole("textbox", { name: "Publication reason" }).fill("Open the next week");
  await p.modal.getByLabel("I checked the copied dates and hours.").check();
}
test("repeat seven days of hours, verify split shifts and a block, then restore the original calendar", async ({
  practice: p,
  page,
}) => {
  const { first, target, area } = await setup(p, page);
  await area.getByRole("combobox", { name: "Provider filter" }).selectOption("Dr. Lane");
  await p.click("Copy hours");
  await expect(p.modal.getByLabel("Copy from")).toHaveValue(first);
  await expect(p.modal.getByLabel("First target date")).toHaveValue(target);
  await p.fill("Number of copies", "2");
  await p.modal.getByLabel("Include blockouts").check();
  await p.click("Review copy");
  await expect(p.modal).toContainText("6 intervals to add");
  await expect(p.modal).toContainText("3 weekly patterns");
  await sign(p);
  await p.save("Publish hours");
  await expect(area.locator(".hours-grid")).toContainText("Records");
  await expect(area.getByLabel("Starting date")).toHaveValue(target);
  await expect(area.locator(".hours-tile")).toHaveCount(3);
  await p.shot("hours-published");
  await p.click("Print hours");
  await expect(page.locator("#work-paper")).toContainText("West Wing");
  await p.click("Close preview");
  const event = page.waitForEvent("download");
  await p.click("Export hours");
  expect((await event).suggestedFilename()).toContain("provider-hours");
  await p.click("Next");
  await expect(area.locator(".hours-tile")).toHaveCount(3);
  await p.click("Undo copy");
  await p.fill("Reason for undo", "Hours revised");
  await p.modal.getByLabel(/undo this entire copy/).check();
  await p.save("Undo published hours");
  await expect(area).toContainText("Undone");
  await expect(area.locator(".hours-tile")).toHaveCount(0);
  expect((await p.api("state")).schedules).toHaveLength(3);
});
test("a concurrent schedule edit changes the review, fill skips one date, and replacement needs acknowledgement on a phone", async ({
  practice: p,
  page,
}) => {
  const { target, area, add } = await setup(p, page);
  await page.setViewportSize({ width: 390, height: 844 });
  await p.click("Copy hours");
  await p.click("Review copy");
  await sign(p);
  await add(target, "08:00", "10:00", "working", "Old hours");
  await p.click("Publish hours");
  await expect(page.locator("#form-error")).toContainText("Calendar changed");
  await p.click("Review copy");
  await expect(p.modal).toContainText("No hours can be added");
  await expect(p.button("Publish hours")).toBeDisabled();
  await p.modal.getByRole("combobox", { name: "Existing hours" }).selectOption("replace");
  await p.click("Review copy");
  await expect(p.modal).toContainText("1 to replace");
  await expect(p.modal.locator("#hours-result")).toContainText("Old hours");
  await expect(p.modal.getByLabel("Publication reason")).toHaveValue("Open the next week");
  await p.modal.getByLabel(/hours that will be replaced/).check();
  await p.shot("hours-replacement-phone");
  expect(await p.modal.evaluate((el) => el.scrollWidth - el.clientWidth)).toBeLessThanOrEqual(1);
  await sign(p);
  await p.save("Publish hours");
  await expect(area.locator(".hours-tile")).toHaveCount(2);
  await expect(area).not.toContainText("Old hours");
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
});
test("a patient booked after publication prevents undo without exposing patient data in the calendar", async ({
  practice: p,
  page,
}) => {
  const { target, room, provider, area } = await setup(p, page);
  await p.click("Copy hours");
  await p.click("Review copy");
  await sign(p);
  await p.save("Publish hours");
  await p.api("appointments", {
    patient_id: 4,
    provider,
    operatory: room,
    start: target + "T09:00",
    end: target + "T10:00",
    reason: "Personal reason",
  });
  await p.click("Undo copy");
  await p.fill("Reason for undo", "Check hours");
  await p.modal.getByLabel(/undo this entire copy/).check();
  await p.click("Undo published hours");
  await expect(page.locator("#form-error")).toContainText("existing appointment");
  await p.click("Cancel");
  await expect(area).not.toContainText("Jamie Chen");
  await expect(area).not.toContainText("Personal reason");
  expect((await p.api("state")).schedule_copy_reversals).toHaveLength(0);
});
