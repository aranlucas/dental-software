const { test, expect } = require("./practice.cjs");
const { surgeryCase } = require("./surgery-fixture.cjs");
async function open(practice, page, csv, filename = "device.csv") {
  const { click, fill, modal } = practice;
  await click("Import readings");
  await fill("Source or device", "Fictional device");
  await fill("Unique report reference", "S-119");
  await modal
    .locator("input[type=file]")
    .setInputFiles({ name: filename, mimeType: "text/csv", buffer: Buffer.from(csv) });
  await click("Read columns");
  const choose = (name, key) =>
    modal.getByRole("combobox", { name, exact: true }).selectOption(key);
  await choose("Field for TIME", "at");
  await choose("Field for HR", "pulse");
  await choose("Unit for HR", "bpm");
  const sign = async () => {
    await modal.locator("[name=patient_match]").check();
    await modal.locator("[name=confirm]").check();
  };
  return { choose, sign, preview: page.locator("#surgery-grid-preview") };
}
test("explicitly map device report columns, review all rows and preserve only the selected data and its reference", async ({
  practice,
  page,
}) => {
  const { click, save, api, shot, fill } = practice;
  await surgeryCase(practice, page, { started: true });
  const csv =
    "TIME,HR,Et,Name,Unused\n09:05,072,5.00,Alex Rivera,PRIVATE SOURCE COMMENT\n09:15,75,5.13,Alex Rivera,STAFF MEMO\n";
  const { choose, sign, preview } = await open(practice, page, csv, "confidential-name.csv");
  await choose("Field for Et", "etco2");
  await choose("Field for Name", "name");
  await choose("Unit for Et", "kPa");
  const req = page.waitForRequest((r) => r.url().endsWith("/api/surgery/measurements/preview"));
  await click("Preview readings");
  const q = (await req).postData();
  expect(q).not.toContain("PRIVATE SOURCE COMMENT");
  expect(q).not.toContain("confidential-name");
  expect(q).not.toContain("Unused");
  await expect(preview).toContainText("Compare every row");
  await expect(preview).toContainText("5.13 kPa");
  await expect(preview).toContainText("072 bpm");
  await preview.evaluate((el) => el.scrollIntoView());
  await shot("surgical-import");
  await fill("Unique report reference", "S-120");
  await expect(preview).toBeEmpty();
  await click("Preview readings");
  await sign();
  await save("Sign imported readings");
  const s = await api("state");
  expect(s.surgery_measurement_imports).toHaveLength(1);
  expect(s.surgery_measurement_imports[0].reference).toBe("S-120");
  expect(JSON.stringify(s)).not.toContain("PRIVATE SOURCE COMMENT");
  expect(s.surgery_events.filter((e) => e.batch_id)).toHaveLength(2);
  await expect(page.locator(".surgery-log")).toContainText("Report S-120");
  await click("Print surgical record");
  await expect(page.locator("#work-paper")).toContainText("Data row 2");
});
test("keep mixed-patient and malformed files out of the timeline and reject stale previews without partial imports", async ({
  practice,
  page,
}) => {
  const { api, click, modal } = practice;
  const { time } = await surgeryCase(practice, page, { started: true });
  let data = await open(
    practice,
    page,
    "TIME\tHR\tPatient\n09:05\t71\tAlex Rivera\n09:15\t70\tJamie Chen",
    "export.tsv",
  );
  await data.choose("Field for Patient", "name");
  await click("Preview readings");
  await expect(page.locator("#form-error")).toContainText("Data row 2");
  await expect(data.preview).toBeEmpty();
  await modal.press("Escape");
  data = await open(practice, page, "TIME,HR\n09:05,75\n09:15,abc");
  await click("Preview readings");
  await expect(page.locator("#form-error")).toContainText("Data row 2");
  await modal.press("Escape");
  data = await open(practice, page, "TIME,HR\n09:05,75\n09:15,83");
  await click("Preview readings");
  await data.sign();
  await time(2, "note", "09:02");
  await click("Sign imported readings");
  await expect(page.locator("#form-error")).toContainText("changed");
  const chart = await api("state");
  expect(chart.surgery_measurement_imports).toHaveLength(0);
  expect(chart.surgery_events.filter((e) => e.readings)).toHaveLength(0);
});
