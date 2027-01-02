const { test, expect } = require("./practice.cjs");
const { surgeryCase } = require("./surgery-fixture.cjs");
const { readFile } = require("node:fs/promises");
async function set(p, at, opts = {}) {
  const { click, modal, fill, save } = p;
  await click("Record measurements");
  await fill("Measurement time", at);
  await fill("Measurement source", "Manual review");
  await fill("Pulse", opts.pulse || "071");
  await fill("Systolic", "122");
  await fill("Diastolic", "81");
  await fill("End-tidal CO₂", opts.co2 || "5.20");
  await fill("Temperature", opts.temp || "98.60");
  await fill("Observation notes", "Staff notes only");
  await modal.getByLabel("Temperature unit").selectOption(opts.temp ? "°C" : "°F");
  await modal.getByLabel("End-tidal CO₂ unit").selectOption(opts.co2 ? "mmHg" : "kPa");
  await modal.locator("[name=confirm]").check();
  await save("Sign measurements");
}
test("review original operative units alongside the graph, correct a reading and export only the current measured values", async ({
  practice,
  page,
}) => {
  const { click, fill, modal, save, button, shot } = practice;
  const { at } = await surgeryCase(practice, page, { started: true });
  await set(practice, at("09:03"));
  await set(practice, at("09:16"), { pulse: "74", temp: "36.8", co2: "37" });
  await set(practice, at("09:21"), { pulse: "79", temp: "37.0", co2: "38" });
  const area = page.locator(".surgery-observations");
  await expect(area.getByRole("img")).toHaveAccessibleName("Blood pressure over time in mmHg");
  await area.getByLabel("Graph measurement").selectOption({ label: "End-tidal CO₂" });
  await expect(area.getByRole("img")).toHaveAccessibleName("End-tidal CO₂ over time in mmHg");
  await expect(area).toContainText("5.20 kPa");
  await expect(area).toContainText("37 mmHg");
  await expect(area.locator("circle")).toHaveCount(3);
  await area.evaluate((el) => el.scrollIntoView());
  await shot("surgical-observations");
  const entry = page.locator(".surgery-log li").filter({ hasText: "071 bpm" });
  await button("Correct measurements", entry).click();
  await expect(modal.getByLabel("Temperature unit")).toHaveValue("°F");
  await expect(modal.getByLabel("End-tidal CO₂ unit")).toHaveValue("kPa");
  await fill("Pulse", "75");
  await modal.locator("[name=reason]").fill("Review source");
  await modal.locator("[name=confirm]").check();
  await save("Sign correction");
  await expect(entry).toHaveCount(0);
  const file = page.waitForEvent("download");
  await click("Readings CSV");
  const csv = await readFile(await (await file).path(), "utf8");
  expect(csv).toContain("98.60");
  expect(csv).toContain("kPa");
  expect(csv).toContain("75");
  expect(csv).not.toContain("071");
  expect(csv).not.toContain("Alex Rivera");
  expect(csv).not.toContain("Staff notes only");
  await click("Print surgical record");
  const paper = page.locator("#work-paper");
  await expect(paper.getByRole("img", { name: "Temperature over time in °C" })).toHaveCount(1);
  await expect(paper).toContainText("071 bpm");
  await expect(paper).toContainText("Review source");
});
test("reject partial pressure sets and duplicate times while keeping unsaved values visible on a phone", async ({
  practice,
  page,
}) => {
  const { fill, click, modal, save, shot } = practice;
  const { at } = await surgeryCase(practice, page, { started: true });
  await page.setViewportSize({ width: 390, height: 810 });
  await click("Record measurements");
  await fill("Measurement time", at("09:36"));
  await fill("Measurement source", "Example instrument");
  await fill("Systolic", "116");
  await modal.locator("[name=confirm]").check();
  await click("Sign measurements");
  await expect(page.locator("#form-error")).toContainText("both parts");
  await fill("Diastolic", "80");
  await save("Sign measurements");
  await page.locator(".surgery-observations").evaluate((el) => el.scrollIntoView());
  await shot("mobile-surgical-observations");
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
  await click("Record measurements");
  await fill("Measurement time", at("09:36"));
  await fill("Measurement source", "Example instrument");
  await fill("Pain score", "0");
  await modal.locator("[name=confirm]").check();
  await click("Sign measurements");
  await expect(page.locator("#form-error")).toContainText("minute");
  await expect(modal.getByLabel("Pain score")).toHaveValue("0");
});
