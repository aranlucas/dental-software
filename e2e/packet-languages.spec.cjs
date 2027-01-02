"use strict";
const { test, expect } = require("./practice.cjs");
const { seed, wording, view } = require("./translations.cjs");
async function board(page, p) {
  const setup = await seed(p);
  await p.api("packets/create", {
    name: "Welcome",
    audience: "all",
    frequency: "visit",
    interval: 0,
    on_update: true,
    template_ids: [setup.t.id],
  });
  await view(page, p, "Forms due");
  const section = page.locator("#content .panel").filter({ hasText: "Alex Rivera" });
  await expect(section).toContainText("Español");
  return { ...setup, section };
}
test("language-specific blank packets retain the correct branch, block stale printing and guard obsolete drafts", async ({
  page,
  practice: p,
}) => {
  const { section, revise } = await board(page, p);
  await p.button("Print packet", section).click();
  const article = page.locator("#work-paper article");
  await expect(article).toHaveAttribute("lang", "es");
  await expect(article).toContainText("Edición 1");
  await expect(article).toContainText(
    "Responda solo si contestó “Forma de contacto” con Teléfono.",
  );
  await expect(article).toContainText("Firma");
  await expect(article).toContainText("Parentesco");
  await expect(article).not.toContainText(/Phone|Contact method|Enter name/);
  await p.shot("packet-spanish");
  await page.evaluate(() => {
    window.print = () => {
      window.paperWasPrinted = true;
    };
  });
  const updated = await revise();
  await p.click("Print");
  await expect(page.locator("#notice")).toContainText("forms changed");
  expect(await page.evaluate(() => !!window.paperWasPrinted)).toBe(false);
  await p.click("Refresh");
  await expect(section).toContainText("Versión revisada");
  await p.button("Prepare packet", section).click();
  await expect(p.modal).toContainText("Edition 2");
  await p.modal.getByRole("checkbox").check();
  await p.save("Create drafts");
  await expect(p.button("Share ready forms", section)).toBeVisible();
  await p.api(`translations/${updated.id}/retire`, { reason: "Changed meaning", confirm: true });
  await p.click("Refresh");
  await expect(section).toContainText("Review language");
  await expect(p.button("Share ready forms", section)).toHaveCount(0);
  await expect(p.button("Print packet", section)).toHaveCount(0);
  await page.locator('[name="fp_filter"]').selectOption("language_review");
  await expect(page.locator("#content .panel").filter({ hasText: "Jamie Chen" })).toHaveCount(0);
  await p.shot("review-form-language");
});
test("a packet batch shows reviewed languages per patient and requires rechecking a changed preference on a phone", async ({
  page,
  practice: p,
}) => {
  await board(page, p);
  await p.click("Prepare several packets");
  const batch = page.locator("#fp-batch");
  await p.click("Select all");
  await p.click("Preview drafts");
  const list = batch.locator(".fp-review");
  await expect(list).toHaveCount(4);
  await expect(list.filter({ hasText: "Alex Rivera" })).toContainText("Español");
  await expect(list.filter({ hasText: "Jamie Chen" })).not.toContainText("Español");
  await page.setViewportSize({ width: 375, height: 812 });
  await list.first().scrollIntoViewIfNeeded();
  expect(await p.modal.evaluate((el) => el.scrollWidth - el.clientWidth)).toBeLessThan(2);
  await p.shot("packet-languages-phone");
  await p.api("patients/1", { language: "English" }, "PUT");
  await batch.getByLabel(/I checked every patient/).check();
  await p.click("Create reviewed drafts");
  await expect(page.locator("#form-error")).toContainText("Refresh forms due");
  expect((await p.api("state")).patient_forms).toEqual([]);
});
async function sign(p, f) {
  const saved = await p.api(
    `patient-forms/${f.id}`,
    { revision: f.revision, answers: { contact: "Phone", timing: "Mañana", consent: true } },
    "PUT",
  );
  return p.api(`patient-forms/${f.id}/finalize`, {
    revision: saved.revision,
    signature_method: "typed",
    strokes: [],
    signer_role: "patient",
    signer_name: "Alex",
    acknowledged: true,
  });
}
test("a reworded option remains the same answer at staff review, comparison and handoff", async ({
  page,
  practice: p,
}) => {
  const { t, blank, published, input } = await seed(p);
  await sign(p, await blank());
  const updated = structuredClone(wording);
  updated.fields[0].options[0] = "Por teléfono";
  await p.api("translations/publish", {
    ...input,
    last_id: published.id,
    content: updated,
    request_id: "review-returning-intake-new",
  });
  const target = await blank();
  await p.api("answer-maps", {
    version_id: t.current_version_id,
    links: { preferred_name: "contact" },
    confirm: true,
  });
  await view(page, p, "Patient forms");
  await p.button("View form").first().click();
  await p.click("Review prior answers");
  await expect(p.modal).toContainText("Forma de contacto · Teléfono");
  await expect(p.modal).toContainText("Edition 1");
  await expect(p.modal).not.toContainText("Por teléfono");
  await page.keyboard.press("Escape");
  await sign(p, target);
  await page.evaluate(() => load());
  await p.click("Signed intakes");
  await p.button("Compare answers").first().click();
  const copy = page.locator("#work-paper .ic-review");
  await expect(copy).toContainText("0 of 3 questions changed");
  await expect(copy).toContainText("Edition 1");
  await expect(copy).toContainText("Edition 2");
  await expect(copy).toContainText("Forma de contacto · Teléfono");
  await expect(copy).toContainText("Forma de contacto · Por teléfono");
  await p.shot("comparison-language");
  await p.click("Close preview");
  await p.button("Review answers").first().click();
  await expect(p.modal).toContainText("Teléfono");
  await expect(p.modal).toContainText("Por teléfono");
  await expect(p.modal).toContainText("Phone");
  await expect(p.modal).not.toContainText("Mañana");
  await p.shot("intake-language-routing");
});
