const { test, expect } = require("./practice.cjs");
async function begin(practice, page, withSources = false) {
  const { api, click, fill, modal } = practice;
  const initial = await api("state");
  if (withSources) {
    await api("appointments/2/edit", {
      expected_appointment: initial.appointments[0],
      procedure_ids: [3],
      time_locked: true,
    });
    await api("vitals/record", {
      patient_id: 1,
      service_date: initial.appointments[0].start.slice(0, 10),
      time: "00:00",
      context: "Before visit",
      provider: "Dr. Morgan",
      readings: { pulse: { value: "72", unit: "bpm" } },
      confirm: true,
      request_id: "baseline-for-surgery",
    });
    const template = await api("form-templates/create", {
      title: "Surgery discussion",
      kind: "consent",
      body: "Example only",
      fields: [{ key: "comment", label: "Comment", type: "text", required: false }],
    });
    const draft = await api("patient-forms/create", { patient_id: 1, template_id: template.id });
    const filled = await api(
      "patient-forms/" + draft.id,
      { revision: draft.revision, answers: { comment: "Unrelated private details" } },
      "PUT",
    );
    await api(`patient-forms/${draft.id}/finalize`, {
      revision: filled.revision,
      signature_method: "typed",
      signer_name: "Alex Rivera",
      signer_role: "patient",
      acknowledged: true,
      strokes: [],
    });
    await page.evaluate(() => load());
  }
  await click("Chart");
  await click("Surgery");
  await click("New evaluation");
  await fill("Proposed care", "Fictional procedure");
  await fill("Site and laterality", "Upper left");
  await fill("Teeth (comma separated, optional)", "14, 15");
  await fill("History and examination", "Exam narrative");
  await fill("Airway evaluation", "Clinician notes");
  await fill("Consent documentation", "Reviewed with patient");
  await fill("Clinician assessment and plan", "Consultation requested");
  await modal.getByLabel("Planned anesthesia").selectOption("local");
  if (withSources) {
    await modal.getByLabel(/DEMO-EXAM/).check();
    await modal.getByLabel(/Surgery discussion/).check();
    await modal.getByLabel("Baseline readings").selectOption({ index: 1 });
  }
  await modal.locator("[name=confirm]").check();
}
test("sign a surgical evaluation from the scheduled visit, attach signed evidence and retain each revision", async ({
  practice,
  page,
}) => {
  const { api, click, modal, save, shot, fill } = practice;
  await begin(practice, page, true);
  await modal.getByLabel("Record status").selectOption("hold");
  await save("Sign evaluation");
  const chart = page.locator(".surgery-chart");
  await expect(chart).toContainText("On hold");
  await expect(chart).toContainText("Teeth 14, 15");
  await click("Revise evaluation");
  await expect(modal.getByLabel(/DEMO-EXAM/)).toBeChecked();
  await expect(modal.getByLabel(/Surgery discussion/)).toBeChecked();
  await expect(modal.getByLabel("Baseline readings")).not.toHaveValue("");
  await fill("Reason for revision", "Additional consultation");
  await modal
    .getByRole("textbox", { name: "Clinician assessment and plan", exact: true })
    .fill("Second evaluation");
  await modal.getByLabel("Record status").selectOption("evaluation");
  await modal.locator("[name=confirm]").check();
  await save("Sign revision");
  await expect(chart).toContainText("Signed history · 2");
  await chart.locator(".surgery-entries > summary").click();
  await chart.locator(".surgery-entry > summary").first().click();
  await shot("surgical-evaluation");
  await click("Print surgical record");
  const paper = page.locator("#work-paper");
  for (const s of [
    "DEMO-EXAM",
    "72 bpm",
    "Surgery discussion",
    "Clinician notes",
    "Additional consultation",
    "Consultation requested",
    "Second evaluation",
    "Superseded by",
  ])
    await expect(paper).toContainText(s);
  await expect(paper).not.toContainText("Unrelated private details");
  await click("Close preview");
  const s = await api("state");
  expect(s.surgery_events).toHaveLength(2);
  expect(s.ledger).toHaveLength(0);
  expect(s.procedures[0].status).toBe("planned");
});
test("keep a stale appointment out of an open evaluation and flag a changed visit on the saved case", async ({
  practice,
  page,
}) => {
  const { click, api, save, modal, fill } = practice;
  await begin(practice, page);
  const a = (await api("state")).appointments[0];
  const edit = async (v, operatory) =>
    api("appointments/2/edit", { expected_appointment: v, operatory, start: v.start, end: v.end });
  await edit(a, "Room 3");
  await click("Sign evaluation");
  await expect(page.locator("#form-error")).toContainText("appointment");
  await expect(modal.getByLabel("Proposed care")).toHaveValue("Fictional procedure");
  await modal.press("Escape");
  expect((await api("state")).surgery_cases).toHaveLength(0);
  await page.evaluate(() => load());
  await begin(practice, page);
  await save("Sign evaluation");
  await edit((await api("state")).appointments[0], a.operatory);
  await page.evaluate(() => load());
  await expect(page.locator(".surgery-chart")).toContainText("Review changed sources");
  await click("Cancel case");
  await fill("Reason for cancellation", "Changed plan");
  await modal.locator("[name=confirm]").check();
  await save("Sign cancellation");
  await expect(page.locator(".surgery-chart")).toContainText("Cancelled");
  await expect(practice.button("Revise evaluation")).toHaveCount(0);
  expect((await api("state")).appointments[0].status).toEqual(a.status);
});
test("keep the surgery record and signed history usable on a small phone", async ({
  practice,
  page,
}) => {
  const { click, modal, save, shot } = practice;
  await begin(practice, page);
  await page.setViewportSize({ width: 375, height: 760 });
  await expect(modal).toBeVisible();
  expect(await modal.evaluate((el) => el.scrollWidth <= el.clientWidth + 1)).toBe(true);
  await save("Sign evaluation");
  await page.locator(".surgery-entries>summary").click();
  await page.locator(".surgery-entry>summary").click();
  await shot("mobile-surgery");
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth)).toBe(
    true,
  );
  await click("Print surgical record");
  await expect(page.locator("#work-paper")).toContainText("Exam narrative");
});
