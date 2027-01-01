"use strict";
const { test, expect } = require("./practice.cjs"),
  fs = require("node:fs/promises");
test("credit the latest attempt, change breakdowns, export totals and recheck later cancellations", async ({
  page,
  practice,
}) => {
  const { api, click, shot } = practice;
  const report = await api("unbooked/queue");
  const chart = report.rows[0];
  await api("unbooked/record", {
    patient_id: chart.patient_id,
    digest: chart.digest,
    confirm: true,
    action: "connected",
    note: "Staff conversation",
    channel: "phone",
    request_id: "treatment-results-message-1",
  });
  const visit = (await api("state")).appointments[0];
  await api("appointments/2/edit", {
    procedure_ids: [3],
    expected_appointment: visit,
    time_locked: true,
  });
  await page.evaluate(() => load());
  await click("Reports");
  await click("Treatment results");
  const root = page.locator("#tr-page"),
    details = root.locator("#tr-body");
  await expect(details).toContainText("1 visit");
  await expect(details).toContainText("100.0% of 1 patient");
  await root.getByLabel("Group results by").selectOption("channel");
  await root.getByLabel("Booking window (days)").fill("30");
  await click("Run report");
  await expect(root).toContainText("30-day booking window");
  await expect(details.locator("progress")).toHaveAttribute("value", "8500");
  await details.locator("details>summary").click();
  await expect(details).toContainText("Scheduled");
  await expect(details).not.toContainText("Staff conversation");
  const table = details.locator(".table-wrap").first();
  expect(await table.evaluate((node) => node.scrollWidth <= node.clientWidth + 1)).toBe(true);
  await shot("returns-report");
  await click("Print results");
  const paper = page.locator("#work-paper");
  await expect(paper).toContainText("$85.00");
  await expect(paper).not.toContainText("Alex Rivera");
  await click("Close preview");
  const [file] = await Promise.all([page.waitForEvent("download"), click("Export totals")]);
  const csv = await fs.readFile(await file.path(), "utf8");
  expect(csv).toContain("85.00");
  expect(csv).toContain("Phone");
  expect(csv).not.toContain("Alex Rivera");
  expect(csv).not.toContain("202-555");
  await api("appointments/2/edit", {
    status: "cancelled",
    expected_appointment: (await api("state")).appointments[0],
  });
  await click("Print results");
  await expect(page.locator("#notice")).toContainText("Outreach or appointments changed");
  await click("Refresh results");
  await expect(details).toContainText("No matched booking");
  await expect(details).not.toContainText("$85.00");
});
