"use strict";
const { test, expect } = require("./practice.cjs");
test("packet rules create the right visit drafts, preselect a pass and keep other records private", async ({
  page,
  practice,
}) => {
  const { click, fill, modal, api, save, button, shot } = practice;
  const consent = async (title) =>
    api("form-templates/create", {
      kind: "consent",
      title,
      body: `Review ${title}.\nLine two.`,
      fields: [{ type: "text", key: "name", label: "Print your name", required: true }],
    });
  const welcome = await consent("Welcome agreement"),
    rights = await consent("Practice policies"),
    unrelated = await consent("Separate draft");
  await api("patient-forms/create", { template_id: unrelated.id, patient_id: 1 });
  await api("patient-forms/create", { template_id: welcome.id, patient_id: 4 });
  await page.evaluate(() => load());
  await click("Forms");
  await click("Packets");
  await click("Create packet");
  await fill("Packet name", "Patient check-in");
  await modal.getByLabel("Renewal").selectOption("visit");
  await modal.getByLabel(/Practice policies/).check();
  await modal.getByLabel(/Welcome agreement/).check();
  await save("Save packet");
  await click("Forms due");
  const section = page.locator("#content .panel").filter({ hasText: "Alex Rivera" });
  await expect(section).toContainText("Patient check-in");
  await button("Prepare packet", section).click();
  await modal.getByRole("checkbox").check();
  await save("Create drafts");
  await expect(section).toContainText("Ready");
  await shot("forms-due");
  await button("Print packet", section).click();
  await expect(page.locator("#work-paper article")).toHaveCount(2);
  await expect(page.locator("#work-paper")).toContainText("Line two.");
  await click("Close preview");
  await button("Share ready forms", section).click();
  await expect(modal.getByLabel(/Separate draft/)).not.toBeChecked();
  await expect(modal.getByLabel(/Welcome agreement/)).toBeChecked();
  await expect(modal.getByLabel(/Practice policies/)).toBeChecked();
  await click("Issue one-time pass");
  await expect(page.locator("#portal-pass-dialog")).toContainText("2 forms");
  await click("Done");
  const state = await api("state");
  const s = state.form_dispatches[0];
  expect(s.patient_id).toBe(1);
  expect(s.appointment_id).toBe(2);
  const forms = state.patient_forms.filter((f) => s.form_ids.includes(f.id));
  expect(forms.map((f) => f.template_id)).toEqual([welcome.id, rights.id]);
  await click("Packets");
  await click("Revise");
  await modal.getByLabel("Renewal").selectOption("months");
  await fill("Interval", "3");
  await save("Save new version");
  await expect(page.locator("#content")).toContainText("Every 3 months");
  await expect(page.locator("#content")).toContainText("Retired packets");
});
