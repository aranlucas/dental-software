"use strict";
const { test, expect } = require("./practice.cjs");
async function edit(practice, channel = "phone") {
  const { click, fill, modal, button } = practice;
  await click("Edit rules");
  await click("Add rule");
  await fill("Rule name", channel ? "Call desk" : "First available");
  await modal.getByLabel("Channel").selectOption(channel);
  await modal.getByLabel("Practice Admin").check();
  await fill("Days until first review", "2");
  await button("Add to draft", modal).click();
  await expect(modal).not.toBeVisible();
}
async function publish(practice) {
  const { click, fill, save, modal } = practice;
  await click("Review changes");
  await fill("Reason for changes", "Pilot new office rules");
  await modal.getByLabel(/I reviewed the order/).check();
  await save("Publish routing");
}
test("publish and simulate a routing policy, then register a new inquiry with a calculated review date", async ({
  page,
  practice,
}) => {
  const { click, modal, fill, button, api, save, shot } = practice;
  await click("Manage");
  await click("Inquiry routing");
  await edit(practice);
  await publish(practice);
  await click("Test current rules");
  await button("Run test", modal).click();
  await expect(page.locator(".inq-host")).toContainText("Test result");
  await expect(page.locator(".inq-host")).toContainText("60 minutes");
  expect((await api("state")).prospect_inquiries).toHaveLength(0);
  await shot("reception-routing");
  await click("Open inquiries");
  await click("New inquiry");
  await expect(modal.locator("[name=assignee_id]")).toHaveValue("auto");
  await expect(modal.locator("[name=next_on]")).toBeDisabled();
  await fill("Full name", "Fictional caller");
  await fill("What are they looking for?", "First visit");
  await modal.getByLabel(/I verified these contact/).check();
  await save("Save inquiry");
  await expect(page.locator(".inq-host")).toContainText("Call desk · Version 1");
  const expected = await page.evaluate(() => dayOffset(localDate(), 2));
  const inquiry = (await api("state")).prospect_inquiries[0];
  expect(inquiry.assignee.name).toBe("Practice Admin");
  expect(inquiry.next_on).toEqual(expected);
  await click("All inquiries");
  await click("New inquiry");
  await modal.locator("[name=assignee_id]").selectOption("");
  await expect(modal.locator("[name=next_on]")).toBeEnabled();
});
test("reject a broad rule shadowing a channel, then change the priority and review it on mobile", async ({
  page,
  practice,
}) => {
  const { click, modal, button, fill, save } = practice;
  await click("Manage");
  await click("Inquiry routing");
  await edit(practice, "");
  await click("Add rule");
  await fill("Rule name", "Email team");
  await modal.getByLabel("Channel").selectOption("email");
  await modal.getByLabel("Practice Admin").check();
  await button("Add to draft", modal).click();
  await click("Review changes");
  await fill("Reason for changes", "Test rule ordering");
  await modal.getByLabel(/I reviewed the order/).check();
  await button("Publish routing", modal).click();
  await expect(modal.locator("#form-error")).toContainText("earlier rule");
  await button("Cancel", modal).click();
  await click("Up");
  await page.setViewportSize({ width: 390, height: 845 });
  await publish(practice);
  await expect(page.locator(".inq-host")).toContainText("Current rules · Version 1");
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
  await click("Open inquiries");
  await click("Welcome passes");
  await click("New welcome pass");
  await expect(modal.locator("[name=assignee_id]")).toHaveValue("auto");
  await modal.getByLabel("Time options").selectOption("0");
  await button("Review options", modal).click();
  await expect(page.locator(".booking-center")).toContainText("By office rules");
  await click("Review pass");
  await modal.getByLabel(/I checked the visit/).check();
  await save("Issue welcome pass");
  await expect(page.locator("#portal-pass-dialog input")).toBeVisible();
});
