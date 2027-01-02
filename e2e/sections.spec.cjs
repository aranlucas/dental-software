const { test, expect } = require("./practice.cjs");
test("browse role-specific sections, change the sidebar landing choice and keep patient selection in memory", async ({
  page,
  practice,
}) => {
  const { click, button, fill, shot, api } = practice;
  const modal = page.locator("#section-directory"),
    q = modal.getByRole("searchbox");
  await expect(button("Sign out")).toBeInViewport();
  await page.locator("#patient-select").selectOption("4");
  expect(await page.evaluate(() => localStorage.getItem("enamel.patient"))).toBeNull();
  await click("Manage");
  await click("Browse Manage sections");
  await expect(modal).toContainText("Import & recovery");
  await expect(modal).toContainText("Opening balances");
  await expect(modal.locator("section").filter({ hasText: "Codes & coverage" })).toContainText(
    "Payer directory",
  );
  await expect(modal.locator('[data-sd-open="Payer directory"]')).toBeInViewport();
  await expect(modal.locator("[data-sd-open]").last()).toBeInViewport();
  await shot("sections-manage");
  await click("Open Procedure codes first");
  await expect(modal).toContainText("Manage opens Procedure codes first");
  await q.fill("two factor");
  await q.press("Enter");
  await expect(button("Sign-in & sessions")).toHaveAttribute("aria-pressed", "true");
  await click("Schedule");
  await click("Manage");
  await expect(button("Procedure codes")).toHaveAttribute("aria-pressed", "true");
  await expect(button("Procedure codes")).toBeInViewport();
  await expect(page.locator("#patient-select")).toHaveValue("4");
  await button("Procedure codes").focus();
  await page.keyboard.press("Home");
  await expect(button("Practice setup")).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(button("Practice setup")).toHaveAttribute("aria-pressed", "true");
  await page.keyboard.press("Control+Shift+K");
  await expect(q).toBeFocused();
  await q.fill("restore");
  await expect(modal).toContainText("Backup & recovery");
  await q.press("Escape");
  await expect(modal).toBeHidden();
  await page.setViewportSize({ width: 390, height: 844 });
  await click("Browse Manage sections");
  await expect(q).toBeFocused();
  await shot("sections-phone");
  expect(await modal.evaluate((el) => el.scrollWidth <= el.clientWidth)).toBe(true);
  await q.fill("price");
  await q.press("Enter");
  await expect(button("Fee tools")).toHaveAttribute("aria-pressed", "true");
  await expect(button("Fee tools")).toBeInViewport();
  await page.setViewportSize({ width: 1000, height: 610 });
  await expect(button("Sign out")).toBeInViewport();
  await click("Imaging");
  await expect(button("Imaging")).toBeInViewport();
  await expect(button("Forms")).toBeInViewport();
  await shot("sections-compact");
  await api("staff", {
    username: "other",
    display_name: "Second User",
    role: "receptionist",
    password: "Fictional-password-staff-42",
  });
  await click("Sign out");
  await fill("Username", "other");
  await fill("Password", "Fictional-password-staff-42");
  await click("Sign in");
  await click("Manage");
  await expect(button("Practice setup")).toHaveAttribute("aria-pressed", "true");
  await click("Browse Manage sections");
  await expect(modal).not.toContainText("Procedure codes");
  await expect(modal).not.toContainText("Fee tools");
  await q.fill("pricing");
  await expect(modal).toContainText("No matching section");
  await q.press("Escape");
  expect(await page.evaluate(() => localStorage.getItem("enamel.patient"))).toBeNull();
});
test("calendar days display without time zone drift, timestamp values still have a time", async ({
  page,
  practice,
}) => {
  await practice.click("Patients");
  const labels = await page.evaluate(() => [
    date("2024-02-29"),
    date("2024-02-29T14:37"),
    date(""),
  ]);
  expect(labels[0]).toContain("29");
  expect(labels[0]).toContain("2024");
  expect(labels[0]).not.toContain(":");
  expect(labels[1]).toContain(":37");
  expect(labels[2]).toBe("—");
});
