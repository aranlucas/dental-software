const { test, expect } = require("./practice.cjs");
test("a change on another workstation leaves the unfinished form intact until staff refresh", async ({
  context,
  practice: p,
  practiceURL,
}) => {
  const tab = await context.newPage();
  const click = (name) => tab.getByRole("button", { name, exact: true }).click();
  try {
    await tab.clock.install();
    await tab.goto(practiceURL);
    await tab.getByLabel("Username", { exact: true }).fill("admin");
    await tab.getByLabel("Password", { exact: true }).fill("Fictional-only-passphrase");
    await click("Sign in");
    await expect(tab.getByRole("heading", { name: "Schedule", level: 1 })).toBeVisible();
    await click("Inbox");
    await click("New task");
    const input = tab.locator("#dialog [name=title]");
    await input.fill("Unsaved work");
    await p.api("tasks", { title: "Confirm returns" });
    const pulse = tab.waitForResponse((r) => r.url().endsWith("/api/access/activity"));
    await tab.clock.fastForward(21000);
    expect((await (await pulse).json()).workspace_changed).toBeTruthy();
    await expect(input).toHaveValue("Unsaved work");
    await expect(tab.locator("#content")).not.toContainText("Confirm returns");
    await click("Cancel");
    const bar = tab.locator("#work-update");
    await expect(bar).toBeVisible();
    await expect(bar).not.toContainText("Confirm returns");
    await expect(bar).not.toContainText("Rivera");
    await click("Refresh workspace");
    await expect(tab.locator("#content")).toContainText("Confirm returns");
    await expect(bar).toBeHidden();
    await p.api("tasks", { title: "Coordinate delivery" });
    const passive = tab.waitForResponse((r) => r.url().endsWith("/api/access/activity"));
    await tab.clock.fastForward(22000);
    await passive;
    await expect(bar).toBeVisible();
    await click("Sign out");
    await expect(tab.locator("#auth-screen")).toBeVisible();
    await expect(bar).toBeHidden();
    await expect(tab.locator("#content")).toBeEmpty();
  } finally {
    await tab.close();
  }
});
test("a delayed activity response cannot show a stale change after loading fresh state", async ({
  page,
  practice: p,
}) => {
  await p.click("Sign out");
  await page.clock.install();
  await page.reload();
  await p.fill("Username", "admin");
  await p.fill("Password", "Fictional-only-passphrase");
  await p.click("Sign in");
  await expect(page.getByRole("heading", { name: "Schedule", level: 1 })).toBeVisible();
  let release;
  const gate = new Promise((resolve) => (release = resolve));
  let began;
  const seen = new Promise((resolve) => (began = resolve));
  await page.route("**/api/access/activity", async (route) => {
    const response = await route.fetch();
    began();
    await gate;
    await route.fulfill({ response });
  });
  await page.evaluate(() => api("tasks", { title: "New work" }));
  await page.clock.fastForward(22000);
  await seen;
  await page.evaluate(() => load());
  const pulse = page.waitForResponse((r) => r.url().endsWith("/api/access/activity"));
  release();
  await pulse;
  await p.click("Inbox");
  await expect(page.locator("#content")).toContainText("New work");
  await expect(page.locator("#work-update")).toBeHidden();
});
