"use strict";
const { expect } = require("./practice.cjs");
async function prepareClaim(page, p, medical = "X1234", phone = false) {
  const { api, click, modal, save } = p;
  const plan = await api("insurance_plans", {
    carrier: "Fictional Medical",
    plan_name: "Local plan",
    is_medical: true,
  });
  const e = await api("enrollments", {
    patient_id: 1,
    plan_id: plan.id,
    subscriber_name: "Alex Rivera",
    subscriber_id: "TEST-123",
    effective_date: "2020-01-01",
  });
  await api("procedures/3", { medical_code: medical }, "PUT");
  const first = (await api("state")).procedures.find((r) => r.id === 3);
  const input = {
    patient_id: 1,
    action: "record",
    service_date: await page.evaluate(() => localDate()),
    provider: "Dr. Morgan",
    notes: "Fictional private review",
    services: [
      {
        procedure_id: first.id,
        code: first.code,
        description: first.description,
        tooth: first.tooth,
        surfaces: first.surfaces,
        status: first.status,
        previous_id: null,
      },
    ],
    codes: [{ code: "X99.001" }, { code: "Z77.777" }],
    confirm: true,
    request_id: "review-professional-claim-1",
  };
  const dx = await api("diagnosis/review", input);
  await api("procedures/3/complete", {});
  const c = await api("claims/create", { patient_id: 1, enrollment_id: e.id, procedure_ids: [3] });
  await api(`claims/${c.id}/status`, { status: "ready" }, "PUT");
  await page.evaluate(() => load());
  if (phone) {
    await page.setViewportSize({ width: 380, height: 830 });
    await p.click("Menu");
  }
  await click("Claims");
  await click("Claim files");
  await expect(page.locator(".ex-page")).toContainText("Local plan · 837P");
  await click("Add profile");
  await expect(modal).toContainText("837P");
  await click("Use fictional example");
  await modal.getByLabel(/fictional routing/).check();
  await save("Save test profile");
  const change = async () => {
    input.services[0].previous_id = dx.id;
    input.services[0].status = "completed";
    input.request_id = "review-professional-claim-2";
    input.reason = "New review";
    input.codes = [{ code: "X99.002" }];
    return api("diagnosis/review", input);
  };
  return { plan, c, change };
}
async function details(p) {
  const { click, modal, fill } = p;
  await click("Claim details");
  await fill("Patient street", "42 Fictional Lane");
  await fill("Patient city", "Example");
  await fill("Patient state", "OR");
  await fill("Patient ZIP", "97000");
  await modal.getByLabel("Benefits assigned").selectOption("Y");
  await modal.getByLabel("Release of information").selectOption("I");
  await expect(modal.getByLabel("Predetermination reference")).toHaveCount(0);
  await expect(modal.getByLabel("Oral area 1")).toHaveCount(0);
  await modal
    .getByRole("combobox", { name: "Claim diagnosis A · Principal" })
    .selectOption("X99.001");
  await modal
    .getByRole("combobox", { name: "Claim diagnosis B", exact: true })
    .selectOption("Z77.777");
}
async function preview(page, p, c) {
  await page.locator(".ex-page").getByLabel(`#${c.id}`, { exact: true }).check();
  await p.click("Preview 837P");
  await expect(p.modal).toContainText("837P test file");
}
async function prepared(page, p) {
  const result = await prepareClaim(page, p);
  await details(p);
  await p.fill("Service units 1", "2");
  await p.fill("Modifiers 1 (optional)", "Q1 Q2");
  await p.modal.getByLabel(/I reviewed/).check();
  await p.save("Save claim details");
  await preview(page, p, result.c);
  await p.modal.getByLabel(/verified the test file/).check();
  await p.save("Prepare file");
  return result;
}
async function submit(p) {
  await p.click("Record submission");
  await p.fill("Submission reference", "TEST-MED-1");
  await p.modal.getByLabel(/I verified the outside/).check();
  await p.save("Record submission");
}
module.exports = { prepareClaim, details, preview, prepared, submit };
