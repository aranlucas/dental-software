"use strict";
const { expect } = require("./practice.cjs");
const schema = {
  kind: "intake",
  title: "Welcome back",
  body: "Review current information.",
  fields: [
    {
      key: "contact",
      type: "select",
      label: "Contact method",
      options: ["Phone", "In person"],
      required: true,
    },
    {
      key: "timing",
      type: "text",
      label: "Best time",
      required: false,
      show_if: { field: "contact", values: ["Phone"] },
    },
    { key: "consent", type: "checkbox", label: "Acknowledge", required: true },
  ],
};
const wording = {
  title: "Bienvenido de nuevo",
  body: "Revise la información actual.",
  fields: [
    { key: "contact", label: "Forma de contacto", options: ["Teléfono", "En persona"] },
    { key: "timing", label: "Mejor hora", options: [] },
    { key: "consent", label: "Confirmo", options: [] },
  ],
};
async function seed(p, language = "Spanish", publish = true) {
  const t = await p.api("form-templates/create", schema);
  await p.api("patients/1", { language }, "PUT");
  const input = {
    language: "es",
    name: "Español",
    alias: "Spanish",
    version_id: t.current_version_id,
    last_id: null,
    request_id: "fictional-translation-web1",
    confirm: true,
    content: wording,
  };
  const published = publish ? await p.api("translations/publish", input) : null;
  const revise = async () =>
    p.api("translations/publish", {
      ...input,
      last_id: published.id,
      request_id: "fictional-translation-web2",
      content: { ...wording, title: "Versión revisada" },
    });
  const blank = (id = 1) => p.api("patient-forms/create", { patient_id: id, template_id: t.id });
  return { t, published, blank, input, revise };
}
async function view(page, p, label = "Form languages") {
  await page.evaluate(() => load());
  await p.click("Forms");
  if (label !== "Patient forms") await p.click(label);
}
async function attest(page, p) {
  await p.click("Review and attest");
  await page.locator("#attestation-form [name=signer_name]").fill("Alex Rivera");
  await page.locator("#signature-method").selectOption("typed");
  await page.locator("#attestation-form [name=acknowledged]").check();
  await p.click("Finalize captured attestation");
  await expect(page.locator("#content")).toContainText("Captured attestation");
}
module.exports = { schema, wording, seed, view, attest };
