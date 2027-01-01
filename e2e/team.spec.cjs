"use strict";
const { test, expect } = require("./practice.cjs");
test("chair booking, confirmation and assigned callbacks stay in sync", async ({
  page,
  practice,
}) => {
  const { button, click, fill, save, modal, api, shot } = practice;
  await expect(page.locator("[data-appointment]").first()).toBeInViewport();
  await expect(button("Sign out")).toBeInViewport();
  await shot("schedule");
  await click("Chair view");
  await expect(page.locator(".chair-card")).toHaveCount(4);
  await shot("chairs");
  await page.locator(".chair-card").first().click();
  await click("Log contact");
  await fill("Contact notes", "Left a message <b>demo</b>");
  await modal.getByLabel("Channel").selectOption("text");
  await button("Save contact").click();
  await expect(modal.getByRole("alert")).toContainText("Text consent");
  await modal.getByLabel("Channel").selectOption("phone");
  await modal.getByLabel("Update confirmation").selectOption("confirmed");
  await modal.getByLabel("Callback owner").selectOption({ label: "Practice Admin · admin" });
  const day = (await api("state")).appointments[0].start.slice(0, 10);
  await fill("Callback date (optional)", day);
  await save("Save contact");
  const s = await api("state");
  expect(s.communications).toHaveLength(1);
  expect(s.confirmation_events).toHaveLength(1);
  expect(s.appointments[0].confirmation).toBe("confirmed");
  expect(s.tasks.at(-1).id).toBe(s.communications[0].task_id);
  expect(s.tasks.at(-1).assignee.name).toBe("Practice Admin");
  expect(s.ledger).toHaveLength(0);
  await click("Start booking Room 1 at 14:00");
  await expect(modal.getByLabel("Start", { exact: true })).toHaveValue(`${day}T14:00`);
  await expect(modal.getByLabel("Operatory", { exact: true })).toHaveValue("Room 1");
  await fill("Reason", "Chair booking");
  await save();
  await expect(page.locator(".chair-card")).toHaveCount(5);
  await click("Daily huddle");
  await expect(page.getByText("Chair booking")).toBeVisible();
  await expect(page.getByText("Follow up · Appointment reminder")).toBeVisible();
  await shot("huddle");
  await click("Inbox");
  await page.getByLabel("Assigned to me").check();
  await expect(page.locator("#content tbody tr")).toHaveCount(1);
  await click("Edit");
  await fill("Add a handoff note", "Handed over");
  await modal.getByLabel("Priority").selectOption("urgent");
  await save("Save task");
  await expect(page.getByText(/Alex Rivera · Urgent/)).toBeVisible();
  await click("Complete");
  await expect(page.getByText("No tasks match these filters.")).toBeVisible();
  await page.getByRole("combobox", { name: "Show", exact: true }).selectOption("done");
  await page.getByText("History", { exact: true }).click();
  await expect(page.getByText("Handed over")).toBeVisible();
  await click("Contact log");
  await expect(page.getByText("Left a message <b>demo</b>")).toBeVisible();
  await expect(page.locator(".team-body b")).toHaveCount(0);
  await click("Outreach");
  await expect(page.locator("#content tbody tr")).toHaveCount(4);
  await page.setViewportSize({ width: 390, height: 844 });
  await expect
    .poll(() => page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth))
    .toBeTruthy();
  await expect(page.locator("table.phone-rows")).toBeVisible();
  await expect(
    page
      .locator(".table-wrap")
      .first()
      .evaluate((el) => el.scrollWidth <= el.clientWidth),
  ).resolves.toBeTruthy();
  await shot("mobile-outreach");
  await click("Menu");
  await click("Patients");
  await expect(button("Menu")).toHaveAttribute("aria-expanded", "false");
  await expect(page.locator("#title")).toHaveText("Patients");
});
