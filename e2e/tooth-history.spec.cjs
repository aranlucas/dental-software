"use strict";
const { test, expect } = require("./practice.cjs");
const results = (page) => page.locator("#clinical-history-results");
async function createRecords(page, p) {
  const today = await page.evaluate(() => localDate()),
    yesterday = await page.evaluate(() => dayOffset(localDate(), -1));
  const finding = await p.api("tooth_findings", {
    patient_id: 1,
    tooth: "3",
    observed_date: yesterday,
    finding: "restoration",
    note: "Fictional observation",
  });
  const exam = await p.api("care/exams", {
    patient_id: 1,
    exam_date: yesterday,
    exam_type: "Periodic",
    subjective: "Patient question",
    objective: "Observed",
    assessment: "Specific <b>observation</b>",
    plan: "Review",
    attest: true,
    finding_ids: [finding.id],
  });
  await p.api("care/exams/" + exam.id + "/addenda", { patient_id: 1, body: "Later observation" });
  await p.api("procedures", {
    patient_id: 1,
    tooth: "13",
    code: "DEMO-13",
    description: "Different tooth",
    fee_cents: 7800,
  });
  await p.api("procedures", {
    patient_id: 1,
    tooth: "G",
    code: "DEMO-G",
    description: "Primary tooth example",
    fee_cents: 13300,
  });
  await page.evaluate(() => load());
  return { today, yesterday };
}
test("follow a tooth through findings, examination and addendum, including a date outside the original record", async ({
  page,
  practice: p,
}) => {
  const { today } = await createRecords(page, p);
  await p.click("Chart");
  await page.evaluate(() => act("tooth-select:3"));
  await p.click("History for 3");
  const list = results(page);
  await expect(list).toContainText("3 records");
  await expect(list).toContainText("Later observation");
  await expect(list).toContainText("Specific <b>observation</b>");
  await expect(list).not.toContainText("Different tooth");
  await list.getByText("Specific <b>observation</b>", { exact: true }).click();
  await expect(list).toContainText("Patient question");
  await p.shot("tooth-history");
  await page.locator("#history-kind").selectOption("exam_addenda");
  await p.click("Today only");
  await expect(list).toContainText("1 record ·");
  await expect(list).toContainText("Later observation");
  await expect(page.getByLabel("Clinical history from date")).toHaveValue(today);
  await p.click("Review / print history");
  const doc = page.locator("#clinical-print-document");
  await expect(doc).toContainText("Tooth filter · 3");
  await expect(doc).toContainText("Matched teeth · 3");
  await expect(doc).toContainText("Later observation");
  await expect(doc).not.toContainText("Patient question");
  await expect(doc).not.toContainText("Different tooth");
  await p.click("Back to chart");
  await expect(page.locator("#history-kind")).toHaveValue("exam_addenda");
  await p.click("Reset history");
  await expect(list).toContainText("Different tooth");
  await expect(page.locator("#history-teeth")).toHaveValue("");
});
test("select multiple teeth on a phone, expand ranges and reset the search when switching charts", async ({
  page,
  practice: p,
}) => {
  await createRecords(page, p);
  await p.click("Chart");
  await p.click("Dentition");
  for (const t of ["13", "G"]) await p.click(`Tooth ${t} · Unrecorded`);
  await p.click("View history");
  const list = results(page),
    field = page.locator("#history-teeth");
  await expect(field).toHaveValue("13,G");
  await expect(list).toContainText("2 records");
  await expect(list).toContainText("Different tooth");
  await expect(list).toContainText("Primary tooth example");
  await expect(list).not.toContainText("Later observation");
  await page.setViewportSize({ width: 390, height: 844 });
  await field.fill("3-A");
  await field.press("Enter");
  await expect(list.locator('[role="alert"]')).toContainText("Check 3-A");
  await field.fill("2-4, G");
  await p.click("Last 30 days");
  await expect(field).toHaveValue("2,3,4,G");
  await expect(list).toContainText("4 records");
  await expect(list).not.toContainText("Different tooth");
  await page.locator("#history-tools").scrollIntoViewIfNeeded();
  await p.shot("history-phone");
  expect(
    await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth + 1),
  ).toBe(true);
  await page.setViewportSize({ width: 1280, height: 780 });
  await page.locator("#patient-select").selectOption("4");
  await expect(page.locator("#history-teeth")).toHaveValue("");
  await expect(page.locator("#history-from")).toHaveValue("");
  await expect(list).not.toContainText("Primary tooth example");
});
test("a delayed filter or print response cannot repopulate history for another tooth or patient", async ({
  page,
  practice: p,
}) => {
  await createRecords(page, p);
  await p.click("Chart");
  const list = results(page),
    field = page.locator("#history-teeth");
  await expect(list).toContainText("Later observation");
  let resume, started;
  const slow = new Promise((r) => {
      resume = r;
    }),
    pending = new Promise((r) => {
      started = r;
    });
  await page.route(/\/api\/patients\/1\/clinical-history\?.*teeth=G/, async (route) => {
    const response = await route.fetch();
    started();
    await slow;
    await route.fulfill({ response });
  });
  await field.fill("G");
  await p.click("Search history");
  await pending;
  await field.fill("13");
  await p.click("Search history");
  await expect(list).toContainText("Different tooth");
  const delivered = page.waitForResponse((r) => r.url().includes("teeth=G"));
  resume();
  await delivered;
  await expect(list).not.toContainText("Primary tooth example");
  let release, begin;
  const hold = new Promise((r) => {
      release = r;
    }),
    signal = new Promise((r) => {
      begin = r;
    });
  await page.route(/\/clinical-history\/print\?/, async (route) => {
    const response = await route.fetch();
    begin();
    await hold;
    await route.fulfill({ response });
  });
  await p.click("Review / print history");
  await signal;
  await page.locator("#patient-select").selectOption("4");
  const returned = page.waitForResponse((r) => r.url().includes("clinical-history/print"));
  release();
  await returned;
  await expect(list).toContainText("All clinical records");
  await expect(page.locator("#clinical-print-document")).toHaveCount(0);
  await expect(page.locator("#content")).not.toContainText("Different tooth");
});
