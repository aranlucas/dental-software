"use strict";
const { test, expect } = require("./practice.cjs");

test("correcting a signed form keeps the line breaks in the patient's answer", async ({
  page,
  practice,
}) => {
  const { api, click, fill, button, modal } = practice;
  const medications = "Aspirin 81 mg\nWarfarin 5 mg";
  const template = await api("form-templates/create", {
    kind: "intake",
    title: "Medication list",
    body: "List your current medications.",
    fields: [{ key: "medications", label: "Medications", type: "text", required: true }],
  });
  const draft = await api("patient-forms/create", { patient_id: 1, template_id: template.id });
  const saved = await api(
    `patient-forms/${draft.id}`,
    { revision: draft.revision, answers: { medications } },
    "PUT",
  );
  const signed = await api(`patient-forms/${draft.id}/finalize`, {
    revision: saved.revision,
    signer_name: "Alex Rivera",
    signer_role: "patient",
    guardian_relationship: "",
    acknowledged: true,
    signature_method: "typed",
    strokes: [],
  });
  await page.evaluate(() => load());
  await click("Forms");
  await click("View form");
  await click("Start correction");
  await fill("Reason for correction", "Confirm the doses");
  await button("Save changes", modal).click();
  await expect(modal).not.toBeVisible();
  await expect(page.getByLabel("Medications *")).toHaveValue(medications);
  await practice.shot("form-correction");
  await click("Save draft answers");
  await expect(page.locator("#notice")).toHaveText("Draft saved.");
  const state = await api("state");
  const correction = state.patient_forms.find((f) => f.correction?.source_id === signed.id);
  expect(correction.answers.medications).toBe(medications);
});

test("a rejected search explains the problem in plain words", async ({ page, practice }) => {
  const { click, button, modal } = practice;
  await click("Find availability");
  await modal.locator("[name=provider]").fill("Dr. Morgan");
  await modal.locator("[name=operatory]").fill("Room 1");
  await modal.getByLabel("From date").fill("2030-01-08");
  await modal.getByLabel("Through date").fill("2030-01-02");
  await button("Save changes", modal).click();
  const error = page.locator("#form-error");
  await expect(error).not.toBeEmpty();
  await expect(error).not.toContainText("{");
  await page.locator("#cancel").click();

  await click("Chart");
  await page.getByLabel("Clinical history from date").fill("2030-01-08");
  await page.getByLabel("Clinical history through date").fill("2030-01-02");
  await click("Search history");
  await expect(page.locator("#clinical-history-results [role=alert]")).toHaveText(
    "History start must not follow end",
  );
});
