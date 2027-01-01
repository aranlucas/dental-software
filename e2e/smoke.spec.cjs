"use strict";
const { test, expect } = require("./practice.cjs");

const account = { username: "e2e-admin", password: "Fictional-only-passphrase-e2e!" };

test("set up the administrator, sign in and open a demo chart", async ({
  page,
  request,
  practiceURL,
}) => {
  const pageErrors = [];
  page.on("pageerror", (error) => pageErrors.push(error.message));

  await page.goto(practiceURL);
  await expect(page.getByRole("heading", { name: "Set up your workspace" })).toBeVisible();
  await page.getByLabel("Username").fill(account.username);
  await page.getByLabel("Display name").fill("E2E Admin");
  await page.getByLabel("Password").fill(account.password);
  await page.getByRole("button", { name: "Create administrator" }).click();
  await expect(page.getByRole("heading", { name: "Schedule", level: 1 })).toBeVisible();

  // Sessions live only in page memory, so a reload has to go through sign-in.
  await page.reload();
  await expect(page.getByRole("heading", { name: "Sign in" })).toBeVisible();
  await page.getByLabel("Username").fill(account.username);
  await page.getByLabel("Password").fill(account.password);
  await page.getByRole("button", { name: "Sign in" }).click();

  await page.getByLabel("Current patient").selectOption({ label: "Jamie Chen" });
  await page.getByRole("navigation").getByRole("button", { name: "Chart" }).click();
  await expect(page.getByRole("heading", { name: "Chart", level: 1 })).toBeVisible();
  await expect(page.locator("#patient-card")).toContainText("Jamie Chen");
  await expect(page.locator("[data-chart-tooth]")).toHaveCount(32);
  const tooth = page.locator('[data-chart-tooth="3"]');
  await tooth.press("Enter");
  await expect(tooth).toHaveAttribute("aria-pressed", "true");
  expect(pageErrors).toEqual([]);

  // The browser calls above prove this server's own origin works. The default port must not.
  const signIn = (origin) =>
    request.post(practiceURL + "/api/auth/login", { data: account, headers: { origin } });
  expect((await signIn(practiceURL)).status()).toBe(200);
  expect((await signIn("http://127.0.0.1:3000")).status()).toBe(403);
});
