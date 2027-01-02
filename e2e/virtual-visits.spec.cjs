"use strict";
const { test, expect } = require("./practice.cjs");
const { openVisit } = require("./virtual-room.cjs");
test("admission protects visit chat, messages stay temporary and the one-time invitation cannot be reused", async ({
  page,
  practice: p,
  practiceURL,
}) => {
  const { host, guest, visitor, sign, code, issues, admit } = await openVisit(
    page,
    p,
    practiceURL,
    true,
  );
  await expect(visitor.getByRole("log")).toBeHidden();
  await expect(visitor).not.toContainText("penicillin");
  await p.shot("vv-waiting");
  await admit();
  await visitor
    .getByLabel("Message", { exact: true })
    .fill("<strong>Temporary guest text</strong>");
  await p.button("Send", guest).click();
  const hostLog = host.getByRole("log");
  await expect(hostLog).toContainText("<strong>Temporary guest text</strong>");
  await expect(hostLog.locator("strong")).toHaveCount(0);
  await host.getByLabel("Message", { exact: true }).fill("Temporary practice reply");
  await p.button("Send", host).click();
  await expect(visitor.getByRole("log")).toContainText("Temporary practice reply");
  expect(
    await guest.evaluate(() => document.documentElement.scrollWidth <= innerWidth + 1),
  ).toBeTruthy();
  if (process.env.ENAMEL_EVIDENCE)
    await guest.screenshot({
      path: process.env.ENAMEL_EVIDENCE + "/vv-guest.png",
      animations: "disabled",
    });
  await p.shot("vv-room");
  await p.click("End visit");
  await expect(host).toBeHidden();
  await expect(guest.getByRole("heading", { name: "Join your visit" })).toBeVisible();
  await expect(visitor).toBeEmpty();
  await sign();
  await expect(guest.getByRole("alert")).toContainText("no longer active");
  const s = await p.api("state");
  expect(s.virtual_visit_events.map((e) => e.event)).toEqual([
    "invited",
    "waiting",
    "admitted",
    "ended",
  ]);
  for (const hidden of [code, "Temporary practice reply", "Temporary guest text"])
    expect(JSON.stringify(s)).not.toContain(hidden);
  expect(issues).toEqual([]);
  await guest.close();
});
test("staff logout clears both visit screens and a guest who leaves cannot rejoin the waiting room", async ({
  page,
  practice: p,
  practiceURL,
}) => {
  const { host, guest, issues, visitor } = await openVisit(page, p, practiceURL);
  await p.button("Leave visit", guest).click();
  await expect(host).toBeHidden();
  await expect(visitor).toBeEmpty();
  expect(issues).toEqual([]);
  await guest.close();
  await expect(page.locator(".vv-list")).toContainText("Visit ended");
  const other = await openVisit(page, p, practiceURL);
  await other.admit();
  await page.evaluate(() => window.enamelLogout());
  await expect(other.host).toBeHidden();
  await expect(other.host).toBeEmpty();
  await expect(page.locator("#auth-screen")).toBeVisible();
  await expect(other.visitor).toBeEmpty();
  expect(other.issues).toEqual([]);
  await other.guest.close();
});
