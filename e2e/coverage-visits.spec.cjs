"use strict";
const { test, expect } = require("./practice.cjs");
async function checkInline(container) {
  const box = await container.boundingBox();
  const warning = await container.locator(".by-warning").boundingBox();
  expect(warning.x).toBeGreaterThanOrEqual(box.x);
  expect(warning.x + warning.width).toBeLessThanOrEqual(box.x + box.width + 1);
  expect(warning.y).toBeGreaterThanOrEqual(box.y);
  expect(warning.y + warning.height).toBeLessThanOrEqual(box.y + box.height + 1);
}
async function setup(page, practice) {
  const { api } = practice;
  const plan = await api("insurance_plans", {
    plan_name: "Example",
    carrier: "Fictional carrier",
    deductible_cents: 0,
    coverage_percent: 80,
    annual_max_cents: 35000,
  });
  const e = await api("enrollments", {
    plan_id: plan.id,
    subscriber_name: "Alex Rivera",
    subscriber_id: "PRIVATE-CHECK",
    relationship: "self",
    patient_id: 1,
    effective_date: "2020-01-01",
  });
  await api("benefits/limits", {
    target_id: plan.id,
    scope: "plan",
    expected: plan,
    inherit: false,
    rules: [
      {
        label: "Restricted term",
        matcher: { kind: "all" },
        start: "2020-01-01",
        wait_months: 0,
        waive_deductible: false,
        frequency: { period: "rolling", months: 3, quantity: 1, tooth: false },
      },
    ],
    source: "Private insurance note",
    request_id: "visit-group-policy-1",
    confirm: true,
  });
  const today = await page.evaluate(() => localDate());
  const entry = await api("benefits/dates", {
    enrollment_id: e.id,
    patient_id: 1,
    expected: e,
    day: today,
    code: "DEMO-EXAM",
    source: "Private outside history",
    request_id: "visit-service-date-1",
    confirm: true,
  });
  const link = async () => {
    const current = (await api("state")).appointments[0];
    await api("appointments/2/edit", {
      expected_appointment: current,
      procedure_ids: [3],
      time_locked: true,
    });
    await page.evaluate(() => load());
  };
  const remove = () =>
    api("benefits/dates", {
      enrollment_id: e.id,
      patient_id: 1,
      expected: e,
      void_id: entry.id,
      source: "Wrong service",
      request_id: "void-visit-service-1",
      confirm: true,
    });
  await page.evaluate(() => load());
  return { remove, link, today };
}
test("show nonblocking frequency checks on appointment selection and rescheduling without disclosing the source", async ({
  page,
  practice,
}) => {
  const { click, modal, button, shot } = practice;
  const { link } = await setup(page, practice);
  await click("+ Appointment");
  const service = modal.locator('[name="attached_procedure"][value="3"]');
  await service.check();
  const note = modal.locator("#cv-alert");
  await expect(note).toContainText("Service frequency");
  await expect(note).not.toContainText(/Private|Restricted term|DEMO|Fictional carrier/);
  await note.scrollIntoViewIfNeeded();
  await checkInline(note);
  await shot("visit-limit-editor");
  await service.uncheck();
  await expect(note).toBeEmpty();
  await click("Cancel");
  await link();
  await click("Chair view");
  await page.locator('[data-card="2"]').dragTo(button("Start booking Room 2 at 08:00"));
  await expect(modal).toContainText("Service frequency");
  await expect(modal).toContainText("Booking can continue");
  await expect(modal).not.toContainText(/Private outside history|Restricted term/);
  await checkInline(modal);
  await shot("visit-limit-move");
  await modal.getByLabel(/I checked the patient/).check();
  await practice.save("Confirm move");
});
test("review visits by date, follow through to benefits and reject stale staff action", async ({
  page,
  practice,
}) => {
  const { click, modal, save, button, shot } = practice;
  const { link, remove, today } = await setup(page, practice);
  await link();
  await click("Coverage review");
  const rows = page.locator(".cv-card");
  await expect(rows).toHaveCount(1);
  await expect(rows).toContainText("Service frequency");
  await expect(rows).not.toContainText(/DEMO|Private|example|Restricted/);
  await checkInline(rows);
  await shot("visit-limits");
  await click("Open visit");
  await expect(button("Move or resize")).toBeVisible();
  await click("Coverage review");
  await click("Benefits");
  await expect(page.getByLabel("Date in benefit year")).toHaveValue(today);
  await expect(page.locator("#by-balance")).toContainText("$350.00");
  await click("Schedule");
  await click("Coverage review");
  await click("Record review");
  await modal.getByLabel("Follow-up status").selectOption("discuss");
  await modal.getByRole("checkbox").check();
  await save("Record review");
  await expect(rows).toContainText("Follow up");
  await expect(rows).toContainText("History (1)");
  await click("Record review");
  await modal.getByLabel("Follow-up status").selectOption("verified");
  await modal.getByRole("checkbox").check();
  await remove();
  await button("Record review", modal).click();
  await expect(modal.locator("#form-error")).toContainText("changed");
  await click("Cancel");
  await click("Check visits");
  await expect(page.locator("#cv-result")).toContainText("No outstanding checks");
  await page.getByLabel("Review status").selectOption("all");
  await click("Check visits");
  await expect(rows).toContainText("No service limits flagged");
  await rows.locator("summary").click();
  await expect(rows).toContainText("Earlier check");
});
