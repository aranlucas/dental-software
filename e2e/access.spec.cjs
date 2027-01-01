"use strict";
const { test, expect } = require("./practice.cjs");
const original = "Fictional-only-passphrase";
async function signIn(page, password = original) {
  await page.getByLabel("Username", { exact: true }).fill("admin");
  await page.getByLabel("Password", { exact: true }).fill(password);
  await page.getByRole("button", { name: "Sign in", exact: true }).click();
  await expect(page.getByRole("heading", { name: "Schedule", level: 1 })).toBeVisible();
}
test("identify another workstation, revoke its session, change password and require a new sign-in", async ({
  page,
  practice,
  context,
  practiceURL,
}) => {
  const { modal, click, fill, save, api, shot } = practice;
  const other = await context.newPage();
  try {
    await other.goto(practiceURL);
    await signIn(other);
    await click("My sign-in and sessions");
    await click("Name station");
    await fill("Workstation name", "Room 3");
    await save("Save name");
    const root = page.locator("#access-page");
    await expect(root.locator("li")).toHaveCount(2);
    await expect(root).toContainText("Room 3");
    await shot("sessions");
    await click("End session");
    await modal.getByRole("checkbox").check();
    await save("Confirm sign-out");
    await expect(root.locator("li")).toHaveCount(1);
    await other.evaluate(() => fetch("/api/auth/me").then((r) => r.status));
    await expect(other.locator("#auth-screen")).toBeVisible();
    await expect(other.locator("#content")).toBeEmpty();
    await click("Change password");
    const next = "A-different-demo-passphrase";
    await fill("Current password", original);
    await fill("New password", next);
    await fill("Repeat new password", "Not-the-same-example");
    await modal.getByRole("checkbox").check();
    await click("Change and sign out");
    await expect(modal).toContainText("do not match");
    await fill("Repeat new password", next);
    await click("Change and sign out");
    await expect(page.locator("#auth-screen")).toBeVisible();
    await expect(page.locator("#auth-error")).toContainText("Password changed");
    await expect(page.locator("#fields")).toBeEmpty();
    await api("state", undefined, "GET", 401);
    await signIn(page, next);
    await click("Manage");
    await click("Sign-in & sessions");
    await expect(root.locator("li")).toHaveCount(1);
  } finally {
    await other.close();
  }
});
test("warn at inactivity, resume explicitly and clear open patient work when idle time runs out", async ({
  page,
  practice,
}) => {
  const { click, modal, fill, save, shot } = practice;
  await click("My sign-in and sessions");
  await click("Idle sign-out");
  await fill("Minutes without activity", "2");
  await modal.getByRole("checkbox").check();
  await save("Save limit");
  await expect(page.locator("#access-page")).toContainText("2 min");
  await click("Sign out");
  await page.clock.install();
  await page.reload();
  await signIn(page);
  await page.clock.fastForward(92000);
  await expect(page.locator("#access-idle")).toBeVisible();
  await shot("session-warning");
  await click("Stay signed in");
  await expect(page.locator("#access-idle")).toBeHidden();
  await click("My sign-in and sessions");
  await click("Name station");
  await fill("Workstation name", "Unfinished entry");
  await page.clock.fastForward(121000);
  await expect(page.locator("#auth-screen")).toBeVisible();
  await expect(page.locator("#dialog")).toBeHidden();
  await expect(page.locator("#fields")).toBeEmpty();
  await expect(page.locator("#content")).toBeEmpty();
  await expect(page.locator("#auth-error")).toContainText("inactivity");
  await expect(page.locator("body")).not.toContainText("Alex Rivera");
  await signIn(page);
});
