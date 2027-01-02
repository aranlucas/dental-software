"use strict";
const { test, expect } = require("./practice.cjs");
async function set(p, button = "Set default") {
  await p.click(button);
  await p.fill("Base per hour ($)", "20");
  await p.fill("Overtime per hour ($)", "30");
  await p.fill("Overtime after minutes per day", "480");
  await p.fill("Early or late per hour ($)", "35");
  await p.fill("From this time", "17:00");
  await p.fill("Reason for change", "Private settings note");
  await p.modal.getByRole("checkbox").check();
  await p.save("Save time rule");
}
async function submit(p) {
  const staff_id = (await p.api("auth/me")).id,
    from = "2021-01-04",
    to = "2021-01-10";
  const change = await p.api("workforce/corrections", {
    staff_id,
    request_id: "time-rule-work-001",
    kind: "add",
    start: from + "T08:00",
    end: from + "T18:00",
    breaks: [],
    reason: "Private punch comment",
  });
  await p.api(`workforce/corrections/${change.id}/review`, {
    status: "approved",
    revision: 1,
    note: "Reviewed",
  });
  const snapshot = (await p.api("workforce/view?from=" + from + "&to=" + to)).summary;
  return p.api("workforce/submit", {
    staff_id,
    from,
    to,
    request_id: "time-rule-card-0001",
    snapshot,
    confirm: true,
  });
}
test("review and approve an estimate with overlapping rates and export its frozen breakdown", async ({
  practice: p,
  page,
}) => {
  await submit(p);
  await p.click("Manage");
  await p.click("Time rules");
  await set(p);
  await expect(page.locator("#content table")).toContainText("480 min/day");
  await p.shot("time-rules");
  await p.click("Review time cards");
  await page.locator("summary").filter({ hasText: "submitted" }).click();
  await p.click("Estimate with rule");
  await expect(p.modal).toContainText("$225.00");
  await expect(p.modal).not.toContainText("Private settings note");
  await expect(p.modal.locator("table")).toContainText("8h 00m");
  await p.shot("time-rules-approval");
  await p.fill("Decision note", "Practice estimate");
  await p.modal.getByRole("checkbox").check();
  await p.save("Approve estimated time card");
  await p.click("Time rules");
  await p.click("Retire");
  await p.fill("Reason for change", "Replace practice rule");
  await p.modal.getByRole("checkbox").check();
  await p.save("Retire rule");
  await p.click("Review time cards");
  await page.getByLabel("Period start").fill("2021-01-04");
  await page.getByLabel("Period end").fill("2021-01-10");
  await page
    .locator("summary")
    .filter({ hasText: /2021-01-10.*approved/ })
    .click();
  await p.click("Print card");
  await expect(page.locator("#work-paper")).toContainText("$225.00");
  await p.click("Close preview");
  const download = page.waitForEvent("download");
  await p.click("Export approved cards");
  const contents = await require("node:fs/promises").readFile(
    await (await download).path(),
    "utf8",
  );
  expect(contents).toContain('"225"');
  expect(contents).toContain("3600");
  expect(contents).not.toContain("Private");
});
test("a personal rate changed after review invalidates the old approval on mobile", async ({
  practice: p,
  page,
}) => {
  const card = await submit(p);
  await p.click("Manage");
  await p.click("Time rules");
  await set(p, "Set personal rates");
  await page.setViewportSize({ width: 390, height: 840 });
  await expect(page.locator("#content table")).toContainText("$30.00");
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
  await p.click("Review time cards");
  await page.locator("summary").filter({ hasText: "submitted" }).click();
  await p.click("Estimate with rule");
  await expect(p.modal).toContainText("$225.00");
  await p.shot("time-rules-phone");
  const prior = (await p.api("workforce/rules", {})).history[0];
  await p.api("workforce/rules/set", {
    active: true,
    staff_id: card.staff_id,
    previous_id: prior.id,
    rates: { ...prior.rates, rate_cents: 2200 },
    confirm: true,
    request_id: "rate-replace-0001",
    reason: "Update",
  });
  await p.fill("Decision note", "Decision in progress");
  await p.modal.getByRole("checkbox").check();
  await p.click("Approve estimated time card");
  await expect(page.locator("#form-error")).toContainText("fresh estimate");
  await p.click("Cancel");
  await p.click("Estimate with rule");
  await expect(p.modal).toContainText("$241.00");
});
