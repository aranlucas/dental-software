"use strict";
const { test, expect } = require("./practice.cjs");
const fs = require("node:fs/promises");
async function setup(page, p) {
  const { click, api } = p;
  const today = await page.evaluate(() => localDate());
  const start = await page.evaluate(() => dayOffset(localDate(), 1) + "T13:00");
  const q = {
    received_on: today,
    assignee_id: 1,
    next_on: today,
    note: "Nonpublic front office memo",
    details: {
      contact: {
        name: "Visitor Example",
        dob: "1983-06-24",
        email: "visitor@example.test",
        callback: "none",
      },
      interest: "New visit",
    },
    confirm: true,
  };
  const first = await api("prospects/new", {
    ...q,
    channel: "phone",
    request_id: "conversion-report-mobile1",
  });
  await api("prospects/new", { ...q, channel: "email", request_id: "conversion-report-mobile2" });
  const called = await api("prospects/update", {
    id: first.id,
    revision: 1,
    method: "incoming_call",
    action: "contacted",
    assignee_id: 1,
    next_on: today,
    note: "Private note",
    confirm: true,
  });
  const ref = { id: called.id, revision: called.revision };
  const pre = await api("prospects/review", ref);
  const r = await api("prospects/register", {
    ...ref,
    digest: pre.digest,
    new_status: "active",
    note: "Chart review",
    assign_source: false,
    confirm: true,
    appointment: {
      start,
      minutes: 30,
      reason: "New patient",
      operatory: "Room 1",
      provider: "Dr. Morgan",
    },
    request_id: "conversion-report-approve1",
  });
  await click("Reports");
  await click("Inquiry results");
  await click("Refresh");
  const host = page.locator(".lead-results");
  await expect(host.locator("#lead-drill")).toContainText("Visitor Example");
  return { host, r };
}
test("filter and drill through inquiry stages and print and export aggregate counts without chart details", async ({
  page,
  practice,
}) => {
  const { click, shot } = practice;
  const { host } = await setup(page, practice);
  await expect(host.locator(".rcm-summary").first()).toContainText("1 distinct chart");
  await expect(host.locator(".rcm-summary").first()).toContainText("0.0%");
  await shot("inquiry-summary");
  await click("Phone");
  const details = host.locator("#lead-drill");
  await expect(details).toContainText("Phone · 1–1");
  await expect(details).toContainText("New chart");
  await expect(details).not.toContainText("Private note");
  await click("All groups");
  const [download] = await Promise.all([page.waitForEvent("download"), click("Summary CSV")]);
  const text = await fs.readFile(await download.path(), "utf8");
  expect(text).toContain("Logged responses");
  expect(text).toContain("Phone");
  expect(text).not.toMatch(/Visitor Example|Nonpublic|visitor@example|Private note/);
  await click("Print summary");
  await expect(page.locator("#work-paper")).toContainText("Registered");
  await expect(page.locator("#work-paper")).not.toContainText("Visitor Example");
  await click("Close preview");
  await host.locator("[name=stage]").selectOption("booked");
  await click("Apply filters");
  await click("First visit");
  await expect(page.locator(".first-visits")).toContainText("Current first visit");
});
test("a cancelled visit leaves the booked count and appears in the phone worklist", async ({
  page,
  practice,
}) => {
  const { api, click, shot } = practice;
  const { host, r } = await setup(page, practice);
  const visit = (await api("state")).appointments.find((a) => a.id === r.appointment_id);
  await api(`appointments/${visit.id}/edit`, { status: "cancelled", expected_appointment: visit });
  await click("Refresh");
  await expect(host.locator("#lead-drill")).toContainText("Cancelled");
  await page.setViewportSize({ width: 390, height: 844 });
  await host.locator("[name=stage]").selectOption("unbooked");
  await click("Apply filters");
  await expect(host.locator("#lead-drill")).toContainText("1–1 of 1");
  await expect(host.locator(".rcm-summary").first()).toContainText("Booked0");
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
  await shot("inquiry-funnel-phone");
  await click("Inquiry");
  await expect(page.locator(".inq-host")).toContainText("Inquiry details");
});
