"use strict";
const { test, expect } = require("./practice.cjs");
const fields = [
  {
    key: "preference",
    label: "Contact preference",
    type: "select",
    options: ["Call", "Text", "None"],
    required: true,
  },
  {
    key: "evening",
    label: "After five",
    type: "checkbox",
    required: false,
    show_if: { field: "preference", values: ["Call", "Text"] },
  },
  {
    key: "details",
    label: "Morning details",
    type: "text",
    required: true,
    show_if: { field: "evening", values: [false] },
  },
  {
    key: "visit",
    label: "Evening date",
    type: "date",
    required: true,
    show_if: { field: "evening", values: [true] },
  },
];
async function seed({ api }) {
  const template = await api("form-templates/create", {
    kind: "intake",
    title: "Returning patient",
    body: "Contact preferences",
    fields,
  });
  return await api("patient-forms/create", { patient_id: 1, template_id: template.id });
}
test("author and preview follow-up questions without filing sample answers, then sign at the desk", async ({
  page,
  practice,
}) => {
  const { click, modal, save, fill, shot, api } = practice;
  await click("Forms");
  await click("+ Template");
  await fill("Template title", "Returning patient");
  await fill("Staff-authored form text", "Where may we reach you?");
  const rows = modal.locator(".schema-row");
  for (const [i, q] of fields.entries()) {
    await click("+ Add field");
    const row = rows.nth(i);
    await row.getByLabel("Label", { exact: true }).fill(q.label);
    await row.getByLabel("Field key").fill(q.key);
    await row.getByRole("combobox", { name: "Type", exact: true }).selectOption(q.type);
    if (q.options) await row.getByLabel("Select choices (one per line)").fill(q.options.join("\n"));
    if (q.required) await row.getByLabel("Required", { exact: true }).check();
    if (q.show_if) {
      await row.getByLabel("Show this question").selectOption(q.show_if.field);
      for (const value of q.show_if.values) {
        const name = value === true ? "Checked" : value === false ? "Unchecked" : value;
        await row.getByRole("checkbox", { name, exact: true }).check();
      }
    }
  }
  await shot("question-editor");
  await click("Preview questions");
  const preview = modal.locator(".question-example");
  await expect(preview).toBeVisible();
  await expect(preview.locator('[name="sample_evening"]')).toBeHidden();
  await preview.getByRole("combobox").selectOption("Call");
  await preview.getByLabel("Morning details *").fill("Preview only");
  await preview.getByLabel("After five").check();
  await expect(preview.getByLabel("Morning details *")).toBeHidden();
  await expect(preview.getByLabel("Evening date *")).toBeVisible();
  await shot("question-preview");
  await save();
  const state = await api("state");
  expect(state.patient_forms).toHaveLength(0);
  expect(state.form_template_versions.at(-1).fields).toEqual(fields);
  await click("+ Patient form");
  await save();
  await click("View form");
  const answers = page.locator("#patient-answers");
  await answers.getByRole("combobox").selectOption("Text");
  const morning = answers.getByLabel("Morning details *");
  await expect(morning).toHaveValue("");
  await morning.fill("Fictional sample");
  await answers.getByLabel("After five").check();
  await expect(morning).toBeHidden();
  await expect(morning).toHaveValue("");
  await answers.getByLabel("Evening date *").fill("2027-03-20");
  await click("Review and attest");
  await expect(page.locator("#content")).not.toContainText("Morning details");
  await expect(page.locator("#content")).toContainText("2027-03-20");
  await page.locator("#attestation-form [name=signer_name]").fill("Alex Rivera");
  await page.locator("#signature-method").selectOption("typed");
  await page.locator("#attestation-form [name=acknowledged]").check();
  await click("Finalize captured attestation");
  await expect(page.locator("#content")).toContainText("Captured attestation");
  const signed = (await api("state")).patient_forms.at(-1);
  expect(signed.answers).toEqual({ preference: "Text", evening: true, visit: "2027-03-20" });
});

test("a phone template revision retains multiple conditions and flags a move ahead of its source", async ({
  page,
  practice,
}) => {
  await seed(practice);
  await page.evaluate(() => load());
  await practice.click("Forms");
  await page.setViewportSize({ width: 375, height: 812 });
  await practice.click("New version");
  const rows = practice.modal.locator(".schema-row");
  await expect(rows.nth(1).getByRole("checkbox", { name: "Call", exact: true })).toBeChecked();
  await expect(rows.nth(1).getByRole("checkbox", { name: "Text", exact: true })).toBeChecked();
  await rows.nth(1).getByRole("button", { name: "Move up" }).click();
  await expect(rows.first()).toContainText("Choose an earlier checkbox");
  await rows.first().getByRole("button", { name: "Move down" }).click();
  await expect(rows.nth(1)).toContainText("Choose at least one answer");
  await rows.nth(1).getByRole("checkbox", { name: "Call", exact: true }).check();
  await practice.shot("question-editor-phone");
  expect(
    await practice.modal.evaluate((el) => el.scrollWidth - el.clientWidth),
  ).toBeLessThanOrEqual(1);
  await practice.save();
  const state = await practice.api("state");
  expect(state.form_template_versions.at(-1).fields[1].show_if.values).toEqual(["Call"]);
  expect(state.patient_forms[0].template_snapshot.fields[1].show_if.values).toEqual([
    "Call",
    "Text",
  ]);
});
test("portal branching clears nested values before signing and excludes hidden questions on the personal copy", async ({
  page,
  practice,
  practiceURL,
}) => {
  const f = await seed(practice);
  const { pass } = await practice.api("portal/issue", {
    patient_id: 1,
    form_ids: [f.id],
    show_balance: false,
  });
  await page.setViewportSize({ width: 375, height: 812 });
  await page.goto(practiceURL + "/portal.html");
  const { click, fill, shot } = practice;
  await fill("Patient pass", pass);
  await click("Open my portal");
  await click("Review form");
  const pref = page.getByRole("combobox", { name: "Contact preference" });
  await pref.selectOption("Text");
  await fill("Morning details", "Discard this");
  const evening = page.getByRole("checkbox", { name: /After five/ });
  await evening.check();
  await fill("Evening date", "2027-03-20");
  await pref.selectOption("None");
  await expect(page.locator('[name="answer-evening"]')).toBeDisabled();
  await expect(page.locator('[name="answer-visit"]')).toBeDisabled();
  await pref.selectOption("Call");
  await expect(evening).not.toBeChecked();
  await expect(page.getByLabel("Morning details")).toHaveValue("");
  await fill("Morning details", "Before 9");
  await fill("Your full name", "Alex Rivera");
  await page.getByRole("checkbox", { name: /I reviewed/ }).check();
  await shot("question-portal-phone");
  await click("Sign & submit");
  await click("View signed form");
  await expect(page.locator(".signed-form-copy")).toContainText("Before 9");
  await expect(page.locator(".signed-form-copy")).not.toContainText("Evening date");
  expect((await practice.api("state")).patient_forms[0].answers).toEqual({
    preference: "Call",
    evening: false,
    details: "Before 9",
  });
});
