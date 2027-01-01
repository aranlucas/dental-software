const { test, expect } = require("./practice.cjs");
test("record readings in two unit systems, view a trend, attach to an exam and correct it", async ({
  page,
  practice,
}) => {
  const { click, modal, fill, save, button, api, shot } = practice;
  await click("Chart");
  await click("Vital signs");
  await click("Record readings");
  await fill("Reading date", "2025-04-02");
  await fill("Local time", "11:02");
  await fill("Systolic", "122");
  await fill("Diastolic", "81");
  await fill("Pulse", "71");
  await fill("Oxygen saturation", "99");
  await fill("Temperature", "98.6");
  await modal.getByLabel("Temperature unit", { exact: true }).selectOption("°F");
  await fill("Height", "70");
  await modal.getByLabel("Height unit", { exact: true }).selectOption("in");
  await fill("Weight", "165");
  await modal.getByLabel("Weight unit", { exact: true }).selectOption("lb");
  await modal.locator("[name=arm]").selectOption("Left");
  await modal.locator("summary").click();
  await fill("Hemoglobin A1c", "5.3");
  await fill("Pain score", "0");
  await modal.getByRole("checkbox").check();
  await save("Sign readings");
  const record = page.locator(".vs-entry").first();
  await expect(record).toContainText("23.7 kg/m²");
  await expect(record).toContainText("5.3 %");
  await click("Repeat");
  await expect(modal.locator("[name=value_pulse]")).toHaveValue("");
  await fill("Reading date", "2025-04-07");
  await fill("Local time", "13:30");
  await fill("Systolic", "120");
  await fill("Diastolic", "84");
  await fill("Pulse", "75");
  await modal.getByLabel("Weight unit", { exact: true }).selectOption("kg");
  await fill("Weight", "74");
  await modal.getByRole("checkbox").check();
  await save("Sign readings");
  await expect(page.locator(".vs-point")).toHaveCount(2);
  await page.locator("#vs-graph").scrollIntoViewIfNeeded();
  await shot("vitals");
  expect(
    await record.evaluate((el) => {
      const item = el.getBoundingClientRect(),
        heading = el.querySelector("header").getBoundingClientRect();
      return heading.left >= item.left && heading.right <= item.right;
    }),
  ).toBe(true);
  await page.locator("#vs-metric").selectOption("weight");
  await click("Previous reading");
  const chart = page.locator(".vs-readout");
  await expect(chart).toContainText("165 lb");
  await expect(chart).toContainText("74.843 kg");
  await click("Next reading");
  await expect(chart).toContainText("74 kg");
  await click("Exams & health");
  await expect(page.locator(".vs-latest")).toContainText("75 bpm");
  await click("New exam");
  await modal.getByLabel("Vital signs at signing").selectOption({ index: 1 });
  await fill("Subjective · patient concerns", "Fictional training");
  await fill("Objective · observations", "Sample observations");
  await fill("Assessment", "Example");
  await fill("Plan", "Test");
  await modal.getByRole("checkbox").check();
  await save("Sign exam");
  await expect(page.locator("#content")).toContainText("Vital signs at signing");
  await click("View vital signs");
  await button("Correct", record).click();
  await fill("Pulse", "72");
  await fill("Reason for correction", "Recorded number corrected");
  await modal.getByRole("checkbox").check();
  await save("Sign correction");
  await expect(record).toContainText("72 bpm");
  await expect(record).not.toContainText("75 bpm");
  await click("Include corrections");
  await expect(page.locator(".vs-entry")).toHaveCount(3);
  await expect(page.locator(".vs-point")).toHaveCount(2);
  await click("Print readings");
  await expect(page.locator("#work-paper")).toContainText("Replaced by");
  await click("Close preview");
  const [file] = await Promise.all([page.waitForEvent("download"), click("Export CSV")]);
  expect(file.suggestedFilename()).toMatch(/vitals-1-.*csv/);
  await click("Exams & health");
  await expect(page.locator("#content")).toContainText("Later correction");
  const s = await api("state");
  expect(s.examinations[0].vital_reading).toContain("75 bpm");
  expect(s.ledger).toHaveLength(0);
});
test("transcribe an undated time from earlier notes and void the transcription without losing the note", async ({
  page,
  practice,
}) => {
  const { api, click, fill, save, modal, shot } = practice;
  await api("care/specialty", {
    patient_id: 1,
    record_type: "Vital signs",
    description: "Prior weight",
    reference: "Earlier test record",
    service_date: "2024-09-10",
    notes: "Source noted 60 kilograms.",
  });
  await page.evaluate(() => load());
  await click("Chart");
  await click("Vital signs");
  await click("Transcribe");
  await expect(modal).toContainText("Source noted 60 kilograms");
  await fill("Provider or source", "Historical sample");
  await fill("Weight", "60");
  await modal.getByRole("checkbox").check();
  await save("Sign readings");
  await expect(page.locator(".vs-entry")).toContainText("time unknown");
  await page.setViewportSize({ width: 390, height: 844 });
  await shot("vitals-mobile");
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
  await click("Void");
  await fill("Reason for voiding", "Wrong time period");
  await modal.getByRole("checkbox").check();
  await save("Void readings");
  await expect(page.locator(".vs-entry")).toHaveCount(0);
  await expect(page.locator("#content")).toContainText("Prior weight");
  await click("Include corrections");
  await expect(page.locator(".vs-entry")).toHaveCount(2);
  await expect(page.locator("#content")).toContainText("Wrong time period");
});
