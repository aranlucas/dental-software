const { test, expect } = require("./practice.cjs");
async function start(p) {
  await p.click("Inbox");
  await p.click("Task lists");
  await p.click("Routines");
  await p.click("New routine");
  await p.fill("Task name", "Review practice stock");
  await p.fill("First due date", "2028-01-31");
  await p.fill("Local due time", "08:30");
  await p.modal.locator("[name=pattern]").selectOption("monthly");
}
test("preview a reminder, keep its calendar anchor and stop future work without closing the open task", async ({
  page,
  practice: p,
}) => {
  const { save, click, fill, modal, api, shot, button } = p;
  await start(p);
  await fill("End on (optional)", "2028-04-30");
  await click("Preview dates");
  await expect(modal.locator(".tr-dates")).toContainText("Tue 2028-02-29");
  await expect(modal.locator(".tr-dates")).toContainText("Fri 2028-03-31");
  await modal.locator(".tr-dates").scrollIntoViewIfNeeded();
  await shot("task-routine");
  await modal.locator("[name=confirm]").check();
  await save("Create routine");
  await expect(button("Edit task")).toBeVisible();
  await click("Edit task");
  await fill("Due date", "2028-02-01");
  await fill("Add a handoff note", "Only for January");
  await modal.locator("[name=status]").selectOption("done");
  await save("Save task");
  await expect(page.locator("#content")).toContainText("2028-02-29 · open");
  await click("History");
  await expect(page.locator("#content")).toContainText("2028-02-01");
  await click("Close history");
  await click("Stop routine");
  await fill("Reason", "New inventory cycle");
  await modal.locator("[name=confirm]").check();
  await save("Stop future tasks");
  const state = await api("state");
  expect(state.task_routines[0].status).toBe("stopped");
  expect(state.tasks.at(-1).status).toBe("open");
  expect(state.tasks.at(-1).due_time).toBe("08:30");
  expect(JSON.stringify(state.tasks.at(-1))).not.toContain("Only for January");
  await click("Back to task lists");
  await expect(page.locator("#tl-results")).toContainText("Routine #");
});
test("a weekly office schedule requires the displayed weekdays and a fresh preview after an edit", async ({
  practice: p,
  page,
}) => {
  const { modal, click, save, fill } = p;
  await start(p);
  await page.setViewportSize({ width: 390, height: 844 });
  await modal.locator("[name=pattern]").selectOption("weekly");
  for (const el of await modal.locator("#tr-days input").all()) await el.uncheck();
  await click("Preview dates");
  await expect(page.locator("#form-error")).toContainText("weekday");
  await modal.getByLabel("Monday").check();
  await modal.getByLabel("Friday").check();
  await click("Preview dates");
  await expect(modal.locator(".tr-dates")).toContainText("2028-02-07");
  await fill("Every", "2");
  await expect(modal.locator("#tr-dates")).toBeEmpty();
  await modal.locator("[name=confirm]").check();
  await click("Create routine");
  await expect(page.locator("#form-error")).toContainText("Preview the current dates");
  await click("Preview dates");
  await expect(modal.locator(".tr-dates")).toContainText("2028-02-14");
  await expect(modal.locator(".tr-dates")).not.toContainText("2028-02-07");
  expect(await modal.evaluate((el) => el.scrollWidth <= el.clientWidth + 2)).toBeTruthy();
  await save("Create routine");
  await expect(page.locator("#content")).toContainText("Monday, Friday");
});
