"use strict";
const { test, expect } = require("./practice.cjs");
test("keyboard search, patient overview, pinned routes and mobile navigation stay in scope", async ({
  page,
  practice,
}) => {
  const { click, button, shot, fill, api } = practice;
  const modal = page.locator("#finder"),
    q = modal.getByRole("searchbox"),
    content = page.locator("#content");
  await shot("navigation-schedule");
  await page.keyboard.press("Control+k");
  await q.fill("5550111");
  await expect(modal).toContainText("Jamie Chen");
  await q.press("Enter");
  await expect(page.locator(".ov-heading")).toContainText("Jamie Chen");
  await expect(page.locator(".ov-next")).toContainText("10:00");
  await shot("patient-overview");
  await click("Visit summary");
  await expect(page.locator("#work-paper")).toContainText("Jamie Chen");
  await expect(page.locator("#work-paper")).toContainText("Visit summary");
  await click("Close preview");
  await click("Open visit");
  await expect(page.locator(".team-visit-detail")).toContainText("Jamie Chen");
  await click("Search patients and workspaces");
  await q.fill("medications");
  await click("Pin Chart · Medical lists");
  await q.fill("");
  await expect(modal).toContainText("Pinned");
  await expect(modal).toContainText("Jamie Chen");
  await shot("finder");
  await q.press("Enter");
  await expect(content.getByRole("heading", { name: "Medical lists", exact: true })).toBeVisible();
  await expect(button("Medical lists")).toBeInViewport();
  await page.setViewportSize({ width: 390, height: 844 });
  await expect(button("Medical lists")).toBeInViewport();
  await click("Search patients and workspaces");
  await q.fill("#1");
  await q.press("Enter");
  await expect(page.locator(".ov-heading")).toContainText("Alex Rivera");
  await expect(page.locator(".ov-heading")).not.toContainText("Jamie Chen");
  await shot("overview-phone");
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
  await click("Search patients and workspaces");
  await q.fill("Chart");
  await q.press("ArrowDown");
  await q.press("Escape");
  await expect(modal).toBeHidden();
  await page.setViewportSize({ width: 1280, height: 820 });
  await api("staff", {
    username: "desk",
    display_name: "Office Demo",
    role: "receptionist",
    password: "Fictional-desk-password-123",
  });
  await click("Sign out");
  await fill("Username", "desk");
  await fill("Password", "Fictional-desk-password-123");
  await click("Sign in");
  await expect(page.getByRole("heading", { name: "Schedule", level: 1 })).toBeVisible();
  await expect(page.locator("#patient-select option")).toHaveCount(4);
  await page.keyboard.press("Control+k");
  await expect(modal).not.toContainText("Jamie Chen");
  await expect(modal).not.toContainText("Pinned");
  await q.fill("medications");
  await expect(modal).toContainText("No matches");
  await q.fill("#4");
  await q.press("Enter");
  await expect(page.locator(".ov-heading")).toContainText("Jamie Chen");
  await expect(content).not.toContainText("Clinical record");
  await expect(content).not.toContainText("Ledger balance");
});
