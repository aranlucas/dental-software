"use strict";
const { test, expect } = require("./practice.cjs");
test("health review, signed exam, competing cases and one accepted visit", async ({
  page,
  practice,
}) => {
  const { click, button, fill, modal, save, api, shot } = practice;
  await click("Chart");
  await click("Exams & health");
  await click("Review health history");
  await fill("Allergies and reactions", "Fictional latex reaction");
  await fill("Current medications", "None reported");
  await fill("Medical conditions", "Unknown");
  await save("Save review");
  await expect(page.getByText("Fictional latex reaction")).toBeVisible();
  await click("New exam");
  for (const [label, value] of [
    ["Subjective · patient concerns", "Test question"],
    ["Objective · observations", "Observation"],
    ["Assessment", "Review <script>demo</script>"],
    ["Plan", "Present two choices"],
  ])
    await fill(label, value);
  await modal.getByRole("checkbox").check();
  await save("Sign exam");
  await expect(page.getByText("Review <script>demo</script>")).toBeVisible();
  await click("Addendum");
  await fill("Addendum", "Synthetic clarification");
  await save("Attach addendum");
  await expect(page.getByText("Synthetic clarification")).toBeVisible();
  await shot("exam");
  await click("Refer");
  await fill("Referral contact", "Demo specialist");
  await fill("Specialty or service", "Consultation");
  await fill("Reason for referral", "Discuss options");
  await save("Save referral");
  await click("Log progress");
  await fill("Outcome or next step", "Waiting for report");
  await save();
  await expect(page.getByText("Waiting for report")).toBeVisible();
  const state = await api("state");
  const id = state.patients[0].id;
  const alternate = await api("procedures", {
    patient_id: id,
    fee_cents: 14500,
    code: "ALT",
    description: "Alternate service",
  });
  await page.evaluate(() => load());
  await click("Exams & health");
  await click("Plan care");
  await fill("Case name", "Review choices");
  await fill("Option name", "Option A");
  await modal.getByLabel(/Demonstration examination/).check();
  await fill("Est. insurance ($), optional", "30.49");
  await click("Add alternative");
  const second = modal.locator(".work-case-option").nth(1);
  await second.getByLabel("Option name").fill("Option B");
  await second.getByLabel(/Alternate service/).check();
  await save("Present case");
  await expect(page.getByText(/Est. patient \$54.51/)).toBeVisible();
  await shot("options");
  await click("Defer");
  await fill("Reason", "Needs time");
  await save("Defer decision");
  await button("Accept option").first().click();
  await fill("Patient or representative name", "Alex Rivera");
  await modal.getByRole("checkbox").check();
  await save("Accept treatment");
  await expect(button("Schedule phase 1")).toBeVisible();
  await api(`procedures/${alternate.id}/complete`, {}, "POST", 409);
  const accepted = await api("state");
  expect(accepted.ledger).toHaveLength(0);
  expect(accepted.treatment_cases[0].exam_id).toBe(state.examinations[0].id);
  expect(accepted.procedures.find((p) => p.id === alternate.id).status).toBe("declined");
  await click("Schedule phase 1");
  await expect(modal.getByLabel(/Demonstration examination/)).toBeChecked();
  await expect(modal.getByText("Alternate service")).toHaveCount(0);
  const date = (await modal.locator("[name=start]").inputValue()).slice(0, 10);
  await fill("Dentist / primary provider", "Dr. Morgan");
  await fill("Operatory", "Room 1");
  await fill("Start", date + "T15:00");
  await fill("End", date + "T15:45");
  await save();
  await expect(page.getByText(/Booked .*15:00/)).toBeVisible();
  const visit = (await api("state")).appointments.at(-1);
  expect(visit.procedure_ids).toEqual([state.procedures[0].id]);
  await api(`appointments/${visit.id}/edit`, { status: "completed", expected_appointment: visit });
  await api(`procedures/${state.procedures[0].id}/complete`, {});
  expect((await api("state")).ledger.map((l) => l.amount_cents)).toEqual([8500]);
});
