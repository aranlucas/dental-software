const { test, expect } = require("./practice.cjs");
test("subscribe to a child list, link a patient visit and see new handoffs independently of task status", async ({
  page,
  practice: p,
}) => {
  const { button, click, modal, fill, save, api, shot } = p;
  await click("Inbox");
  await click("Task lists");
  await click("Manage lists");
  await click("New list");
  await fill("List name", "Desk");
  await save("Save list");
  await click("New list");
  await fill("List name", "Returns");
  await fill("Purpose", "Confirm return visits");
  await modal.locator("[name=parent]").selectOption({ label: "Desk" });
  await save("Save list");
  const row = page.getByRole("row").filter({ hasText: "Desk › Returns" });
  await button("Subscribe", row).click();
  await expect(button("Unsubscribe", row)).toBeVisible();
  await button("Show tasks", row).click();
  await click("New task");
  await fill("Task", "Confirm first return");
  await modal.locator("[name=patient_id]").selectOption("1");
  await modal.locator("[name=task_visit]").selectOption("2");
  await expect(modal.locator("[name=task_list] option:checked")).toHaveText("Desk › Returns");
  await save("Save task");
  const item = (await api("state")).tasks.at(-1);
  expect(item.appointment.id).toEqual(2);
  await click("My inbox · 1");
  await expect(page.locator("#tl-results")).toContainText("Confirm first return");
  await click("Mark read");
  await expect(button("Mark unread")).toBeVisible();
  expect((await api("state")).tasks.at(-1)).toEqual(item);
  await click("Unread in my inbox · 0");
  await expect(page.locator("#tl-results")).not.toContainText("Confirm first return");
  await api(
    "tasks/" + item.id,
    { revision: 1, comment: "Visit details updated", priority: "urgent" },
    "PUT",
  );
  await click("Refresh");
  await expect(page.locator("#tl-results")).toContainText("Confirm first return");
  await expect(page.locator("#tl-results tr").last()).toBeInViewport();
  await shot("tasklists");
  await page.locator("#tl-filter summary").click();
  await page.locator("#tl-filter [name=basis]").selectOption("visit");
  await page.locator("#tl-filter [name=after]").fill("2099-01-01");
  await expect(page.locator("#tl-results")).toContainText("No tasks match");
  await page.locator("#tl-filter [name=after]").fill("");
  await expect(page.locator("#tl-results")).toContainText("Confirm first return");
  await click("Watch");
  await expect(button("Unwatch")).toBeVisible();
  await click("Manage lists");
  await button("Unsubscribe", row).click();
  await expect(button("Subscribe", row)).toBeVisible();
  await click("Back to tasks");
  await click("Watching · 1");
  await click("View visit");
  await expect(button("Chair view")).toHaveAttribute("aria-pressed", "true");
});
test("move checked tasks atomically, keep concurrent changes and browse on a phone", async ({
  page,
  practice: p,
}) => {
  const { click, modal, api, fill, save, shot } = p;
  const d = await api("tasklists/list", { action: "save", name: "Returns" });
  const item = await api("tasks", { title: "Review next month" });
  await page.evaluate(() => load());
  await click("Inbox");
  await click("My task inbox");
  await click("All tasks · 2");
  await click("Select page");
  await click("Move selected");
  await modal.locator("[name=dest]").selectOption(String(d.id));
  await fill("Handoff note", "Desk sweep");
  await modal.locator("[name=confirm]").check();
  await api("tasks/" + item.id, { revision: 1, comment: "Already assigned" }, "PUT");
  await click("Move tasks");
  await expect(page.locator("#form-error")).toContainText("changed");
  expect((await api("state")).tasks.some((t) => t.task_list_id)).toBeFalsy();
  await click("Cancel");
  await click("Refresh");
  await expect(page.getByRole("button", { name: "Clear 1 selected" })).toBeVisible();
  await click("Select page");
  await click("Move selected");
  await modal.locator("[name=dest]").selectOption(String(d.id));
  await modal.locator("[name=confirm]").check();
  await save("Move tasks");
  await expect(page.locator("#tl-results")).toContainText("Returns");
  await page.setViewportSize({ width: 390, height: 844 });
  await page.locator("#tl-filter [name=search]").fill("next month");
  await expect(page.locator("#tl-results")).toContainText("1 task");
  await page.locator("#tl-results").scrollIntoViewIfNeeded();
  await shot("tasklists-phone");
  expect(await page.evaluate(() => document.body.scrollWidth <= innerWidth + 2)).toBeTruthy();
  await click("Print tasks");
  await expect(page.locator("#work-paper")).not.toContainText("Already assigned");
  await click("Close preview");
});
