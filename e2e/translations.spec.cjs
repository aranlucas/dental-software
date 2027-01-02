"use strict";
const { test, expect } = require("./practice.cjs");
const { schema, wording, seed, view, attest } = require("./translations.cjs");
test("review original and Spanish labels together, then sign the chosen wording with the original answer keys", async ({
  page,
  practice: p,
}) => {
  const { modal, click, save } = p;
  await seed(p, "Spanish", false);
  await view(page, p);
  await click("Add language");
  for (const [label, value] of [
    ["Language code", "es"],
    ["Name shown to patients", "Español"],
    ["Staff language label", "Spanish"],
    ["Translated title", wording.title],
    ["Translated introduction", wording.body],
    ["Question 1", wording.fields[0].label],
    ["Question 1, choice 1", "Teléfono"],
    ["Question 1, choice 2", "En persona"],
    ["Question 2", "Mejor hora"],
    ["Question 3", "Confirmo"],
  ]) {
    await modal.getByRole("textbox", { name: label, exact: true }).fill(value);
  }
  await modal.getByText("Read translated wording").click();
  await expect(modal.locator("#form-lang-preview")).toContainText("En persona");
  await modal.getByLabel(/I reviewed the complete/).check();
  await p.shot("translation-edit");
  await save("Publish translation");
  await expect(page.locator(".form-lang-row")).toContainText("Español");
  await click("Read wording");
  await expect(page.locator("#work-paper")).toContainText("Mejor hora");
  await click("Close preview");
  await click("Patient forms");
  await click("+ Patient form");
  await save();
  await click("View form");
  const answers = page.locator("#patient-answers"),
    choice = answers.getByRole("combobox");
  await expect(page.locator("#content")).toContainText("Bienvenido de nuevo");
  await expect(page.locator(".form-lang-banner")).toContainText("Español");
  await choice.selectOption({ label: "Teléfono" });
  await answers.getByLabel("Mejor hora").fill("Antes de las diez");
  await choice.selectOption({ label: "En persona" });
  await expect(answers.getByLabel("Mejor hora")).toBeHidden();
  await choice.selectOption({ label: "Teléfono" });
  await expect(answers.getByLabel("Mejor hora")).toHaveValue("");
  await answers.getByLabel("Mejor hora").fill("Por la mañana");
  await answers.getByLabel(/Confirmo/).check();
  await p.shot("translation-draft");
  await attest(page, p);
  await expect(page.locator(".form-answer-grid")).toContainText("Teléfono");
  const signed = (await p.api("state")).patient_forms[0];
  expect(signed.answers).toEqual({ contact: "Phone", timing: "Por la mañana", consent: true });
  expect(signed.translation.content).toEqual(wording);
  expect(signed.template_snapshot.fields).toEqual(schema.fields);
});
test("recover from replaced wording without clearing prior entries until staff explicitly confirm", async ({
  page,
  practice: p,
}) => {
  const { blank, revise } = await seed(p);
  await blank();
  await view(page, p, "Patient forms");
  await p.click("View form");
  await page.locator("#patient-answers select").selectOption("Phone");
  await page.getByLabel("Mejor hora").fill("Tarde");
  await p.click("Save draft answers");
  await expect(page.locator("#content")).toContainText("Revision 2");
  await revise();
  await p.click("Review and attest");
  await expect(page.locator("#notice")).toContainText("language version has changed");
  await page.evaluate(() => load());
  await p.click("View form");
  await expect(page.locator(".form-lang-banner")).toContainText("replaced");
  await p.click("Change form language");
  await p.modal
    .getByRole("combobox", { name: "New wording", exact: true })
    .selectOption({ label: "Español · es · Edition 2" });
  await p.modal.getByLabel(/I will review/).check();
  await p.click("Change wording");
  await expect(p.modal).toBeVisible();
  expect((await p.api("state")).patient_forms[0].answers.timing).toBe("Tarde");
  await p.modal.getByLabel(/Clear saved/).check();
  await p.click("Change wording");
  await expect(p.modal).toBeHidden();
  await expect(page.locator("#content")).toContainText("Versión revisada");
  await expect(page.locator("#patient-answers select")).toHaveValue("");
  await p.click("Change form language");
  await p.modal
    .getByRole("combobox", { name: "New wording", exact: true })
    .selectOption("original");
  await p.modal.getByLabel(/I will review/).check();
  await p.click("Change wording");
  await expect(page.locator("#patient-answers")).toContainText("Contact method");
});
test("on a phone, adapt only unchanged text and keep past editions available for review", async ({
  page,
  practice: p,
}) => {
  const { t } = await seed(p);
  const updated = structuredClone(schema);
  updated.fields[0].options = ["In person", "Phone", "Text"];
  updated.fields[1].label = "When to reach you";
  await p.api(`form-templates/${t.id}/versions`, { ...updated, revision: t.revision });
  await view(page, p);
  await page.setViewportSize({ width: 382, height: 818 });
  await p.click("Adapt wording");
  const { modal } = p;
  await expect(modal.getByRole("textbox", { name: "Question 1, choice 1" })).toHaveValue(
    "En persona",
  );
  await expect(modal.getByRole("textbox", { name: "Question 1, choice 2" })).toHaveValue(
    "Teléfono",
  );
  await expect(modal.getByRole("textbox", { name: "Question 2", exact: true })).toHaveValue("");
  await modal.getByRole("textbox", { name: "Question 2", exact: true }).fill("Cuándo llamarle");
  await modal.getByRole("textbox", { name: "Question 1, choice 3" }).fill("Mensaje");
  await modal.getByLabel(/I reviewed/).check();
  expect(await modal.evaluate((el) => el.scrollWidth - el.clientWidth)).toBeLessThan(2);
  await p.shot("translation-phone");
  await p.save("Publish translation");
  await p.click("Retire");
  await p.fill("Reason for retiring", "Review updated wording");
  await modal.getByLabel(/Retire this language/).check();
  await p.save("Retire translation");
  await p.click("History");
  await expect(page.locator("#work-paper article")).toHaveCount(3);
  await expect(page.locator("#work-paper")).toContainText("Review updated wording");
  await p.click("Close preview");
  await p.click("Reopen language");
  await expect(modal.getByRole("textbox", { name: "Question 1, choice 3" })).toHaveValue("Mensaje");
});
