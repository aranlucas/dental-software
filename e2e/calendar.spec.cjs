"use strict";
const { test, expect } = require("./practice.cjs");
test("move an appointment between rooms, review an undo, resize and retain the patient", async ({
  page,
  practice,
}) => {
  const { click, button, fill, save, modal, api, shot } = practice;
  const initial = (await api("state")).appointments[0];
  await click("Chair view");
  const alex = page.locator('[data-card="2"]');
  await expect(alex).toHaveCount(1);
  await shot("visual-calendar");
  await alex.dragTo(button("Start booking Room 2 at 08:00"));
  await expect(modal).toContainText("Review calendar change");
  await expect(modal).toContainText("08:00");
  await expect(modal).toContainText("Room 2");
  await expect(modal).toContainText("08:45");
  expect((await api("state")).appointments[0]).toEqual(initial);
  await shot("visual-move");
  await modal.getByLabel(/I checked the patient/).check();
  await save("Confirm move");
  const moved = (await api("state")).appointments[0];
  expect(moved.operatory).toBe("Room 2");
  expect(moved.start).toBe(initial.start.slice(0, 10) + "T08:00");
  await click("Review undo");
  await expect(modal).toBeVisible();
  await expect(modal.locator(".cal-compare").last()).toContainText("Room 1");
  await modal.getByLabel(/I checked the patient/).check();
  await save("Confirm move");
  const restored = (await api("state")).appointments[0];
  expect(restored.start).toBe(initial.start);
  expect(restored.operatory).toBe(initial.operatory);
  await click("Move or resize");
  await fill("Length (minutes)", "50");
  await click("Preview change");
  await expect(modal).toContainText("Review calendar change");
  await expect(modal).toContainText("09:50");
  await modal.getByLabel(/I checked the patient/).check();
  await save("Confirm move");
  const result = await api("state");
  expect(result.appointments[0].end).toBe(initial.start.slice(0, 10) + "T09:50");
  expect(result.ledger).toHaveLength(0);
  await click("Pick up");
  const cell = button("Move visit to Room 1 at 08:00");
  await cell.focus();
  await page.keyboard.press("ArrowRight");
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("Enter");
  await expect(modal).toContainText("08:15");
  await expect(modal).toContainText("Room 2");
  await button("Cancel", modal).click();
  await click("Cancel move");
  await expect(alex).toContainText("09:00");
});
test("save a shared view, mask patient details, switch to a week and show a dated blockout", async ({
  page,
  practice,
}) => {
  const { click, fill, modal, save, shot, api } = practice;
  const date = await page.evaluate(() => dayOffset(localDate(), 2));
  await click("Chair view");
  await click("View settings");
  await modal.getByLabel("Group by").selectOption("providers");
  await modal.getByLabel("Use initials", { exact: false }).check();
  await fill("Save as a shared view (optional)", "Provider coverage");
  await save("Apply view");
  await expect(page.locator(".chair-card")).toHaveCount(4);
  await expect(page.locator(".chair-scroll")).not.toContainText("Alex Rivera");
  await expect(page.locator(".chair-scroll")).not.toContainText("Hygiene visit");
  await expect(page.locator(".cal-column")).toHaveCount(1);
  await click("Print view");
  await expect(page.locator("#work-paper")).not.toContainText("Alex Rivera");
  await click("Close preview");
  await page.locator("#cal-mode").selectOption("week");
  await expect(page.locator(".cal-column")).toHaveCount(7);

  await click("Focus view");
  await expect(page.locator("aside")).not.toBeVisible();
  await expect(page.locator(".cal-column")).toHaveCount(7);
  await expect(page.locator("#content")).not.toContainText("Alex Rivera");
  await shot("visual-week");

  await page.keyboard.press("Escape");
  await expect(page.locator("aside")).toBeVisible();
  const state = await api("state");
  await page.locator("#cal-saved").selectOption(String(state.calendar_views[0].id));
  await expect(page.locator("#cal-mode")).toHaveValue("providers");
  await page.locator("#cal-mode").selectOption("rooms");
  await fill("Calendar date", date);
  await page.locator("#cal-intent").selectOption("block");
  await click("Block time for Room 1 at 08:00");
  await fill("Reason for block", "Staff meeting");
  await save("Save blockout");
  await expect(page.locator(".cal-block").first()).toContainText("Staff meeting");
  await shot("visual-block");
  await page.locator(".cal-block").first().click();
  await modal.getByLabel(/Reopen this time/).check();
  await save("Remove blockout");
  await expect(page.locator(".cal-block")).toHaveCount(0);
  expect((await api("state")).schedules[0].status).toBe("inactive");
  await page.setViewportSize({ width: 390, height: 844 });
  await expect(page.locator(".chair-scroll")).toBeVisible();
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
  await shot("visual-phone");
});
