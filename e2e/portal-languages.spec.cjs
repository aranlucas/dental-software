"use strict";
const { test, expect } = require("./practice.cjs");
const { seed, wording } = require("./translations.cjs");
async function portal(page, p, url, form, extra = {}) {
  const { pass } = await p.api("portal/issue", {
    patient_id: 1,
    show_balance: false,
    form_ids: [form.id],
    allow_form_print: true,
    ...extra,
  });
  await page.goto(url + "/portal.html");
  await p.fill("Patient pass", pass);
  await p.click("Open my portal");
  await expect(page.getByRole("combobox", { name: /Language · Idioma/ })).toBeVisible();
}
async function finish(page, p) {
  await page.getByLabel("Confirmo", { exact: true }).check();
  await p.fill("Su nombre completo", "Alex Rivera");
  await page.getByLabel(/He revisado el formulario/).check();
  await p.click("Firmar y enviar");
}
test("personal language choice keeps original option values, respects conditions and prints the signed edition", async ({
  page,
  practice: p,
  practiceURL,
}) => {
  const { blank, published, revise } = await seed(p, "English");
  const f = await blank();
  await portal(page, p, practiceURL, f);
  const language = page.locator("[data-form-language]");
  await expect(language).toHaveValue("");
  await p.click("Review form");
  await expect(page.locator("#modal-title")).toHaveText("Welcome back");
  await p.click("Cancel");
  await language.selectOption(String(published.id));
  await expect(page.locator("[data-release-id]")).toContainText(wording.title);
  await p.shot("portal-language-select");
  await p.click("Revisar formulario");
  const dialog = page.locator("#modal");
  await expect(dialog).toContainText(wording.body);
  await expect(dialog.locator("#modal-title")).toHaveAttribute("lang", "es");
  const choose = dialog.getByRole("combobox", { name: "Forma de contacto" });
  const details = dialog.getByLabel(/Mejor hora/);
  await expect(details).toBeHidden();
  await choose.selectOption({ label: "Teléfono" });
  await expect(choose).toHaveValue("Phone");
  await details.fill("no debe aparecer");
  await choose.selectOption({ label: "En persona" });
  await expect(details).toBeHidden();
  await expect(details).toHaveValue("");
  await p.shot("portal-language-questions");
  await finish(page, p);
  await expect(page.locator("#status")).toContainText("firmado y guardado");
  const {
    patient_forms: [current],
  } = await p.api("state");
  expect(current.translation.id).toBe(published.id);
  expect(current.answers).toEqual({ contact: "In person", consent: true });
  await revise();
  await p.click("Ver formulario firmado");
  const copy = dialog.locator(".signed-form-copy");
  await expect(copy).toContainText("Forma de contacto");
  await expect(copy).toContainText("En persona");
  await expect(copy).toContainText("Sí");
  await expect(copy).not.toContainText(/Mejor hora|Versión revisada|In person|no debe aparecer/);
  await page.evaluate(() => {
    window.print = () => {
      window.paper = document.getElementById("hs-print-output").innerText;
    };
  });
  await p.click("Imprimir formulario firmado");
  await expect.poll(() => page.evaluate(() => window.paper)).toContain("En persona");
  await p.click("Listo");
  await p.click("Write message");
  await expect(p.button("Cancel")).toBeVisible();
  await p.click("Cancel");
});
test("Spanish intake review on a phone reuses chosen answers and retains a guardian declaration", async ({
  page,
  practice: p,
  practiceURL,
}) => {
  const { blank, published } = await seed(p);
  const original = await blank();
  const draft = await p.api(
    "patient-forms/" + original.id,
    {
      revision: original.revision,
      answers: { contact: "Phone", timing: "Por la tarde", consent: true },
    },
    "PUT",
  );
  await p.api(`patient-forms/${draft.id}/finalize`, {
    revision: draft.revision,
    signer_role: "patient",
    signature_method: "typed",
    signer_name: "Untouched signer",
    strokes: [],
    acknowledged: true,
  });
  const target = await blank();
  const { proposal } = await p.api("patient-forms/prefill-options", {
    patient_id: 1,
    form_id: target.id,
    revision: target.revision,
  });
  await page.setViewportSize({ width: 375, height: 812 });
  await portal(page, p, practiceURL, target, {
    intake_prefills: [
      { form_id: target.id, digest: proposal.digest, fields: ["contact", "timing"], confirm: true },
    ],
  });
  await expect(page.locator("[data-form-language]")).toHaveValue(String(published.id));
  await expect(page.locator("body")).not.toContainText("Por la tarde");
  await p.click("Revisar respuestas anteriores");
  const d = page.locator("#modal");
  await expect(d).toContainText("Teléfono");
  await expect(d).not.toContainText(/Phone|Untouched signer/);
  await d.getByRole("checkbox", { name: /^Forma de contacto/ }).check();
  await d.getByRole("checkbox", { name: /Mejor hora/ }).check();
  await p.shot("portal-language-prior");
  await p.click("Usar respuestas seleccionadas");
  await expect(d.locator('[name="answer-timing"]')).toHaveValue("Por la tarde");
  await d.getByRole("combobox", { name: "Firmo como" }).selectOption("guardian");
  await p.fill("Parentesco con el paciente", "Tutor legal");
  await d.getByRole("combobox", { name: "Método de firma" }).selectOption("drawn");
  await d.locator("canvas").scrollIntoViewIfNeeded();
  await p.shot("portal-language-phone");
  expect(await d.evaluate((el) => el.scrollWidth - el.clientWidth)).toBeLessThan(2);
  await finish(page, p);
  await expect(d.locator("#problem")).toContainText("Termine de firmar");
  await d.getByRole("combobox", { name: "Método de firma" }).selectOption("typed");
  await expect(d.locator('[name="acknowledged"]')).not.toBeChecked();
  await d.locator('[name="acknowledged"]').check();
  await p.click("Firmar y enviar");
  await p.click("Ver formulario firmado");
  await expect(d).toContainText("Tutor (Tutor legal)");
  await expect(d).toContainText("Teléfono");
  await expect(d).toContainText("Por la tarde");
  await p.shot("portal-language-signed");
  await p.click("Listo");
  await p.click("Finish & sign out");
  await expect(page.locator("body")).not.toContainText("Por la tarde");
});
test("a replaced Spanish edition cannot be signed and a refreshed pass is limited to the original", async ({
  page,
  practice: p,
  practiceURL,
}) => {
  const { blank, revise } = await seed(p, "English");
  const f = await blank();
  await portal(page, p, practiceURL, f);
  await page.locator("[data-form-language]").selectOption({ label: "Español" });
  await p.click("Revisar formulario");
  await page.locator('[name="answer-contact"]').selectOption("In person");
  await revise();
  await finish(page, p);
  await expect(page.locator("#problem")).toContainText("language changed");
  await p.click("Cancelar");
  await p.click("Refresh");
  await expect(page.locator("[data-form-language]")).toHaveCount(0);
  await p.click("Review form");
  await expect(page.locator("#modal-title")).toHaveText("Welcome back");
  await expect(page.locator('[name="answer-contact"]')).toHaveValue("");
  await expect(page.locator('[name="signer_name"]')).toHaveValue("");
  await expect(page.locator("body")).not.toContainText("Versión revisada");
});
test("staff cannot share after an edition change without reviewing the current language list", async ({
  page,
  practice: p,
}) => {
  const { blank, revise } = await seed(p, "English");
  await blank();
  await page.evaluate(() => load());
  await p.click("Inbox");
  await p.click("Patient portal");
  await p.click("Create patient pass");
  await p.modal.getByRole("checkbox", { name: /Welcome back.+Español/ }).check();
  await revise();
  await p.click("Issue one-time pass");
  await expect(page.locator("#form-error")).toContainText("language choices changed");
  await expect(page.locator("#portal-pass-dialog")).toBeHidden();
});
