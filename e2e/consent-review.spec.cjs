"use strict";
const { test, expect } = require("./practice.cjs");
async function submitted({ api }) {
  const tpl = await api("form-templates/create", {
    kind: "consent",
    title: "Service consent",
    body: "An example only.",
    fields: [{ type: "text", label: "Questions", key: "questions", required: true }],
  });
  const selection = {
    template_id: tpl.id,
    patient_id: 1,
    procedure_ids: [3],
    witness_required: true,
    sign_by: new Date(Date.now() + 10 * 86400000).toISOString().slice(0, 10),
  };
  const { digest } = await api("consents/preview", selection);
  const f = await api("consents/prepare", {
    selection,
    digest,
    confirm: true,
    request_id: "consent-reviews-test-1",
  });
  const saved = await api(
    `patient-forms/${f.id}`,
    { revision: f.revision, answers: { questions: "Fictional question" } },
    "PUT",
  );
  return await api(`patient-forms/${f.id}/finalize`, {
    revision: saved.revision,
    signer_name: "Alex Rivera",
    signer_role: "patient",
    signature_method: "typed",
    strokes: [],
    acknowledged: true,
  });
}
async function visit(page, practice) {
  const signed = await submitted(practice);
  await page.evaluate(() => load());
  await practice.click("Forms");
  await practice.click("Consents");
  return signed;
}
async function signAs(practice, password = "Fictional-only-passphrase") {
  await practice.fill("Your staff display name", "Practice Admin");
  await practice.fill("Current password", password);
  await practice.modal.getByRole("checkbox").check();
}
test("a provider rechecks the current password and can retract only their own review without changing signed answers", async ({
  page,
  practice,
}) => {
  const f = await visit(page, practice);
  const { click, modal, save, api, shot } = practice;
  await expect(page.locator("#content")).toContainText(/provider review due/i);
  await click("Review signatures");
  await expect(page.locator("#work-paper")).toContainText("Fictional question");
  await click("Sign provider review");
  await signAs(practice, "fictional typo");
  await modal.getByRole("button", { name: "Sign provider review" }).click();
  await expect(page.locator("#form-error")).toContainText("password was not accepted");
  await expect(modal.getByLabel("Current password")).toHaveValue("");
  await signAs(practice);
  await save("Sign provider review");
  await expect(page.locator("#content")).toContainText(/witness due/i);
  await click("Review signatures");
  await expect(practice.button("Sign as witness")).toHaveCount(0);
  await expect(page.locator("#work-paper")).toContainText("Provider review · Practice Admin");
  await shot("consent-provider");
  await click("Retract my signature");
  await practice.fill("Reason for retracting my signature", "Entered prematurely");
  await signAs(practice);
  await save("Retract my signature");
  await expect(page.locator("#content")).toContainText(/provider review due/i);
  expect((await api("state")).patient_forms[0]).toEqual(f);
  await click("Review signatures");
  await expect(page.locator("#work-paper")).toContainText("Entered prematurely");
});
test("a witness can record a patient withdrawal on mobile and clear the outstanding review work", async ({
  page,
  practice,
}) => {
  const f = await visit(page, practice);
  const { click, save, fill, shot, api } = practice;
  await click("Inbox");
  await click("My work");
  await page.locator("#wd-filters [name=source]").selectOption("procedure_consents");
  await click("All open · 1");
  await expect(page.locator("#wd-result")).toContainText("Provider review due");
  await practice.button("Review", page.locator("#wd-result")).click();
  await page.setViewportSize({ width: 390, height: 844 });
  await click("Review signatures");
  await click("Sign as witness");
  await signAs(practice);
  await save("Sign as witness");
  await click("Review signatures");
  await click("Record withdrawal");
  await fill("Who requested withdrawal", "Alex Rivera");
  await fill("Withdrawal details", "Called the office");
  await signAs(practice);
  await save("Record withdrawal");
  await expect(page.locator("#content")).toContainText(/withdrawn/i);
  await click("Review signatures");
  await expect(page.locator("#work-paper")).toContainText("Called the office");
  await expect(practice.button("Sign provider review")).toHaveCount(0);
  await shot("consent-withdrawn-phone");
  await click("Close preview");
  await api(
    `patient-forms/${f.id}/correct`,
    { reason: "Cannot reopen", revision: f.revision },
    "POST",
    409,
  );
  expect((await api("state")).ledger).toEqual([]);
  await page.setViewportSize({ width: 1280, height: 800 });
  await click("Inbox");
  await click("My work");
  await page.locator("#wd-filters [name=source]").selectOption("procedure_consents");
  await expect(page.locator("#wd-result")).not.toContainText("Provider review due");
  await expect(page.locator("#wd-result")).not.toContainText("Witness due");
});
test("a correction started while reviewing prevents printing or adding signatures to stale paperwork", async ({
  page,
  practice,
}) => {
  const f = await visit(page, practice);
  await practice.click("Review signatures");
  await practice.api(`patient-forms/${f.id}/correct`, {
    reason: "New answer",
    revision: f.revision,
  });
  await page.evaluate(() => {
    window.print = () => {
      window.printed = true;
    };
  });
  await practice.button("Print", page.locator("#work-paper")).click();
  await expect(page.locator("#notice")).toContainText("signatures changed");
  await expect(page.locator("#work-paper")).toBeHidden();
  expect(await page.evaluate(() => window.printed)).toBeUndefined();
  await practice.click("Review signatures");
  await expect(page.locator("#work-paper")).toContainText("Correction #");
  await expect(practice.button("Sign as witness")).toHaveCount(0);
});
