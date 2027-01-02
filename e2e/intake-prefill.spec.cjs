"use strict";
const { test, expect } = require("./practice.cjs");
const { returningIntake } = require("./returning-intake.cjs");
async function start(page, p, phone = false) {
  const data = await returningIntake(page, p);
  if (phone) {
    await page.setViewportSize({ width: 390, height: 844 });
    await p.click("Menu");
  }
  await p.click("Forms");
  await p.button("View form").first().click();
  await expect(page.locator("#content")).toContainText(`Patient form #${data.target.id}`);
  return data;
}
async function choose(page, p) {
  await p.click("Review prior answers");
  const method = p.modal.getByLabel("How should we get in touch?"),
    time = p.modal.getByLabel("Best time");
  await expect(time).toBeDisabled();
  await expect(p.modal).not.toContainText("Original Signer");
  await expect(p.modal).not.toContainText("Initials");
  await expect(p.modal).not.toContainText("I reviewed the information");
  await expect(p.modal).toContainText("Ask <only me>");
  await method.check();
  await time.check();
  await method.uncheck();
  await expect(time).not.toBeChecked();
  await expect(time).toBeDisabled();
  await method.check();
  await time.check();
  await p.modal.getByLabel(/I checked the patient/).check();
  await p.shot("intake-prior");
}
test("review selected prior responses, update them and capture a fresh declaration", async ({
  page,
  practice: p,
}) => {
  const { prior, target } = await start(page, p);
  await choose(page, p);
  await p.click("Copy selected answers");
  const answers = page.locator("#patient-answers");
  await expect(answers.getByRole("combobox")).toHaveValue("Phone");
  await expect(answers.locator('[name="timing"]')).toHaveValue("Morning\n8–10 am");
  await expect(answers.locator('[name="questions"]')).toHaveValue("");
  await expect(answers.locator('[name="review"]')).not.toBeChecked();
  await expect(answers.locator('[name="initials"]')).toBeHidden();
  await expect(page.locator(".intake-copy-note")).toContainText(`intake #${prior.id}`);
  await answers.getByRole("combobox").selectOption("In person");
  await answers.getByLabel("I reviewed the information above").check();
  await expect(answers.locator('[name="initials"]')).toHaveValue("");
  await p.click("Review and attest");
  await expect(page.locator("#content")).not.toContainText("Morning");
  await expect(page.locator("#attestation-form [name=signer_name]")).toHaveValue("");
  await page.locator("#attestation-form [name=signer_name]").fill("Returning signer");
  await page.locator("#signature-method").selectOption("typed");
  await page.locator("#attestation-form [name=acknowledged]").check();
  await p.click("Finalize captured attestation");
  await expect(page.locator("#content")).toContainText("Captured attestation");
  const forms = (await p.api("state")).patient_forms;
  expect(forms[0]).toEqual(prior);
  expect(forms[1]).toMatchObject({
    id: target.id,
    status: "final",
    answers: { contact: "In person" },
    prefill: { fields: ["contact", "timing"], source_id: prior.id, via: "staff" },
  });
  expect(forms[1].answers).not.toHaveProperty("timing");
});
test("preserve unsaved edits and require confirmation before resetting a copied draft on a phone", async ({
  page,
  practice: p,
}) => {
  await start(page, p, true);
  const notes = page.locator('#patient-answers [name="questions"]');
  await notes.fill("New questions");
  await p.click("Review prior answers");
  await expect(page.locator("#notice")).toContainText("blank intake");
  await expect(notes).toHaveValue("New questions");
  await notes.fill("");
  await choose(page, p);
  expect(await p.modal.evaluate((el) => el.scrollWidth - el.clientWidth)).toBeLessThan(2);
  await p.shot("prior-mobile");
  await p.click("Copy selected answers");
  await p.click("Clear copied answers");
  await expect(p.modal).toContainText("unsaved edits");
  await p.modal.getByLabel(/Clear every answer/).check();
  await p.click("Clear all draft answers");
  await expect(p.button("Review prior answers")).toBeVisible();
  const current = (await p.api("state")).patient_forms.at(-1);
  expect(current.answers).toEqual({});
  expect(current).not.toHaveProperty("prefill");
});
test("a correction during review blocks copying a stale answer", async ({ page, practice: p }) => {
  const { correct } = await start(page, p);
  await choose(page, p);
  await correct();
  await p.click("Copy selected answers");
  await expect(page.locator("#form-error")).toContainText("No matching prior intake");
  expect((await p.api("state")).patient_forms[1].answers).toEqual({});
});
test("switching patients during review discards delayed answers", async ({ page, practice: p }) => {
  await start(page, p);
  let resume;
  const pending = new Promise((resolve) => (resume = resolve));
  await page.route("**/api/patient-forms/prefill-options", async (route) => {
    const response = await route.fetch();
    await pending;
    await route.fulfill({ response });
  });
  const request = page.waitForRequest((r) => r.url().endsWith("prefill-options"));
  await p.click("Review prior answers");
  await request;
  await page.locator("#patient-select").selectOption("4");
  const reply = page.waitForResponse((r) => r.url().endsWith("prefill-options"));
  resume();
  await reply;
  await expect(page.locator("#content")).toContainText("Jamie Chen");
  await expect(p.modal).not.toBeVisible();
  await expect(page.locator("body")).not.toContainText("Ask <only me>");
});
