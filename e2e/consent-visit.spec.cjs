"use strict";
const { test, expect } = require("./practice.cjs");
async function setup({ api }) {
  const tpl = await api("form-templates/create", {
    kind: "consent",
    title: "Consent for today",
    body: "Private consent body",
    fields: [{ type: "text", label: "Question", key: "example", required: false }],
  });
  const base = await api("state");
  await api("appointments/2/edit", {
    expected_appointment: base.appointments[0],
    procedure_ids: [3],
    time_locked: true,
  });
  const selection = {
    patient_id: 1,
    template_id: tpl.id,
    sign_by: new Date(Date.now() + 7 * 86400000).toISOString().slice(0, 10),
    witness_required: false,
    procedure_ids: [3],
    appointment_id: 2,
  };
  const { digest } = await api("consents/preview", selection);
  const draft = await api("consents/prepare", {
    selection,
    digest,
    confirm: true,
    request_id: "review-for-today-test",
  });
  const saved = await api(
    `patient-forms/${draft.id}`,
    { revision: draft.revision, answers: { example: "Private patient reply" } },
    "PUT",
  );
  return await api(`patient-forms/${draft.id}/finalize`, {
    revision: saved.revision,
    signer_name: "Alex Rivera",
    signer_role: "patient",
    signature_method: "typed",
    strokes: [],
    acknowledged: true,
  });
}
async function record({ api }, id, status = "provider") {
  const req = { patient_id: 1, form_id: id };
  const { digest } = await api("consents/document", req);
  return await api("consents/sign", {
    ...req,
    staff_name: "Practice Admin",
    password: "Fictional-only-passphrase",
    status,
    digest,
    confirm: true,
    request_id: `consent-update-test-${status}`,
    ...(status === "withdrawn"
      ? { person: "Alex Rivera", reason: "Private withdrawal details" }
      : {}),
  });
}
test("the visit checklist compares current signatures, warns on withdrawal and opens the same patient's consents", async ({
  page,
  practice,
}) => {
  const signed = await setup(practice);
  const { click, button, modal, save, shot } = practice;
  await page.evaluate(() => load());
  await click("Visit preparation");
  const row = page.locator('[data-vp-step="consents"]');
  await expect(row).toContainText("provider review due");
  await record(practice, signed.id);
  await click("Refresh");
  await expect(row).toContainText("signatures recorded");
  await button("Mark reviewed", row).click();
  await modal.getByRole("checkbox").check();
  await save("Save review");
  await expect(row).toContainText("Reviewed");
  await record(practice, signed.id, "withdrawn");
  await click("Refresh");
  await expect(row).toContainText("withdrawn");
  await expect(row).not.toContainText("Private withdrawal details");
  await expect(button("Document exception", row)).toBeVisible();
  await row.scrollIntoViewIfNeeded();
  await shot("consent-visit-flag");
  await click("View consents");
  await expect(page.locator("#content")).toContainText("Consent for today");
  await expect(page.locator("#patient-select")).toHaveValue("1");
});
test("clinical history searches signed procedure context but excludes answers, drawings and withdrawal details", async ({
  page,
  practice,
}) => {
  const signed = await setup(practice);
  await record(practice, signed.id);
  await record(practice, signed.id, "withdrawn");
  await page.evaluate(() => load());
  await practice.click("Chart");
  await page.locator("#history-kind").selectOption("procedure_consents");
  await practice.click("Search history");
  const list = page.locator("#clinical-history-results");
  await expect(list).toContainText("3 records");
  await expect(list).toContainText("Provider review");
  await expect(list).toContainText("Patient signature");
  await expect(list).toContainText("Consent withdrawn");
  await practice.click("Review / print history");
  const doc = page.locator("#clinical-print-document");
  await expect(doc).toContainText("Listed procedures");
  await expect(doc).toContainText("DEMO-EXAM");
  await expect(doc).not.toContainText("Surgical services");
  for (const excluded of [
    "Private withdrawal details",
    "Private patient reply",
    "Private consent body",
  ])
    await expect(doc).not.toContainText(excluded);
  await practice.shot("consent-hx");
});
