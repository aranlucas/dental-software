"use strict";
const { test, expect } = require("./practice.cjs");
const fs = require("node:fs/promises");
async function begin(page, p) {
  const { click, api } = p;
  const [today, start] = await page.evaluate(() => [
    localDate(),
    dayOffset(localDate(), 2) + "T11:00",
  ]);
  const source = await api("sources/directory", {
    active: true,
    details: { kind: "campaign", name: "Community fair" },
    request_id: "campaign-fair-first-visit",
    confirm: true,
  });
  const inquiry = await api("prospects/new", {
    received_on: today,
    next_on: today,
    assignee_id: 1,
    channel: "website",
    details: {
      contact: {
        name: "Referral Example",
        dob: "1982-10-02",
        callback: "none",
        phone: "202-555-0148",
      },
      interest: "Office hours",
      source_version_id: source.id,
    },
    note: "Private intake note",
    request_id: "campaign-schedule-inquiry",
    confirm: true,
  });
  const ref = { id: inquiry.id, revision: inquiry.revision };
  const r = await api("prospects/review", ref);
  await api("prospects/register", {
    ...ref,
    digest: r.digest,
    new_status: "prospective",
    assign_source: false,
    note: "Verified identity",
    appointment: {
      start,
      minutes: 30,
      reason: "Welcome",
      operatory: "Room 1",
      provider: "Dr. Morgan",
    },
    request_id: "campaign-register-chart",
    confirm: true,
  });
  await page.evaluate(() => load());
  await click("Reports");
  await click("Campaign results");
  await expect(page.locator("#mk-report")).toContainText("Community fair");
  await expect(page.locator("#mk-report")).toContainText("1 booked");
  return source;
}
async function expense(p, s) {
  const { click, fill, modal, save } = p;
  await click("Record expense");
  await modal.locator("select[name=source_version_id]").selectOption(String(s.id));
  await fill("Expense reference", "April test");
  await fill("Expense amount ($)", "120.50");
  await fill("Evidence or note", "Internal memo");
  await modal.locator("[name=confirm]").check();
  await save("Record cost");
}
test("follow a new inquiry into a campaign report and revise budget and cost without a posting", async ({
  page,
  practice: p,
}) => {
  const { click, modal, save, fill, api, shot } = p;
  const s = await begin(page, p);
  await expect(page.locator(".mk-warning")).toContainText("without recorded costs");
  await expense(p, s);
  await expect(page.locator("#mk-report")).toContainText("$120.50");
  await expect(page.locator(".mk-warning")).toHaveCount(0);
  await click("Set budget");
  await modal.locator("select[name=source_version_id]").selectOption(String(s.id));
  await fill("Monthly budget ($)", "350");
  await fill("Evidence or note", "Approved plan");
  await modal.locator("[name=confirm]").check();
  await save("Save budget");
  await expect(page.locator("#mk-report")).toContainText("$350.00");
  await shot("campaign-desktop");
  await click("Details");
  await expect(page.locator("#mk-report")).toContainText("Cost per booking");
  await expect(page.locator("#mk-report")).toContainText("April test");
  await click("All results");
  await click("Expense history");
  await click("Correct");
  await fill("Expense amount ($)", "85.50");
  await fill("Reason for change", "Updated cost");
  await modal.locator("[name=confirm]").check();
  await save("Save correction");
  await expect(page.locator(".mk")).toContainText("Replaced");
  await click("View results");
  await expect(page.locator("#mk-report")).toContainText("$85.50");
  await click("Expense history");
  await click("Void");
  await fill("Reason to void", "Wrong source");
  await modal.locator("[name=confirm]").check();
  await save("Void expense");
  await click("View results");
  await expect(page.locator(".mk-warning")).toBeVisible();
  expect((await api("state")).ledger).toHaveLength(0);
});
test("group by month and export an aggregate without the caller, contact details or internal memo", async ({
  page,
  practice: p,
}) => {
  const s = await begin(page, p);
  await expense(p, s);
  await page.setViewportSize({ width: 390, height: 844 });
  const { click, shot } = p;
  await page.locator("#mk-query [name=group]").selectOption("month");
  await click("Run report");
  await expect(page.locator("#mk-report")).toContainText("$120.50");
  await shot("campaign-mobile");
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
  const [d] = await Promise.all([page.waitForEvent("download"), click("CSV")]);
  const body = await fs.readFile(await d.path(), "utf8");
  expect(body).toContain("Community fair");
  expect(body).toContain("120.50");
  expect(body).not.toMatch(/Referral Example|202-555|Private intake note|Internal memo/);
  await click("Print");
  await expect(page.locator("#work-paper")).toContainText("Community fair");
  await click("Close preview");
  await click("Details");
  await click("Open inquiry");
  await expect(page.locator(".inq-host")).toContainText("Referral Example");
});
