"use strict";
const { test, expect } = require("./practice.cjs");
async function setup(p, page) {
  const date = await page.evaluate(() => dayOffset(localDate(), 6));
  const office = await p.api("office/sites", { name: "South Office", code: "SOUTH", active: true });
  await p.api("office/rooms", {
    site_id: office.id,
    room: "Room 2",
    effective: date,
    reason: "New location",
  });
  const book = () =>
    p.api("appointments", {
      patient_id: 4,
      provider: "Dr. Morgan",
      operatory: "Room 2",
      start: date + "T09:00",
      end: date + "T09:45",
      reason: "Private visit reason",
      status: "scheduled",
    });
  await page.evaluate(() => load());
  await p.click("Closures");
  return { office, date, book };
}
async function edit(p, office, date, all = false) {
  await p.click("New closure");
  await p.modal.getByLabel("Close at").selectOption(String(office.id));
  await p.fill("Calendar label", "Training");
  await p.fill("First day", date);
  await p.fill("Last day", date);
  if (!all) {
    await p.modal.getByRole("combobox", { name: "Hours", exact: true }).selectOption("part");
    await p.fill("Start on first day", "08:30");
    await p.fill("End on last day", "10:00");
  }
}
async function approve(p) {
  await expect(p.modal.locator("#closure-review")).toContainText("Training");
  await p.fill("Reason for change", "Office meeting");
  await p.modal.getByLabel(/I reviewed the/).check();
}
test("keep a scheduled visit visible, move it from the closures worklist and review the block from Chair view", async ({
  practice: p,
  page,
}) => {
  const { office, date, book } = await setup(p, page);
  const old = await book();
  await edit(p, office, date);
  await p.click("Review dates");
  const impact = p.modal.locator("#closure-review");
  await expect(impact).toContainText("1 booked visit");
  await expect(impact).not.toContainText("Private visit reason");
  await approve(p);
  await p.modal.getByLabel(/I will follow up/).check();
  await p.save("Save closure");
  const list = page.locator(".closure-board");
  await expect(list).toContainText("Jamie Chen");
  await p.shot("closures-review");
  await p.click("Inbox");
  await p.click("My work");
  await expect(page.locator("#wd-result")).toContainText(`Review visit #${old.id}`);
  await p.click("Schedule");
  await p.click("Closures");
  await p.click("Reschedule");
  await p.modal.getByLabel("Start", { exact: true }).fill(date + "T11:00");
  await p.modal.getByLabel("End", { exact: true }).fill(date + "T11:45");
  await p.save();
  await expect(list).not.toContainText("Jamie Chen");
  await p.click("Chair view");
  await p.fill("Calendar date", date);
  const block = page.locator(".cal-block").filter({ hasText: "Training" });
  await expect(block).toHaveCount(1);
  await block.click();
  const paper = page.locator("#work-paper");
  await expect(paper).toContainText("Still affected · 0");
  await expect(paper).toContainText("Visits when entered · 1");
  await p.click("Closures list");
  await expect(list).toContainText("Training");
  await p.click("Print dates");
  await expect(paper).not.toContainText("Jamie Chen");
  await p.click("Close preview");
  expect((await p.api("state")).appointments.at(-1).start).toBe(date + "T11:00");
});
test("review yearly holidays, reopen one occurrence on a phone and keep the later dates closed", async ({
  practice: p,
  page,
}) => {
  const { office } = await setup(p, page);
  await page.setViewportSize({ width: 390, height: 830 });
  await edit(p, office, "2095-07-09", true);
  await p.modal.getByLabel("Repeat each year").selectOption("3");
  await p.click("Review dates");
  await approve(p);
  await expect(p.modal).toContainText("2097-07-09");
  await p.save("Save closure");
  await expect(p.button("Reopen")).toHaveCount(3);
  await p.button("Reopen").first().click();
  await p.click("Review dates");
  await approve(p);
  await p.shot("reopen-phone");
  expect(await p.modal.evaluate((el) => el.scrollWidth - el.clientWidth)).toBeLessThanOrEqual(1);
  await p.save("Reopen dates");
  const list = page.locator(".closure-board");
  await expect(list).toContainText("Reopened");
  await expect(p.button("Reopen")).toHaveCount(2);
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
  await p.button("Reopen").first().click();
  await p.modal.getByLabel("Dates to reopen").selectOption("rest");
  await p.click("Review dates");
  await approve(p);
  await p.save("Reopen dates");
  await expect(p.button("Reopen")).toHaveCount(0);
  expect((await p.api("state")).office_reopenings.map((x) => x.released)).toEqual([[0], [1, 2]]);
});
test("a late booking invalidates an empty review and editing the draft requires another check", async ({
  practice: p,
  page,
}) => {
  const { office, date, book } = await setup(p, page);
  await edit(p, office, date);
  await p.click("Review dates");
  await approve(p);
  await book();
  await p.click("Save closure");
  await expect(page.locator("#form-error")).toContainText("Review the schedule again");
  await p.click("Review dates");
  await expect(p.modal).toContainText("1 booked visit");
  await expect(p.modal.getByLabel("Reason for change")).toHaveValue("Office meeting");
  await p.fill("Start on first day", "09:45");
  await expect(p.button("Save closure")).toBeDisabled();
  await p.click("Review dates");
  await expect(p.modal).toContainText("0 booked visits");
  await approve(p);
  await p.save("Save closure");
  expect((await p.api("state")).office_closures[0].retained_visits).toEqual([]);
});
test("a practice closure includes unassigned rooms while an office filter narrows the follow-up list", async ({
  practice: p,
  page,
}) => {
  const { office, date, book } = await setup(p, page);
  await book();
  await p.api("appointments", {
    patient_id: 7,
    provider: "Dr. Gray",
    operatory: "Room 1",
    start: date + "T09:00",
    end: date + "T09:45",
    reason: "Other visit",
  });
  await p.click("New closure");
  await p.fill("Calendar label", "Training");
  await p.fill("First day", date);
  await p.fill("Last day", date);
  await p.click("Review dates");
  await approve(p);
  await p.modal.getByLabel(/I will follow up/).check();
  await p.save("Save closure");
  const board = page.locator(".closure-board");
  await expect(board).toContainText("Sam Taylor");
  await expect(board).toContainText("Jamie Chen");
  await board.getByRole("combobox", { name: "Office filter" }).selectOption(String(office.id));
  await expect(board).not.toContainText("Sam Taylor");
  await expect(board).toContainText("Jamie Chen");
  await p.click("New closure");
  await expect(p.modal.getByRole("combobox", { name: "Close at" })).toHaveValue(String(office.id));
  await p.click("Cancel");
  await p.click("Clear filters");
  await expect(board).toContainText("Sam Taylor");
});
