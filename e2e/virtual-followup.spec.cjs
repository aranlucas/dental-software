"use strict";
const { test, expect } = require("./practice.cjs");
const { openVisit } = require("./virtual-room.cjs");
test("share only the reviewed chart PNG with the admitted visitor and withdraw it on both screens", async ({
  page,
  practice: p,
  practiceURL,
}) => {
  test.setTimeout(30000);
  await p.click("Chart");
  await p.click("3D chart");
  await p.click("Save to Imaging");
  await p.modal.getByLabel("Review note").fill("Private review only");
  await p.modal.locator("[name=confirm]").check();
  await p.save("File illustration");
  await p.click("Schedule");
  const { host, guest, visitor, admit, issues } = await openVisit(page, p, practiceURL, true);
  await expect(host.locator(".vv-figure")).toHaveCount(0);
  await admit();
  await p.click("Preview illustration");
  const image = host.locator(".vf-scroll img");
  await expect(image).toBeVisible();
  await expect(p.button("Show to visitor")).toBeDisabled();
  await expect(visitor.locator(".vv-figure")).toBeHidden();
  await host.getByLabel(/I checked this image/).check();
  await p.click("Show to visitor");
  await expect(p.button("Open illustration", guest)).toBeVisible();
  await expect(visitor.locator("img")).not.toHaveAttribute("src", /.+/);
  await p.button("Open illustration", guest).click();
  const display = visitor.locator(".vf-scroll img");
  await expect(display).toBeVisible();
  await expect(host.locator(".vf-hint")).toHaveText("Opened by visitor");
  expect((await display.getAttribute("src")) === (await image.getAttribute("src"))).toBe(true);
  await expect(visitor).not.toContainText("Private review only");
  await p.button("Enlarge", guest).click();
  expect(
    await guest.evaluate(() => document.documentElement.scrollWidth <= innerWidth + 1),
  ).toBeTruthy();
  await p.button("Fit image", guest).click();
  if (process.env.ENAMEL_EVIDENCE)
    await guest.screenshot({ path: process.env.ENAMEL_EVIDENCE + "/vf-phone.png", fullPage: true });
  await p.shot("vf-host");
  await p.button("Close illustration", guest).click();
  await expect(display).not.toHaveAttribute("src", /.+/);
  await p.button("Open illustration", guest).click();
  await expect(display).toBeVisible();
  await p.click("Stop sharing");
  await expect(display).toBeHidden();
  await expect(display).not.toHaveAttribute("src", /.+/);
  await expect(image).not.toHaveAttribute("src", /.+/);
  await expect(visitor.locator(".vv-figure")).toBeHidden();
  await p.click("End visit");
  await expect(visitor).toBeEmpty();
  const s = await p.api("state");
  expect(s.virtual_visit_events.map((e) => e.event)).toEqual([
    "invited",
    "waiting",
    "admitted",
    "displayed",
    "opened",
    "hidden",
    "ended",
  ]);
  expect(issues).toEqual([]);
  await guest.close();
});
test("close a room, sign and correct the outcome, work the assignment, and retain both signatures and the appointment", async ({
  page,
  practice: p,
  practiceURL,
}) => {
  test.setTimeout(27000);
  const before = await p.api("state");
  const { host, guest, admit, issues } = await openVisit(page, p, practiceURL);
  await admit();
  await p.click("End visit");
  await expect(host).toBeHidden();
  await expect(p.button("Record outcome")).toBeVisible();
  await guest.close();
  await p.click("Record outcome");
  await expect(p.modal).toContainText("Visitor admitted");
  await p.modal
    .getByRole("combobox", { name: "Visit outcome", exact: true })
    .selectOption("consulted");
  await p.fill("Consultation summary", "Discussed a future visit <example>");
  await p.modal.getByLabel("Assign clinical follow-up").check();
  await p.fill("Follow-up instructions", "Contact about the first visit");
  await p.modal.locator("[name=confirm]").check();
  await p.shot("vf-form");
  await p.save("Sign outcome");
  await expect(p.button("Finish follow-up")).toBeVisible();
  await p.click("Correct outcome");
  await p.fill("Reason for correction", "Change the call purpose");
  await p.modal
    .getByRole("textbox", { name: "Follow-up instructions", exact: true })
    .fill("Contact about tooth chart");
  await p.modal.locator("[name=confirm]").check();
  await p.save("Sign correction");
  await p.click("Inbox");
  await p.click("My work");
  const pending = page.locator("#wd-result tr").filter({ hasText: "Contact about tooth chart" });
  await expect(pending).toContainText("Alex Rivera");
  await pending.locator("[data-work^='vf-work']").click();
  await page.setViewportSize({ width: 390, height: 844 });
  await p.click("Finish follow-up");
  await p.fill("Follow-up result", "Follow-up scheduled");
  await p.modal.locator("[name=confirm]").check();
  await p.save("Sign result");
  await expect(p.button("Finish follow-up")).toHaveCount(0);
  await p.click("View outcome");
  const result = page.locator("#work-paper");
  for (const content of [
    "Discussed a future visit <example>",
    "Change the call purpose",
    "Contact about the first visit",
    "Contact about tooth chart",
    "Follow-up scheduled",
  ])
    await expect(result).toContainText(content);
  await p.shot("vf-signed");
  await p.click("Close preview");
  expect(
    await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth + 1),
  ).toBeTruthy();
  await page.setViewportSize({ width: 1280, height: 850 });
  await p.click("Inbox");
  await p.click("My work");
  await expect(pending).toHaveCount(0);
  const after = await p.api("state");
  expect(after.virtual_visit_reviews.map((r) => r.operation)).toEqual([
    "sign",
    "correct",
    "complete",
  ]);
  for (const k of ["appointments", "procedures", "ledger", "signed_notes"])
    expect(after[k]).toEqual(before[k]);
  expect(issues).toEqual([]);
});
