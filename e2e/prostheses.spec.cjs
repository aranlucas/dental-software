"use strict";
const { test, expect } = require("./practice.cjs");
test("record an upper bridge, service, correct, replace and locate it through the register", async ({
  page,
  practice,
}) => {
  const { button, click, fill, save, api, shot, modal } = practice;
  const choose = (name, value, loc = modal) =>
    loc.getByRole("combobox", { name, exact: true }).selectOption(value);
  const sign = async (label) => {
    await modal.locator("[name=confirm]").check();
    await save(label);
  };
  const content = page.locator("#content");
  await click("Chart");
  await click("Prostheses");
  await click("Register device");
  await fill("Provider", "Dr. Fictional");
  await fill("Device label", "Upper bridge");
  await choose("Appliance", "bridge");
  await click("Tooth 9");
  await choose("Mark as", "supports");
  await click("Tooth 8");
  await click("Tooth 10");
  await expect(modal.getByLabel("Supports", { exact: true })).toHaveValue("8, 10");
  await shot("prosthesis-sites");
  await fill("Material", "Training ceramic");
  await fill("Serial or lot", "BR-1001");
  await fill("Warranty ends", "2099-01-01");
  await modal.getByText("Treatment links").click();
  await modal.locator("[name=pd_procedure]").check();
  await fill("Service notes", "Placed example");
  await sign("Sign registration");
  await expect(content).toContainText("Supports 8, 10");
  await shot("prosthesis-bridge");
  await click("Record service");
  await choose("Service", "send");
  await fill("Service notes", "Example repair");
  await sign("Sign service");
  await expect(content).toContainText("At lab");
  await click("Record service");
  await choose("Service", "return");
  await fill("Service notes", "Returned to use");
  await sign("Sign service");
  await button("Correct entry").first().click();
  await fill("Correction reason", "Correct service note");
  await modal.getByRole("textbox", { name: "Service notes", exact: true }).fill("Received today");
  await sign("Sign correction");
  await expect(content).toContainText("Superseded");
  await expect(content).toContainText("Received today");
  await click("Register replacement");
  await expect(modal.getByLabel("Prior placement date", { exact: true })).toHaveValue(
    await page.evaluate(() => localDate()),
  );
  await fill("Device label", "Replacement bridge");
  await fill("Reason for replacement", "New demonstration");
  await fill("Provider", "Dr. Fictional");
  await fill("Service notes", "Documented replacement");
  await sign("Sign registration");
  await click("Earlier device");
  await expect(content).toContainText("Replaced");
  await expect(button("Record service")).toHaveCount(0);
  await click("Open replacement");
  await click("Print record");
  await expect(page.locator("#work-paper")).toContainText("New demonstration");
  await click("Close preview");
  await click("Back to register");
  await click("Practice register");
  await choose("Show", "all", content);
  await fill("Find a record", "BR-1001");
  await click("Open device");
  await expect(content).toContainText("Upper bridge");
  await page.setViewportSize({ width: 390, height: 844 });
  await shot("prosthesis-mobile");
  expect(
    await page
      .locator(".prost-chart .prost-range")
      .evaluate((el) => el.scrollWidth <= el.clientWidth),
  ).toBe(true);
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
  const state = await api("state");
  expect(state.prostheses).toHaveLength(2);
  expect(state.prosthetic_events).toHaveLength(5);
  expect(state.ledger).toHaveLength(0);
});
test("link an outside specialty record with unknown placement and inspect the device from its chart tooth", async ({
  page,
  practice,
}) => {
  const { api, click, modal, fill, save } = practice;
  const old = await api("care/specialty", {
    patient_id: 1,
    record_type: "Prosthesis",
    service_date: "2024-08-01",
    tooth: "22",
    description: "Outside crown",
    reference: "Earlier office",
    notes: "Transferred history",
  });
  await page.evaluate(() => load());
  await click("Chart");
  await click("Specialty records");
  await click("Open prostheses");
  await click("Link registration");
  await expect(modal.getByRole("combobox", { name: "Arch", exact: true })).toHaveValue("lower");
  await expect(modal.getByLabel("Placement date", { exact: true })).toHaveValue("");
  await modal.getByRole("combobox", { name: "Appliance", exact: true }).selectOption("crown");
  await fill("Provider", "Outside record");
  await modal.locator("[name=confirm]").check();
  await save("Sign registration");
  const content = page.locator("#content");
  await expect(content).toContainText("Date unknown");
  await click("Chart & history");
  await page.locator('[data-chart-tooth="22"]').press("Enter");
  const inspector = content.locator(".tooth-inspector").first();
  await expect(inspector).toContainText("Outside crown");
  await inspector.getByRole("button", { name: "Details", exact: true }).click();
  await click("Void entry");
  await fill("Reason for void", "History linked in error");
  await modal.locator("[name=confirm]").check();
  await save("Sign void");
  await expect(content).toContainText("This registration was voided");
  const history = await api("patients/1/clinical-history/print?kind=prosthetic_events");
  expect(history.events.map((e) => e.record.status)).toEqual(["void", "superseded"]);
  expect(history.events[1].record.legacy_id).toBe(old.id);
});
