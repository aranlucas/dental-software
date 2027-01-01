const { test, expect } = require("./practice.cjs");
test("prepare fictional prescription history, review it with chart data and verify reported use separately", async ({
  page,
  practice,
}) => {
  const { api, click, save, fill, modal, shot, button } = practice;
  const check = () => modal.getByRole("checkbox").check();
  await click("Chart");
  await click("Prescriptions");
  await click("Directory");
  await click("Add pharmacy");
  await fill("Pharmacy name", "Example Pharmacy");
  await fill("Location and address", "12 Demo Way");
  await fill("Phone", "555-0189");
  await save("Save pharmacy");
  await page.locator("#rx-library [name=kind]").selectOption("template");
  await click("Add template");
  await fill("Template name", "Fictional entry");
  await fill("Medication name", "Demo capsule");
  await fill("Recorded directions", "Fictional directions only");
  await fill("Recorded quantity", "Demo package");
  await fill("Recorded refills", "0");
  await save("Save template");
  await click("Patient history");
  await click("Set preference");
  await modal.locator("[name=pharmacy_id]").selectOption({ index: 1 });
  await fill("Reason for preference", "Patient request");
  await check();
  await save("Save preference");
  await expect(page.locator(".rx-preference")).toContainText("Example Pharmacy");
  await click("New draft");
  await modal.locator("[name=template_id]").selectOption({ index: 1 });
  await expect(modal.locator("[name=name]")).toHaveValue("Demo capsule");
  await expect(modal.locator("[name=refills]")).toHaveValue("0");
  await fill("Provider or source", "Training provider");
  await modal.locator("[name=source]").selectOption("Practice simulation");
  await modal.locator("[name=appointment_id]").selectOption("2");
  await modal.locator("[name=procedure_id]").selectOption("3");
  await check();
  await save("Save draft");
  await click("Review queue");
  await expect(page.locator("#rx-work")).toContainText("Alex Rivera");
  await click("Review draft");
  await expect(modal).toContainText("Invalid for dispensing");
  await expect(modal).toContainText("Example Pharmacy");
  await expect(modal).toContainText("Fictional directions only");
  await shot("rx-review");
  await check();
  await save("Sign history");
  await expect(page.locator("#rx-work")).toContainText("No drafts");
  const initial = await api("state");
  expect(initial.medical_entries).toEqual([]);
  await click("Chart");
  await click("Medical lists");
  await click("Prescription history");
  await expect(page.locator(".rx-record")).toContainText("Demo capsule");
  await click("Verify reported use");
  await expect(modal.locator("[name=title]")).toHaveValue("Demo capsule");
  await fill("Reported use and notes", "Fictional report independently confirmed");
  await modal.locator("[name=confirm]").check();
  await save("Record item");
  await expect(page.locator(".rx-record")).toContainText("Medication report");
  await click("Renewal request");
  await fill("Renewal request details", "Outside renewal reported");
  await check();
  await save("Save draft");
  await click("Review draft");
  await expect(modal).toContainText("Same name on the medication list");
  await fill("Flag review notes", "Compared to prior report");
  await check();
  await save("Sign history");
  await page.locator("#rx-filters [name=include]").selectOption("all");
  await expect(page.locator(".rx-record")).toHaveCount(2);
  await click("Print history");
  await expect(page.locator("#work-paper .rx-disclaimer")).toHaveCount(2);
  await click("Close preview");
  await click("Practice history");
  await fill("Find history", "Alex");
  await expect(page.locator("#rx-table")).toContainText("Demo capsule");
  const download = page.waitForEvent("download");
  await click("Export CSV");
  expect((await download).suggestedFilename()).toContain("fictional-prescription-history");
  await click("Patient history");
  await button("Record end").click();
  await fill("Reason", "Reported end");
  await check();
  await save("Record end");
  const s = await api("state");
  expect(s.rx_history).toHaveLength(3);
  expect(s.medical_entries[0].status).toBe("active");
  expect(s.ledger).toEqual([]);
});
test("transcribe an older note, edit a review and track closure without creating clinical history", async ({
  page,
  practice,
}) => {
  const { api, click, save, fill, modal, shot } = practice;
  await api("care/specialty", {
    patient_id: 1,
    record_type: "Prescription history",
    service_date: "2025-02-05",
    description: "Older sample",
    reference: "Sample paper note",
  });
  await page.evaluate(() => load());
  await click("Chart");
  await click("Prescriptions");
  await click("Transcribe");
  await expect(modal).toContainText("Older sample");
  await fill("Medication name", "Fictional entry");
  await fill("Provider or source", "Outside record");
  await modal.getByRole("checkbox").check();
  await save("Save draft");
  await click("Edit draft");
  await fill("Internal notes", "Draft only");
  await modal.getByRole("checkbox").check();
  await save("Save draft");
  await page.setViewportSize({ width: 390, height: 844 });
  await shot("rx-mobile");
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
  await click("Close draft");
  await fill("Reason for closure", "Duplicate");
  await modal.getByRole("checkbox").check();
  await save("Close draft");
  await expect(page.locator("#content")).toContainText("Closed drafts");
  await expect(page.locator("#content")).toContainText("Older sample");
  expect((await api("state")).rx_history).toEqual([]);
});
