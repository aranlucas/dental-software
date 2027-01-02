"use strict";
const { test, expect } = require("./practice.cjs");
const { summaryFixture } = require("./summary-fixture.cjs");
const path = require("node:path"),
  fs = require("node:fs/promises");
async function full(p, page) {
  const { api } = p;
  const { prepare, plan, today } = await summaryFixture(p, page);
  const later = await page.evaluate(() => dayOffset(localDate(), 5));
  await api("appointments", {
    patient_id: 1,
    start: later + "T14:00",
    end: later + "T14:30",
    provider: "Dr. Morgan",
    reason: "Private next visit reason",
  });
  const service = await api("procedures", {
    patient_id: 1,
    code: "EXTRA",
    description: "Demonstration service",
    tooth: "3",
    surfaces: "MO",
    fee_cents: 3800,
  });
  const option = await api("care/cases", {
    patient_id: 1,
    name: "Private choices",
    follow_up: later,
    options: [
      { name: "Option A", lines: [{ procedure_id: service.id, fee_cents: 3800, phase: 1 }] },
    ],
  });
  await api(`care/cases/${option.id}/decision`, {
    patient_id: 1,
    signer: "Alex Rivera",
    attest: true,
    status: "accepted",
    revision: 1,
    option_index: 0,
  });
  await api("office/profile", {
    name: "West Demo",
    phone: "555-0152",
    address: "31 Test St",
    email: "example@example.invalid",
    last_id: null,
    show_letterhead: true,
    footer: "Private clinic footer",
  });
  await api("vitals/record", {
    patient_id: 1,
    appointment_id: 2,
    service_date: today,
    time: "00:00",
    context: "During visit",
    provider: "Dr. Morgan",
    arm: "Left",
    position: "Seated",
    route: "Temporal",
    readings: {
      systolic: { value: "120", unit: "mmHg" },
      diastolic: { value: "85", unit: "mmHg" },
      respirations: { value: "15", unit: "breaths/min" },
      oxygen: { value: "99", unit: "%" },
      pain: { value: "0", unit: "/10" },
      height: { value: "70", unit: "in" },
      weight: { value: "165", unit: "lb" },
      temperature: { value: "98.6", unit: "°F" },
    },
    notes: "Private vital notes",
    confirm: true,
    request_id: "export-example-vitals",
  });
  for (const category of ["condition", "medication"]) {
    await api("care/medical-items", {
      patient_id: 1,
      category,
      title: `Fictional ${category}`,
      body: "Private health detail",
      status: "active",
      flag: false,
      source: "Patient",
      attest: true,
      started_on: today,
    });
  }
  const s = await api("state");
  await api("care/list-reviews", {
    patient_id: 1,
    medical_snapshot: {
      entry_ids: s.medical_entries.map((e) => e.id),
      review_id: s.list_reviews[0].id,
    },
    notes: "Private list review",
    attest: true,
    findings: { medication: "reviewed", condition: "reviewed", allergy: "reviewed" },
  });
  plan.query.office = true;
  plan.query.performers = true;
  plan.query.sections.push("accepted", "upcoming");
  plan.query.message = "First <script>demo</script> & second\nLine 2";
  return prepare();
}
async function open(p, page) {
  await page.evaluate(() => load());
  await p.click("Chart");
  await p.click("Health summary");
  await p.click("Open summary");
  await p.click("Export FHIR");
  await p.fill("Intended recipient", "Private transfer desk");
  await p.fill("Purpose (staff only)", "Private copy review");
  await p.modal.locator("[name=confirm]").check();
}
test("save an unencrypted base R4 document with only the signed selection and a private staff history", async ({
  page,
  practice: p,
}) => {
  const copy = await full(p, page);
  await open(p, page);
  await p.modal.locator(".hs-export-review summary").click();
  await expect(p.modal.locator(".hs-doc")).toContainText("<script>demo</script>");
  await p.shot("summary-fhir");
  const pending = page.waitForEvent("download");
  await p.save("Save FHIR file");
  const file = await pending;
  expect(file.suggestedFilename()).toMatch(/^enamel-health-summary-[0-9a-f-]+\.json$/);
  const raw = await fs.readFile(await file.path(), "utf8");
  const bundle = JSON.parse(raw);
  expect(raw).not.toMatch(
    /Private|Jamie Chen|request_id|patient_id|appointment_id|fee_cents|entry_ids|source_digest|<script>/,
  );
  expect(bundle.type).toBe("document");
  expect(bundle.entry[0].resource).toMatchObject({
    resourceType: "Composition",
    date: copy.created_at,
    status: "final",
  });
  const all = bundle.entry.map((e) => e.resource);
  expect(all.map((r) => r.resourceType)).toEqual(
    expect.arrayContaining([
      "Condition",
      "MedicationStatement",
      "Appointment",
      "Practitioner",
      "Patient",
      "Organization",
      "ServiceRequest",
      "Encounter",
      "Procedure",
      "AllergyIntolerance",
    ]),
  );
  expect(all.find((r) => r.resourceType === "ServiceRequest").bodySite[0].text).toContain(
    "Tooth 3 · Surfaces MO",
  );
  expect(all.filter((r) => r.resourceType === "Observation")).toHaveLength(9);
  expect(raw).toContain("&lt;script&gt;demo&lt;/script&gt; &amp;");
  expect(
    all
      .filter((r) => r.resourceType === "Observation")
      .every((r) => r.performer?.[0]?.display === "Dr. Morgan"),
  ).toBe(true);
  expect(raw).toContain("Example handout text.");
  await expect(page.locator(".hs-page")).toContainText("Private transfer desk");
  await expect(page.locator(".hs-page")).toContainText(bundle.id);
  if (process.env.ENAMEL_EVIDENCE)
    await file.saveAs(path.join(process.env.ENAMEL_EVIDENCE, "fhir", "document.json"));
});
test("a source correction after review prevents preparing a FHIR file even with a previously checked dialog", async ({
  page,
  practice: p,
}) => {
  const { prepare, removeVital } = await summaryFixture(p, page);
  await prepare();
  await open(p, page);
  await page.setViewportSize({ width: 375, height: 780 });
  await p.shot("summary-fhir-mobile");
  expect(await p.modal.evaluate((e) => e.scrollWidth - e.clientWidth)).toBeLessThanOrEqual(1);
  await removeVital();
  await p.click("Save FHIR file");
  await expect(p.modal.locator("#form-error")).not.toBeEmpty();
  expect((await p.api("state")).summary_actions).toHaveLength(0);
});
test("measurement performers must be explicitly selected, previewed and signed", async ({
  page,
  practice: p,
}) => {
  await summaryFixture(p, page);
  await p.click("Chart");
  await p.click("Health summary");
  await p.click("New summary");
  const selected = p.modal.getByLabel("Vital signs", { exact: true }),
    provider = p.modal.locator("[name=performers]");
  await expect(provider).toBeDisabled();
  await selected.check();
  await provider.check();
  await selected.uncheck();
  await expect(provider).not.toBeChecked();
  await selected.check();
  await provider.check();
  await p.fill("Message for the patient", "Fictional measurements.");
  await p.click("Preview patient copy");
  await expect(p.modal.locator(".hs-measures h4")).toContainText("Dr. Morgan");
  await p.modal.getByLabel(/each named provider/).check();
  await p.save("Sign summary");
  expect((await p.api("state")).clinical_summaries[0].document.vitals[0].performer).toBe(
    "Dr. Morgan",
  );
});
