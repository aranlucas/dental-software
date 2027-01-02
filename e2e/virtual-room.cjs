"use strict";
const { expect } = require("./practice.cjs");
async function openVisit(page, p, practiceURL, phone = false) {
  await p.click("Virtual visits");
  const row = page.locator(".vv-list tr").filter({ hasText: "Alex Rivera" }).first();
  await p.button("Start room", row).click();
  await p.modal.locator("[name=confirm]").check();
  await p.click("Create visit pass");
  const host = page.locator("#vv-room");
  await expect(host).toBeVisible();
  const code = await host.locator(".vv-invite code").textContent();
  expect(code).toHaveLength(32);
  const guest = await page.context().newPage();
  const issues = [];
  guest.on("pageerror", (e) => issues.push(e.message));
  if (phone) await guest.setViewportSize({ width: 390, height: 844 });
  await guest.goto(practiceURL + "/virtual.html");
  await expect(guest.getByRole("heading", { name: "Join your visit" })).toBeVisible();
  const sign = async () => {
    await guest.getByLabel("Visit pass", { exact: true }).fill(code);
    await guest.getByLabel("Your display name").fill("Alex <fictional>");
    await guest.getByRole("checkbox").check();
    await guest.getByRole("button", { name: "Enter waiting room" }).click();
  };
  await sign();
  const visitor = guest.locator("#vv-container");
  await expect(visitor).toContainText("Waiting for admission");
  await expect(host).toContainText("Alex <fictional>");
  await expect(host.locator("code")).toBeEmpty();
  await expect(p.button("Admit visitor")).toBeDisabled();
  const admit = async () => {
    await host.getByRole("checkbox", { name: /I checked the visitor/ }).check();
    await p.click("Admit visitor");
    await expect(visitor.locator(".vv-status")).toHaveText("Visit in progress");
    await expect(host.locator(".vv-status")).toHaveText("Visit in progress");
  };
  return { host, guest, visitor, sign, code, issues, admit };
}
module.exports = { openVisit };
