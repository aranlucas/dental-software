"use strict";
async function summaryFixture(p, page) {
  const { api } = p;
  const s = await api("state");
  await api("appointments/2/edit", {
    expected_appointment: s.appointments[0],
    procedure_ids: [3],
    time_locked: true,
  });
  await api("appointments/2/attendance", { action: "arrive", revision: 0 });
  await api("appointments/2/attendance", { action: "seat", revision: 1 });
  const today = await page.evaluate(() => localDate());
  const a = (await api("departures/day?day=" + today)).visits.find((v) => v.id === 2);
  await api("departures/update", {
    day: today,
    patient_id: 1,
    appointment_id: 2,
    action: "complete",
    digest: a.digest,
    confirm: true,
    request_id: "complete-summary-example",
  });
  const handout = await api("aftercare/sign", {
    patient_id: 1,
    patient_name: "Alex Rivera",
    procedure_ids: [3],
    prompt_ids: [],
    service_date: today,
    title: "Visit handout",
    language: "English",
    body: "Example handout text.",
    request_id: "summary-instructions",
    confirm: true,
  });
  const entry = await api("care/medical-items", {
    patient_id: 1,
    category: "allergy",
    title: "Fictional compound",
    body: "Private allergy detail",
    reaction: "Test reaction",
    severity: "Unknown",
    status: "active",
    flag: true,
    source: "Patient",
    attest: true,
  });
  await api("care/list-reviews", {
    patient_id: 1,
    medical_snapshot: { entry_ids: [entry.id], review_id: null },
    notes: "Private history review",
    attest: true,
    findings: { medication: "unknown", condition: "none reported", allergy: "reviewed" },
  });
  const vital = await api("vitals/record", {
    patient_id: 1,
    appointment_id: 2,
    service_date: today,
    // Use a local minute that has elapsed even in the first minute of the day.
    time: "00:00",
    context: "During visit",
    provider: "Dr. Morgan",
    readings: { pulse: { value: "72", unit: "bpm" } },
    notes: "Private vital notes",
    confirm: true,
    request_id: "record-summary-reading",
  });
  const plan = {
    query: {
      patient_id: 1,
      appointment_id: 2,
      title: "Your visit summary",
      office: false,
      message: "Fictional dental summary",
      next_steps: "Visit follow-up",
      sections: ["completed", "vitals", "allergy", "medication", "condition", "instructions"],
      instruction_ids: [handout.id],
    },
  };
  const prepare = async () => {
    const preview = await api("summaries/preview", plan);
    return api("summaries/sign", {
      plan,
      digest: preview.digest,
      confirm: true,
      request_id: "summary-fixture-first",
    });
  };
  const removeVital = () =>
    api("vitals/record", {
      patient_id: 1,
      void: true,
      supersedes_id: vital.id,
      reason: "Private correction",
      confirm: true,
      request_id: "void-summary-pulse",
    });
  await page.evaluate(() => load());
  return { prepare, removeVital, today, handout, plan, vital };
}
module.exports = { summaryFixture };
