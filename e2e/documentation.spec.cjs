"use strict";
const { readFile } = require("node:fs/promises");
const { test, expect } = require("./practice.cjs");
async function records(p, page) {
  const { api, click } = p;
  const visit = (await api("state")).appointments[0];
  await api("appointments/2/edit", {
    status: "completed",
    expected_appointment: visit,
    procedure_ids: [3],
  });
  await api("procedures/6/complete", {});
  await page.evaluate(() => load());
  await click("Inbox");
  await click("Note review");
  await click("Documentation report");
  await expect(page.locator("#dn-results")).toContainText("3 completed records");
}
test("drill into missing notes, group one encounter, complete the draft and reconcile counts with signed progress", async ({
  practice: p,
  page,
}) => {
  const { api, click, modal, button, save, shot } = p;
  await records(p, page);
  const initial = await api("state");
  await shot("dn-main");
  const detail = page.locator("#dn-detail");
  await expect(detail).toContainText("Jamie Chen");
  await click("Dr. Morgan · Missing · 2");
  await expect(detail).not.toContainText("Jamie Chen");
  await click("Select missing");
  await click("Assign drafts");
  await expect(modal.locator("[name=group]")).toBeChecked();
  await expect(modal).toContainText("Alex Rivera");
  await modal.locator("[name=confirm]").check();
  await save("Create drafts");
  await expect(detail).toContainText("Incomplete");
  const q = await api("state");
  expect(q.note_drafts).toHaveLength(1);
  const draft = q.note_drafts[0];
  expect(draft.content.procedure_ids).toEqual([3]);
  expect(draft.content.appointment_id).toBe(2);
  await page.locator("#dn-filters [name=scope]").selectOption("notes");
  await expect(detail).toContainText("No wording yet");
  await button("Draft #" + draft.id, detail).click();
  await expect(button("Review & sign")).toHaveCount(0);
  await click("Edit draft");
  await modal.getByLabel("Note text").fill("Sample clinical observations, withheld in counts.");
  await save("Save draft");
  await click("Review & sign");
  await modal.getByLabel(/Sign as Practice Admin/).check();
  await save("Sign and lock");
  await click("Reports");
  await click("Clinical notes");
  await expect(page.locator("#dn-groups")).toContainText("1 note");
  await page.locator("#dn-filters [name=scope]").selectOption("care");
  await click("Dr. Morgan · Signed · 2");
  await expect(detail).toContainText("2 records");
  await expect(detail).not.toContainText("Sample clinical observations");
  const [file] = await Promise.all([page.waitForEvent("download"), click("Export counts")]);
  const csv = await readFile(await file.path(), "utf8");
  expect(csv).toContain('"Dr. Morgan"');
  expect(csv).not.toContain("Rivera");
  expect(csv).not.toContain("observations");
  await click("Print records");
  const paper = page.locator("#work-paper");
  await expect(paper).toContainText("Alex Rivera");
  await expect(paper).not.toContainText("Jamie Chen");
  await expect(paper).not.toContainText("Sample clinical observations");
  expect((await api("state")).ledger).toEqual(initial.ledger);
});
test("change reporting exclusions, find the skipped code and restore it on a phone", async ({
  practice: p,
  page,
}) => {
  const { click, modal, save, shot, api } = p;
  await records(p, page);
  await click("Excluded codes");
  await modal.getByLabel("Excluded codes", { exact: true }).fill("demo-exam");
  await modal.locator("[name=reason]").fill("Example practice rule");
  await modal.locator("[name=confirm]").check();
  await save("Save exclusions");
  await expect(page.locator("#dn-detail")).toContainText("1 record");
  await page.setViewportSize({ width: 390, height: 844 });
  await page.locator("#dn-filters [name=status]").selectOption("excluded");
  const details = page.locator("#dn-detail");
  await expect(details).toContainText("2 records");
  await expect(details).toContainText("Jamie Chen");
  await expect(details.getByRole("checkbox")).toHaveCount(0);
  await details.scrollIntoViewIfNeeded();
  await shot("dn-phone");
  expect(await page.evaluate(() => document.body.scrollWidth <= innerWidth + 2)).toBe(true);
  await click("Excluded codes");
  await modal.locator("[name=codes]").fill("");
  await modal.locator("[name=reason]").fill("Review all completed work");
  await modal.locator("[name=confirm]").check();
  await save("Save exclusions");
  await click("Clear filters");
  await expect(details).toContainText("3 records");
  expect((await api("state")).documentation_policies).toHaveLength(2);
});
test("a concurrent draft invalidates assignment and print before either side effect", async ({
  practice: p,
  page,
}) => {
  const { click, modal, button, api } = p;
  await records(p, page);
  await click("Select missing");
  await click("Assign drafts");
  const today = await page.evaluate(() => localDate());
  await api("care/drafts", {
    patient_id: 1,
    request_id: "clinical-report-late-01",
    content: {
      title: "Separate workstation",
      body: "Review",
      service_date: today,
      provider: "Dr. Morgan",
      appointment_id: 2,
      procedure_ids: [],
      answers: [],
    },
  });
  await modal.locator("[name=confirm]").check();
  await click("Create drafts");
  await expect(modal.locator("#form-error")).toContainText("changed");
  expect((await api("state")).note_drafts).toHaveLength(1);
  await page.keyboard.press("Escape");
  await click("Print records");
  await button("Print", page.locator("#work-paper")).click();
  await expect(page.locator("#notice")).toContainText("Documentation changed");
  await click("Run report");
  await expect(page.locator("#dn-detail")).toContainText("Unsigned");
});
