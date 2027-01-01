"use strict";
const { test, expect } = require("./practice.cjs");
test("remap a prior provider and operatory and carry a linked recall into the appointment book", async ({
  page,
  practice,
}) => {
  const { click, save, modal, api, shot } = practice;
  const roster = {
    source: "Sample office",
    rows: [{ external_id: "A001", name: "Jamie Grey", dob: "1984-01-19" }],
  };
  const scan = await api("migration/scan", roster);
  const plan = { ...roster, digest: scan.digest, decisions: [{ action: "create" }] };
  const { digest } = await api("migration/preview", plan);
  const imported = await api("migration/apply", {
    plan,
    digest,
    request_id: "care-import-roster-2026",
    confirm: true,
  });
  const id = imported.items[0].patient_id;
  await click("Manage");
  await click("Offices");
  await click("Review schedule names");
  await modal.getByRole("checkbox").check();
  await save("Add to setup");
  await click("Care import");
  const next = await page.evaluate(() => dayOffset(localDate(), 12));
  const rows = [
    [
      "external_id",
      "record_id",
      "type",
      "description",
      "code",
      "fee",
      "provider",
      "operatory",
      "start",
      "end",
      "due_date",
      "service_ids",
      "recall_id",
    ],
    [
      "A001",
      "V1",
      "appointment",
      "Follow-up",
      "",
      "",
      "Morgan D",
      "Op A",
      `${next} 11:00`,
      `${next} 11:35`,
      "",
      "",
      "R1",
    ],
    [
      "A001",
      "T1",
      "accepted",
      "Reviewed service",
      "DEMO-REVIEW",
      "82.50",
      "Morgan D",
      "",
      "",
      "",
      "",
      "",
      "",
    ],
    ["A001", "R1", "recall", "Summer recall", "", "", "", "", "", "", next, "T1", ""],
  ];
  await page
    .locator("#care-file")
    .setInputFiles({
      name: "visit.csv",
      mimeType: "text/csv",
      buffer: Buffer.from(rows.map((r) => r.join(",")).join("\n")),
    });
  await click("Match resources");
  await click("Preview care");
  await expect(page.locator("#notice")).toContainText("Complete each provider and room match");
  await page
    .getByRole("combobox", { name: "Provider · Morgan D", exact: true })
    .selectOption("Dr. Morgan");
  await page
    .getByRole("combobox", { name: "Operatory · Op A", exact: true })
    .selectOption("Room 2");
  await click("Preview care");
  await expect(modal).toContainText("Summer recall");
  await expect(modal).toContainText("$82.50");
  await shot("care-conversion");
  expect((await api("state")).appointments).toHaveLength(4);
  await modal.getByRole("checkbox").check();
  await save("Import care");
  const state = await api("state"),
    visit = state.appointments.find((a) => a.patient_id === id),
    service = state.procedures.find((p) => p.patient_id === id);
  expect(service).toMatchObject({ status: "accepted", fee_cents: 8250 });
  expect(visit).toMatchObject({
    procedure_ids: [service.id],
    start: `${next}T11:00`,
    operatory: "Room 2",
    provider: "Dr. Morgan",
  });
  expect(state.recalls[0]).toMatchObject({ appointment_id: visit.id, status: "scheduled" });
  expect(state.ledger).toHaveLength(0);
  await click("Open receipt");
  await expect(page.locator("#work-paper")).toContainText("Reviewed service");
  await click("Close preview");
  const download = page.waitForEvent("download");
  await click("Export IDs");
  expect((await download).suggestedFilename()).toMatch(/^enamel-care-ids-\d+\.csv$/);
});
