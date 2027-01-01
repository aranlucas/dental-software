const { test, expect } = require("./practice.cjs");
async function stock(practice) {
  const { api } = practice;
  const supplier = await api("supplies/suppliers", { name: "Example Supplier", active: true });
  const item = await api("supplies/items", {
    name: "Demo implant",
    sku: "FX-1",
    barcode: "0123",
    supplier_id: supplier.id,
    supplier_sku: "Z12",
    unit: "unit",
    category: "Implants",
    unit_cents: 8100,
    reorder: 1,
    target: 4,
    location: "Storage",
    active: true,
    track_expiry: true,
  });
  return api("supplies/opening", {
    item_id: item.id,
    request_id: "opening-device-0001",
    unit_cents: 8100,
    quantity: 3,
    batch: "LOT-001",
    expiry: "2099-12-31",
    location: "Storage",
    note: "Counted",
  });
}
test("register an implant against a lot, record a restoration, print the passport and trace a hold", async ({
  page,
  practice,
}) => {
  const { click, fill, modal, save, api, shot } = practice;
  const lot = await stock(practice);
  await page.evaluate(() => load());
  await click("Chart");
  await click("Implants");
  await click("Register device");
  await modal.locator("[name=tooth]").selectOption("8");
  await fill("Manufacturer", "Fictional Devices");
  await fill("System or model", "Demo series");
  await fill("Serial number", "TEMP-102");
  await fill("Diameter (mm)", "3.75");
  await fill("Length (mm)", "10");
  await modal.locator("[name=stock_kind]").selectOption("lot");
  await modal.locator("[name=lot_id]").selectOption(String(lot.lot_id));
  await expect(modal.locator("[name=batch]")).toBeDisabled();
  await fill("Provider", "Dr. Morgan");
  await fill("Clinical notes", "Internal clinical text");
  await modal.getByRole("checkbox").check();
  await save("Sign registration");
  const device = page.locator(".imp-card");
  await expect(device).toContainText("LOT-001");
  await click("Record event");
  await modal.locator("[name=action]").selectOption("restore");
  await fill("Clinical notes", "Internal follow-up");
  await modal.getByRole("checkbox").check();
  await save("Sign event");
  await expect(device).toContainText("Restored");
  await click("Print passport");
  await expect(page.locator("#work-paper")).toContainText("TEMP-102");
  await expect(page.locator("#work-paper")).not.toContainText("Internal");
  await click("Close preview");
  await api("supplies/holds", {
    lot_id: lot.lot_id,
    held: true,
    reason: "Review",
    request_id: "implant-hold-review-1",
  });
  await page.evaluate(() => load());
  await expect(device).toContainText("Lot on hold");
  await shot("implant");
  await click("Practice register");
  await fill("Patient, lot, serial or device", "lot-001");
  await expect(page.locator("#imp-results")).toContainText("Alex Rivera");
  await click("Open site");
  await page.setViewportSize({ width: 390, height: 844 });
  await shot("implant-mobile");
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
  await page.setViewportSize({ width: 1280, height: 820 });
  await click("Chart & history");
  expect(await page.evaluate(() => toothRecord("8").state)).toBe("implant");
  await page.evaluate(() => act("tooth-select:8"));
  await click("View implants");
  const s = await api("state");
  expect(s.ledger).toEqual([]);
  expect(s.supply_lots[0].quantity).toBe(2);
  expect(s.implant_devices[0].status).toBe("restored");
});
test("link an abutment to an outside fixture and void an erroneous removal", async ({
  page,
  practice,
}) => {
  const { click, fill, modal, save, api, button } = practice;
  await click("Chart");
  await click("Implants");
  await click("Register device");
  await modal.locator("[name=tooth]").selectOption("13");
  await modal.locator("[name=source]").selectOption("outside");
  await fill("Manufacturer", "Demo manufacturer");
  await fill("System or model", "Outside system");
  await fill("Provider", "Fictional practice");
  await fill("Clinical notes", "Imported test record");
  await modal.getByRole("checkbox").check();
  await save("Sign registration");
  await click("Add component");
  await fill("Manufacturer", "Demo manufacturer");
  await fill("System or model", "Demo abutment");
  await fill("Lot number", "A-12");
  await fill("Clinical notes", "Fictional component");
  await modal.getByRole("checkbox").check();
  await save("Sign registration");
  const part = page.locator(".imp-card").filter({ hasText: "Demo abutment" });
  await button("Record event", part).click();
  await modal.locator("[name=action]").selectOption("remove");
  await fill("Clinical notes", "In error");
  await modal.getByRole("checkbox").check();
  await save("Sign event");
  await expect(part.locator(".imp-state")).toContainText("Removed");
  await part.locator(".imp-history > summary").click();
  await part.locator(".imp-event > summary").first().click();
  await button("Void entry", part).first().click();
  await fill("Reason for voiding", "Transcription error");
  await modal.getByRole("checkbox").check();
  await save("Void entry");
  await expect(part.locator(".imp-state")).toContainText("Placed");
  const s = await api("state");
  expect(s.implant_events).toHaveLength(4);
  expect(s.implant_devices[1].fixture_id).toBe(s.implant_devices[0].id);
});
