const { test, expect } = require("./practice.cjs");
async function sample({ api }) {
  const supplier = await api("supplies/suppliers", { name: "Fictional supplier", active: true });
  const item = await api("supplies/items", {
    name: "Demo fixture",
    sku: "PN-8",
    barcode: "DEMO0008",
    supplier_id: supplier.id,
    supplier_sku: "Z81",
    unit: "each",
    category: "Implants",
    unit_cents: 2100,
    reorder: 2,
    target: 6,
    location: "Storage",
    active: true,
    track_expiry: false,
  });
  const stock = await api("supplies/opening", {
    item_id: item.id,
    request_id: "product-notice-stock-001",
    unit_cents: 2100,
    quantity: 5,
    batch: "PN-LOT-A",
    expiry: "",
    location: "Storage",
    note: "Stock count",
  });
  await api("implants/record", {
    patient_id: 1,
    revision: 0,
    action: "register",
    service_date: "2024-02-14",
    provider: "Dr. Example",
    notes: "Fictional outside history",
    device: {
      tooth: "9",
      component: "fixture",
      source: "outside",
      manufacturer: "Northwind",
      system: "Demo fixture",
      batch: "PN-LOT-A",
      serial: "ABC-009",
    },
    confirm: true,
    request_id: "product-notice-outside-001",
  });
  await api("supplies/use", {
    lot_id: stock.lot_id,
    revision: 1,
    quantity: 1,
    patient_id: 1,
    request_id: "product-notice-use-001",
  });
  return { item, stock };
}
test("review a matching issue and outside device, track follow-up, close and retain the lot hold", async ({
  page,
  practice,
}) => {
  const { click, save, modal, fill, api, shot, button } = practice;
  const { item } = await sample(practice);
  await page.evaluate(() => load());
  await click("Supplies");
  await click("Product notices");
  await click("New notice");
  await fill("Notice reference", "PN-24");
  await fill("Issuer", "Northwind test");
  await modal.locator("[name=item_id]").selectOption(String(item.id));
  await fill("Device manufacturer", "northwind");
  await fill("Lot numbers", "pn-lot-a");
  await fill("Notice details", "Review sample stock and trace the lot.");
  await click("Preview matches");
  await expect(page.locator("#notice-matches")).toContainText("Alex Rivera");
  await expect(page.locator("#notice-matches")).toContainText("Outside placement");
  await expect(page.locator("#notice-matches")).toContainText("Issue #");
  await expect(page.locator("#notice-matches .notice-group")).toHaveCount(1);
  await expect(page.locator(".notice-keys")).toContainText("No hold");
  await click("Confirm notice");
  await modal.getByRole("checkbox").check();
  await save("Open notice");
  await expect(page.locator(".notice-keys")).toContainText("On hold");
  await expect(button("Close notice")).toBeDisabled();
  await click("Record review");
  await modal.locator("[name=outcome]").selectOption("callback");
  await fill("Review notes", "Patient requested a return call");
  await modal.getByRole("checkbox").check();
  await save("Save review");
  await expect(page.locator(".notice-group header")).toContainText("Callback due");
  expect(
    await page.locator(".notice-group").evaluate((el) => {
      const item = el.getBoundingClientRect(),
        heading = el.querySelector("header").getBoundingClientRect();
      return heading.left >= item.left && heading.right <= item.right;
    }),
  ).toBe(true);
  await click("View implants");
  await click("Notice PN-24");
  await click("Record review");
  await modal.locator("[name=outcome]").selectOption("resolved");
  await expect(modal.locator("[name=due_date]")).toBeDisabled();
  await fill("Review notes", "Review completed by phone outside this demo");
  await modal.getByRole("checkbox").check();
  await save("Save review");
  await expect(button("Close notice")).toBeEnabled();
  await click("Print trace");
  await expect(page.locator("#work-paper")).toContainText("Review completed by phone");
  await click("Close preview");
  const download = page.waitForEvent("download");
  await click("Export trace");
  expect((await download).suggestedFilename()).toContain(".csv");
  await click("Close notice");
  await fill("Resolution and stock disposition", "Stock retained on hold.");
  await modal.getByRole("checkbox").check();
  await save("Close notice");
  await expect(button("Reopen notice")).toBeVisible();
  await shot("notice-detail");
  await click("All notices");
  await page.locator("#notice-filters [name=queue]").selectOption("closed");
  await fill("Patient, lot or reference", "alex");
  await expect(page.locator("#notice-results")).toContainText("PN-24");
  await page.setViewportSize({ width: 390, height: 844 });
  await shot("notice-mobile");
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
  const s = await api("state");
  expect(s.supply_holds[0].held).toBe(true);
  expect(s.notice_reviews).toHaveLength(3);
  expect(s.ledger).toEqual([]);
});
