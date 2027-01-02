"use strict";
const { test, expect } = require("./practice.cjs");
async function setup(p, page) {
  const date = await page.evaluate(() => dayOffset(localDate(), 4));
  const site = async (name, room) => {
    const o = await p.api("office/sites", { name: name + " Office", code: name, active: true });
    await p.api("office/rooms", { room, site_id: o.id, effective: date, reason: "First use" });
    return o;
  };
  const east = await site("EAST", "Room 1"),
    west = await site("WEST", "Room 2");
  const book = (id, room, start, end, doctor = "Dr. Lane") =>
    p.api("appointments", {
      patient_id: id,
      operatory: room,
      provider: doctor,
      start: date + "T" + start,
      end: date + "T" + end,
      status: "scheduled",
      reason: "Private encounter",
    });
  await book(4, "Room 1", "08:30", "09:00");
  await page.evaluate(() => load());
  await p.click("Manage");
  await p.click("Offices");
  return { east, west, date, book };
}
async function check(p, page, n) {
  await p.fill("Travel time (minutes)", String(n));
  await p.click("Check conflicts");
  await expect(page.locator("#travel-review")).toContainText("No existing bookings");
  await p.fill("Reason for change", "Shuttle ride");
  await p.modal
    .getByLabel("I reviewed both offices and the travel time in each direction.")
    .check();
}
test("review a travel interval, prevent a conflicting booking and clear the rule with reversible history", async ({
  page,
  practice: p,
}) => {
  const { date } = await setup(p, page);
  await p.click("Set travel time");
  await check(p, page, 30);
  await p.save("Save travel time");
  await expect(page.locator("#content")).toContainText("30 minutes");
  await p.click("Travel history");
  await expect(page.locator("#work-paper")).toContainText("Shuttle ride");
  await p.click("Close preview");
  const v = {
    patient_id: 1,
    start: date + "T09:15",
    end: date + "T09:45",
    provider: "Dr. Lane",
    operatory: "Room 2",
    reason: "Fictional exam",
  };
  const refused = await p.api("appointments", v, "POST", 409);
  expect(refused.error).toContain("30 minutes");
  await p.click("Schedule");
  await p.click("Compare openings");
  await page.locator(".travel-info summary").click();
  await expect(page.locator(".travel-info")).toContainText("30 minutes");
  await p.click("Manage");
  await p.click("Offices");
  await p.click("Edit travel time");
  await check(p, page, 0);
  await p.save("Save travel time");
  await p.api("appointments", v, "POST", 201);
  const after = await p.api("state");
  expect(after.office_travel_rules.map((r) => r.minutes)).toEqual([30, 0]);
  expect(after.ledger).toEqual([]);
});
test("a new appointment invalidates a travel interval, shows the two rooms without patient details and permits an exact fit", async ({
  page,
  practice: p,
}) => {
  const { book } = await setup(p, page);
  await page.setViewportSize({ width: 390, height: 820 });
  await p.click("Set travel time");
  await check(p, page, 30);
  await book(1, "Room 2", "09:20", "10:00");
  await p.click("Save travel time");
  await expect(page.locator("#form-error")).toContainText("held times");
  await expect(p.modal.getByLabel("Reason for change")).toHaveValue("Shuttle ride");
  await p.click("Check conflicts");
  const review = page.locator("#travel-review");
  await expect(review).toContainText("1 conflict");
  await expect(review).toContainText("Room 1");
  await expect(review).toContainText("Room 2");
  await expect(review).not.toContainText("Private encounter");
  await expect(review).not.toContainText("Alex Rivera");
  await expect(p.button("Save travel time", p.modal)).toBeDisabled();
  await review.scrollIntoViewIfNeeded();
  await p.shot("travel-conflict-phone");
  expect(await p.modal.evaluate((el) => el.scrollWidth - el.clientWidth)).toBeLessThanOrEqual(1);
  await p.fill("Travel time (minutes)", "20");
  await p.click("Check conflicts");
  await expect(p.modal.getByLabel("Reason for change")).toHaveValue("Shuttle ride");
  await expect(
    p.modal.getByLabel("I reviewed both offices and the travel time in each direction."),
  ).not.toBeChecked();
  await p.modal
    .getByLabel("I reviewed both offices and the travel time in each direction.")
    .check();
  await p.save("Save travel time");
  expect((await p.api("state")).office_travel_rules[0].minutes).toBe(20);
});
test("change either office after review to invalidate the check, and release a cancelled dialog for future editing", async ({
  page,
  practice: p,
}) => {
  const { east } = await setup(p, page);
  await p.click("Set travel time");
  await check(p, page, 10);
  await p.modal.getByLabel("Second office").selectOption(String(east.id));
  await expect(p.button("Save travel time", p.modal)).toBeDisabled();
  await p.click("Check conflicts");
  await expect(p.modal).toContainText("two different offices");
  await p.click("Cancel");
  await p.click("New location");
  await expect(p.button("Save location", p.modal)).toBeEnabled();
  expect((await p.api("state")).office_travel_rules).toHaveLength(0);
});
test("a response received after cancel cannot disable saving an unrelated location", async ({
  page,
  practice: p,
}) => {
  const { book } = await setup(p, page);
  await book(1, "Room 2", "09:05", "09:30");
  await p.click("Set travel time");
  let release, ready;
  const wait = new Promise((resolve) => (release = resolve));
  const sent = new Promise((resolve) => (ready = resolve));
  await page.route("**/api/office/travel/review", async (route) => {
    const response = await route.fetch();
    ready();
    await wait;
    await route.fulfill({ response });
  });
  await p.click("Check conflicts");
  await sent;
  await p.click("Cancel");
  await p.click("New location");
  const finished = page.waitForResponse((r) => r.url().endsWith("office/travel/review"));
  release();
  await finished;
  await expect(p.button("Save location", p.modal)).toBeEnabled();
  await p.fill("Location code", "South");
  await p.modal.getByLabel("Display name", { exact: true }).fill("New South Clinic");
  await p.save("Save location");
  expect((await p.api("state")).office_travel_rules).toHaveLength(0);
});
