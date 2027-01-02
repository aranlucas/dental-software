"use strict";
const { test, expect } = require("./practice.cjs");
async function setup(page, p) {
  const template = await p.api("form-templates/create", {
    title: "Exam discussion",
    kind: "consent",
    body: "Sample wording for a conversation.",
    fields: [],
  });
  const s = await p.api("state");
  await p.api("appointments/2/edit", {
    expected_appointment: s.appointments[0],
    procedure_ids: [3],
    time_locked: true,
  });
  await page.evaluate(() => load());
  await p.click("Forms");
  await p.click("Consents");
  await p.click("Consent requirements");
  await p.click("Add requirement");
  await p.fill("Matching procedure codes", "demo-exam, exam-2");
  await p.modal.getByLabel("Request a separate witness signature", { exact: true }).check();
  await p.fill("Reason for this rule", "Review in person");
  await p.modal.getByLabel(/I reviewed the procedure codes/).check();
  await p.save("Save requirement");
  await expect(page.locator("#content")).toContainText("request missing");
  return template;
}
test("go from a missing consent on the visit checklist to the exact treatment for review", async ({
  page,
  practice: p,
}) => {
  const tpl = await setup(page, p);
  await p.click("Schedule");
  await p.click("Visit preparation");
  const check = page.locator('[data-vp-step="consents"]');
  await expect(check).toContainText("Exam discussion · DEMO-EXAM #3 · request missing");
  await p.button("View consents", check).click();
  await p.click("Prepare missing consent");
  const selected = p.modal.getByLabel(/DEMO-EXAM/),
    witness = p.modal.getByLabel(/Request a separate witness/);
  await expect(selected).toBeChecked();
  await expect(selected).toBeDisabled();
  await expect(witness).toBeChecked();
  await expect(witness).toBeDisabled();
  await expect(p.modal.getByRole("combobox", { name: "Visit", exact: true })).toHaveValue("2");
  await p.click("Preview consent");
  await expect(p.modal.locator(".care-consent-review")).toContainText(
    "Provider and witness requested",
  );
  await p.modal.getByLabel(/I verified the patient/).check();
  await p.save("Create unsigned consent");
  await expect(page.locator("#content")).toContainText("patient signature due");
  await expect(p.button("Prepare missing consent")).toHaveCount(0);
  const s = await p.api("state");
  expect(s.patient_forms).toHaveLength(1);
  expect(s.patient_forms[0]).toMatchObject({
    template_id: tpl.id,
    status: "draft",
    consent: { visit: { id: 2 }, witness_required: true, services: [{ id: 3 }] },
  });
  expect(s.ledger).toHaveLength(0);
});
test("revising or retiring a requirement keeps its history and removes the scheduled prompt", async ({
  page,
  practice: p,
}) => {
  await setup(page, p);
  await page.setViewportSize({ width: 390, height: 844 });
  await p.click("Edit requirement");
  await p.modal
    .getByRole("textbox", { name: "Matching procedure codes", exact: true })
    .fill("EXAM-2");
  await p.fill("Reason for this rule", "The first request was too broad.");
  await p.modal.getByLabel(/I reviewed the procedure codes/).check();
  expect(await p.modal.evaluate((el) => el.scrollWidth <= el.clientWidth + 1)).toBe(true);
  await p.shot("consent-rule-phone");
  await p.save("Save requirement");
  await expect(page.locator("#content")).toContainText("Rule v2");
  await expect(p.button("Prepare missing consent")).toHaveCount(0);
  await p.click("Retire");
  await p.fill("Reason for retiring", "Retiring this example.");
  await p.modal.getByLabel(/Stop checking/).check();
  await p.save("Retire requirement");
  await expect(p.button("Reactivate")).toBeVisible();
  await page.getByText("History · 3", { exact: true }).click();
  await expect(page.locator("#content")).toContainText("The first request was too broad.");
  expect((await p.api("state")).patient_forms).toHaveLength(0);
});
test("a competing request blocks a duplicate even with a previously valid consent preview", async ({
  page,
  practice: p,
}) => {
  const tpl = await setup(page, p);
  await p.click("Done");
  await expect(p.button("Prepare missing consent")).toBeVisible();
  await p.shot("scheduled-consents");
  await p.click("Prepare missing consent");
  await p.click("Preview consent");
  await p.modal.getByLabel(/I verified the patient/).check();
  const selection = {
    patient_id: 1,
    template_id: tpl.id,
    appointment_id: 2,
    procedure_ids: [3],
    witness_required: true,
    sign_by: await page.evaluate(() => localDate()),
  };
  const { digest } = await p.api("consents/preview", selection);
  await p.api("consents/prepare", {
    selection,
    digest,
    request_id: "concurrent-suggestion-01",
    confirm: true,
  });
  await p.click("Create unsigned consent");
  await expect(page.locator("#form-error")).toContainText(
    "consent requirement or listed procedures changed",
  );
  expect((await p.api("state")).patient_forms).toHaveLength(1);
});
test("a late scheduled check cannot open a consent for the prior patient", async ({
  page,
  practice: p,
}) => {
  await setup(page, p);
  let resume;
  const hold = new Promise((resolve) => {
    resume = resolve;
  });
  await page.route("**/api/consents/requests", async (route) => {
    const id = route.request().postDataJSON().patient_id;
    const response = await route.fetch();
    if (id === 1) await hold;
    await route.fulfill({ response });
  });
  const sent = page.waitForRequest(
    (r) => r.url().endsWith("/api/consents/requests") && r.postDataJSON().patient_id === 1,
  );
  await p.click("Done");
  await sent;
  const changed = page.waitForResponse(
    (r) =>
      r.url().endsWith("/api/consents/requests") && r.request().postDataJSON().patient_id === 4,
  );
  await page.locator("#patient-select").selectOption("4");
  await changed;
  const delayed = page.waitForResponse(
    (r) =>
      r.url().endsWith("/api/consents/requests") && r.request().postDataJSON().patient_id === 1,
  );
  resume();
  await delayed;
  await expect(page.locator("#content")).toContainText("Jamie Chen");
  await expect(page.locator("#content")).not.toContainText("Exam discussion");
  await expect(p.button("Prepare missing consent")).toHaveCount(0);
});
