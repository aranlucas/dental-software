"use strict";
const { test, expect } = require("./practice.cjs");
const { readFileSync } = require("node:fs");
test("restrict adjustments while allowing receipts and explain the group on the staff account", async ({
  page,
  practice,
}) => {
  const { api, click, fill, save, modal, shot, button } = practice;
  const user = {
    username: "trainee",
    display_name: "Taylor Billing",
    role: "billing",
    password: "Fictional-test-training-123",
  };
  await api("staff", user);
  await click("Manage");
  await click("Permission groups");
  await click("Billing");
  await click("New group");
  await fill("Group name", "Assisted checkout");
  await fill("Reason for change", "Training front counter payments");
  await modal.getByRole("checkbox", { name: "Adjust balances and move credit" }).check();
  await modal.getByRole("checkbox", { name: "Issue refunds" }).check();
  await modal.locator('input[name="confirm"]').check();
  await save("Create group");
  await expect(page.locator("#permissions-page .limited")).toHaveCount(2);
  await click("Assign staff");
  await modal.getByRole("checkbox", { name: /Taylor Billing/ }).check();
  await modal.locator('input[name="confirm"]').check();
  await fill("Reason for change", "Temporary duties");
  await save("Apply access");
  await expect(
    page.locator("#permissions-page tr").filter({ hasText: "Taylor Billing" }),
  ).toContainText("Assisted checkout");
  await shot("permissions");
  await click("Add staff in group");
  await fill("Staff name", "Morgan Training");
  await fill("Staff username", "newuser");
  await fill("Initial password", user.password);
  await fill("Repeat initial password", user.password);
  await fill("Reason for change", "Fictional trainee");
  await modal.getByRole("checkbox").check();
  await save("Create staff account");
  await expect(
    page.locator("#permissions-page tr").filter({ hasText: "Morgan Training" }),
  ).toContainText("Assisted checkout");
  const exportFile = page.waitForEvent("download");
  await click("Export assignments");
  const data = readFileSync(await (await exportFile).path(), "utf8");
  expect(data).toContain("Taylor Billing");
  expect(data).toContain("Issue refunds");
  expect(data).not.toContain("Practice Admin");
  await button(
    "Assignment history",
    page.locator("#permissions-page tr").filter({ hasText: "Taylor Billing" }),
  ).click();
  await expect(page.locator("#work-paper")).toContainText("Temporary duties");
  await button("Close preview", page.locator("#work-paper")).click();
  await click("Sign out");
  await fill("Username", user.username);
  await fill("Password", user.password);
  await click("Sign in");
  await click("My sign-in and sessions");
  const access = page.locator("#access-page");
  await expect(access).toContainText("Assisted checkout");
  await expect(access).toContainText("Issue refunds");
  await expect(button("Permission groups")).toHaveCount(0);
  await click("Account");
  await expect(button("+ Adjustment")).toBeDisabled();
  await expect(button("+ Record payment")).toBeEnabled();
  await expect(button("+ Charge")).toBeEnabled();
  await shot("limited-billing");
});
