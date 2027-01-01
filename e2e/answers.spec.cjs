"use strict";
const { test, expect } = require("./practice.cjs");
test("link a signed template, send answers for independent review and preserve the source", async ({
  page,
  practice,
}) => {
  const { api, click, modal, save, button, shot } = practice;
  const fields = {
    contact: "Current phone",
    notes: "Reported conditions",
    rx: "Current medications",
    alerts: "Reported allergies",
    private: "Message for dentist",
  };
  const template = await api("form-templates/create", {
    kind: "intake",
    title: "Returning visit intake",
    body: "Check your answers.",
    fields: Object.entries(fields).map(([key, label]) => ({
      key,
      label,
      type: "text",
      required: false,
    })),
  });
  const draft = await api("patient-forms/create", { patient_id: 1, template_id: template.id });
  const updated = await api(
    `patient-forms/${draft.id}`,
    {
      revision: 1,
      answers: {
        contact: "555-0100",
        rx: "Example A\nExample B",
        notes: "Example conditions",
        alerts: "Example allergy",
        private: "Exclude this answer",
      },
    },
    "PUT",
  );
  const source = await api(`patient-forms/${draft.id}/finalize`, {
    revision: updated.revision,
    signer_name: "Alex Rivera",
    signer_role: "patient",
    guardian_relationship: "",
    acknowledged: true,
    signature_method: "typed",
    strokes: [],
  });
  await page.evaluate(() => load());
  await click("Forms");
  await click("Signed intakes");
  await click("Link questions");
  for (const [label, key] of [
    ["Primary phone", "contact"],
    ["Allergies", "alerts"],
    ["Health conditions", "notes"],
    ["Medications", "rx"],
  ]) {
    await modal.getByRole("combobox", { name: label, exact: true }).selectOption(key);
  }
  await modal.getByRole("checkbox").check();
  await save("Save field links");
  await click("Inspect links");
  await expect(page.locator("#work-paper")).toContainText("Current phone");
  await click("Close preview");
  await click("Review answers");
  await expect(modal).not.toContainText("Exclude this answer");
  await modal.getByLabel("Send contact answers for review").check();
  await modal.getByLabel("Send health answers for review").check();
  await modal.getByLabel(/I checked this patient/).check();
  await shot("map-answers");
  await save("Send to intake review");
  await expect(button("Review answers")).toHaveCount(0);
  const state = await api("state");
  expect(state.patient_forms[0]).toEqual(source);
  expect(state.health_intakes[0].report.medications).toBe("Example A\nExample B");
  expect(state.patients[0].phone).not.toBe("555-0100");
  await click("View handoff");
  await expect(page.locator("#content")).toContainText("Contact details");
  await expect(page.locator("#content")).toContainText("Health history");
  await button(`Form #${source.id}`).first().click();
  await expect(page.locator("#content")).toContainText("Returning visit intake");
});
