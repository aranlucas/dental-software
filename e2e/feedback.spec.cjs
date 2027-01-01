"use strict";
const { test, expect } = require("./practice.cjs");
const { readFile } = require("node:fs/promises");
async function complete(api) {
  const a = (await api("state")).appointments[0],
    day = a.start.slice(0, 10);
  await api("appointments/2/edit", {
    expected_appointment: a,
    procedure_ids: [3],
    time_locked: true,
  });
  await api("appointments/2/attendance", { action: "arrive", revision: 0 });
  await api("appointments/2/attendance", { action: "seat", revision: 1 });
  const v = (await api("departures/day?day=" + day)).visits.find((r) => r.id === 2);
  await api("departures/update", {
    day,
    appointment_id: 2,
    patient_id: 1,
    digest: v.digest,
    action: "complete",
    confirm: true,
    request_id: "survey-completed-visit",
  });
}
async function issue(page, p, linked) {
  await p.click("Issue survey pass");
  if (linked) await p.modal.getByLabel("Completed visit").selectOption("2");
  await p.modal.locator("[name=confirm]").check();
  await p.save("Create pass");
  return page.getByLabel("One-time survey pass", { exact: true }).inputValue();
}
async function enter(page, pass) {
  await page.getByLabel("One-time pass", { exact: true }).fill(pass);
  await page.getByRole("button", { name: "Open survey" }).click();
  await expect(page.locator("#response")).toBeVisible();
  await expect(page.locator("main")).not.toContainText(/Alex|Morgan|Rivera|202-555|Internal note/);
}
test("publish a visit questionnaire, collect one private comment and export numeric answers only", async ({
  page,
  practice: p,
  practiceURL,
}) => {
  const { api, click, fill, save, modal, shot } = p;
  await complete(api);
  await page.evaluate(() => load());
  await click("Manage");
  await click("Patient surveys");
  await click("Use visit starter");
  await fill("Introduction", "Thank you for taking a moment to share feedback.");
  await click("Preview questions");
  await expect(modal.locator("#sv-preview fieldset")).toHaveCount(4);
  await fill("Internal version note", "Internal note");
  await modal.locator("[name=confirm]").check();
  await save("Save survey");
  await expect(page.locator("#content")).toContainText("Visit feedback");
  await click("Survey passes");
  const pass = await issue(page, p, true);
  await click("Done");
  await expect(page.locator(".sv")).toContainText("Unused");
  const guest = await page.context().newPage();
  await guest.setViewportSize({ width: 375, height: 780 });
  await guest.goto(practiceURL + "/survey.html");
  await enter(guest, pass);
  await guest
    .locator(".sv-question")
    .first()
    .getByRole("radio", { name: "4", exact: true })
    .check();
  await guest
    .locator(".sv-question")
    .nth(1)
    .getByRole("radio", { name: "10", exact: true })
    .check();
  await guest.getByLabel("Welcome and check-in").check();
  await guest.getByLabel("Checkout", { exact: true }).check();
  await guest.locator("textarea").fill("A private compliment <svg onload=alert()>");
  await guest.getByLabel(/practice to follow up/).check();
  await guest.getByLabel(/I checked/).check();
  expect(await guest.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(375);
  if (process.env.ENAMEL_EVIDENCE)
    await guest.screenshot({
      path: process.env.ENAMEL_EVIDENCE + "/survey-mobile.png",
      fullPage: true,
    });
  await guest.getByRole("button", { name: "Submit feedback" }).click();
  await expect(guest.locator("#problem")).toContainText("Feedback received");
  await expect(guest.locator("#response")).toHaveCount(0);
  await guest.close();
  await page.evaluate(() => load());
  await expect(page.locator(".sv")).toContainText("No visits available");
  await click("View results");
  await expect(page.locator(".rcm-summary")).toContainText("Satisfied100%");
  await expect(page.locator(".rcm-summary")).toContainText("Net Promoter Score100");
  await expect(page.locator(".sv")).toContainText("Requested");
  await shot("survey-results");
  await click("Read response");
  await expect(modal).toContainText("A private compliment <svg");
  await expect(modal.locator("svg")).toHaveCount(0);
  await click("Done");
  await click("Print summary");
  await expect(page.locator("#work-paper")).not.toContainText(/Alex|private compliment/);
  await click("Close preview");
  const [file] = await Promise.all([page.waitForEvent("download"), click("Export counts")]);
  const csv = await readFile(await file.path(), "utf8");
  expect(csv).toContain("Welcome and check-in");
  expect(csv).not.toMatch(/Rivera|private compliment|Internal note/);
  await page.setViewportSize({ width: 375, height: 780 });
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(375);
});
test("edit, reorder and publish an aggregate survey, sign out and hand off a single-use pass", async ({
  page,
  practice: p,
}) => {
  const { api, click, fill, save, modal, shot } = p;
  await click("Manage");
  await click("Patient surveys");
  await click("New survey");
  await fill("Survey name", "Welcome feedback");
  await fill("Question 1", "Rate the experience");
  await modal.getByLabel("Response storage").selectOption("unlinked");
  await click("Add question");
  await fill("Question 2", "Preferred checklist");
  await modal.getByLabel("Answer type").last().selectOption("choice");
  await modal
    .getByLabel(/Choices · one per line/)
    .last()
    .fill("Paper\nOn screen");
  await click("Move up");
  await expect(modal.locator("[name=prompt_0]")).toHaveValue("Preferred checklist");
  await shot("survey-editor");
  await fill("Internal version note", "Internal note");
  await modal.locator("[name=confirm]").check();
  await save("Save survey");
  await click("Survey passes");
  const pass = await issue(page, p, false);
  await click("Sign out & open survey");
  await expect(page).toHaveURL(/\/survey\.html$/);
  await enter(page, pass);
  await expect(page.locator("#response textarea")).toHaveCount(0);
  await expect(page.locator("#response [name=followup]")).toHaveCount(0);
  await page.getByLabel("On screen").check();
  await page.getByRole("radio", { name: "3", exact: true }).check();
  await page.getByLabel(/I checked/).check();
  await click("Submit feedback");
  await expect(page.locator("#problem")).toContainText("Feedback received");
  await fill("One-time pass", pass);
  await click("Open survey");
  await expect(page.locator("#problem")).toContainText("expired");
  await api("state", undefined, "GET", 401);
});
