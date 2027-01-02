const { test, expect } = require("./practice.cjs");
const { surgeryCase } = require("./surgery-fixture.cjs");
async function event(p, at, key, t, until) {
  const { click, fill, modal, save } = p;
  await click("Log event");
  await modal.getByRole("combobox", { name: "Event", exact: true }).selectOption(key);
  await fill("Local time", at(t));
  if (until) {
    await fill("Returned at", at(until));
    await fill("Event notes", "Team handoff period");
  }
  await modal.locator("[name=confirm]").check();
  await save("Sign event");
}
test("start a reviewed timeline, record separate procedure and anesthesia times and revise a break", async ({
  practice,
  page,
}) => {
  const { click, modal, fill, save, api, shot, button } = practice;
  const { at } = await surgeryCase(practice, page);
  await click("Team time out");
  await expect(modal).toContainText("External form");
  await fill("Review participants", "Team review");
  await fill("Local time", at("09:00"));
  await modal.locator("[name=reviewed]").check();
  await modal.locator("[name=confirm]").check();
  await save("Sign time out");
  await expect(button("Cancel case")).toHaveCount(0);
  await event(practice, at, "anesthesia_start", "09:01");
  await event(practice, at, "surgery_start", "09:02");
  await event(practice, at, "pause", "09:15", "09:22");
  await event(practice, at, "surgery_end", "09:40");
  await event(practice, at, "anesthesia_end", "09:42");
  await event(practice, at, "recovery", "09:45");
  const area = page.locator(".surgery-timing");
  await expect(area).toContainText("41 min");
  await expect(area).toContainText("38 min");
  await expect(area).toContainText("7 min");
  const pause = page.locator(".surgery-log li").filter({ hasText: "Attendance break" });
  await button("Correct", pause).click();
  await fill("Returned at", at("09:20"));
  await modal.locator("[name=reason]").fill("Reviewed original time");
  await modal.locator("[name=confirm]").check();
  await save("Sign correction");
  await expect(area).toContainText("5 min");
  await area.evaluate((el) => el.scrollIntoView());
  await shot("surgical-timeline");
  await click("Print surgical record");
  await expect(page.locator("#work-paper")).toContainText("Reviewed original time");
  await expect(page.locator("#work-paper")).toContainText("Team review");
  await click("Close preview");
  await button("Retract", pause).click();
  await fill("Reason for retraction", "Wrong entry");
  await modal.locator("[name=confirm]").check();
  await save("Sign retraction");
  await expect(area).toContainText("0 min");
  await expect(pause).toHaveCount(0);
  const s = await api("state");
  expect(s.surgery_cases[0].stage).toBe("recovery");
  expect(s.surgery_events).toHaveLength(10);
  expect(s.ledger).toHaveLength(0);
});
test("attendance controls availability, and another clinician's entry makes the open timeline stale", async ({
  practice,
  page,
}) => {
  const { api, click, modal, fill, button } = practice;
  const { start, a, time, at } = await surgeryCase(practice, page, { attended: false });
  await expect(button("Team time out")).toHaveCount(0);
  await expect(page.locator(".surgery-chart")).toContainText("Log attendance");
  await api("appointments/2/edit", { expected_appointment: a, status: "completed" });
  await start();
  await page.evaluate(() => load());
  await click("Log event");
  await modal.getByRole("combobox", { name: "Event", exact: true }).selectOption("surgery_start");
  await fill("Local time", at("09:03"));
  await modal.locator("[name=confirm]").check();
  await time(2, "note", "09:01");
  await click("Sign event");
  await expect(page.locator("#form-error")).toContainText("changed");
  await expect(modal.getByLabel("Local time")).toHaveValue(at("09:03"));
});
test("review the current timeline and prevent a conflicting correction on a small phone", async ({
  practice,
  page,
}) => {
  const { modal, button, fill, click, shot } = practice;
  const { time, at } = await surgeryCase(practice, page, { started: true });
  await time(2, "surgery_start", "09:07");
  await time(3, "surgery_end", "09:31");
  await page.evaluate(() => load());
  await page.setViewportSize({ width: 375, height: 760 });
  const row = page.locator(".surgery-log li").filter({ hasText: "Surgery ended" });
  await row.scrollIntoViewIfNeeded();
  await shot("mobile-surgical-timeline");
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
  await button("Correct", row).click();
  await fill("Local time", at("09:05"));
  await modal.locator("[name=reason]").fill("Example time");
  await modal.locator("[name=confirm]").check();
  await click("Sign correction");
  await expect(page.locator("#form-error")).toContainText("precedes");
});
