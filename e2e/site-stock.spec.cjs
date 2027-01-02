"use strict";
const { test, expect } = require("./practice.cjs");
async function setup(p, page) {
  const add = (code) =>
    p.api("office/sites", {
      code,
      name: `Supply ${code}`,
      active: true,
      phone: "555-0100",
      directions: "Entry",
      hours: "9–5",
      address: "Practice",
    });
  const east = await add("EAST"),
    west = await add("WEST");
  const supplier = await p.api("supplies/suppliers", { name: "Demo PPE", active: true });
  const item = await p.api("supplies/items", {
    sku: "DM-100",
    name: "Demo masks",
    barcode: "883300",
    supplier_id: supplier.id,
    supplier_sku: "ABB",
    unit: "box",
    category: "PPE",
    unit_cents: 700,
    reorder: 3,
    target: 12,
    track_expiry: true,
    location: "Main",
    active: true,
  });
  await p.api("supplies/opening", {
    item_id: item.id,
    request_id: "site-stock-opening-001",
    quantity: 2,
    batch: "F-500",
    location: "A Cabinet",
    expiry: "2099-03-24",
    unit_cents: 650,
    note: "Opening balance",
  });
  await page.evaluate(() => load());
  await p.click("Supplies");
  await p.click("Office stock");
  return { east, west, supplier, item };
}
async function assign(p, east) {
  await p.click("Assign shelf");
  await p.modal.getByLabel("Stock office").selectOption(String(east.id));
  await p.fill("Reason", "Initial setup");
  await p.modal.getByLabel("I checked the storage label and office.").check();
  await p.save("Save assignment");
}
async function target(p, s) {
  await p.click("Set stock target");
  await p.modal.getByLabel("Stock office").selectOption(String(s.id));
  await p.fill("Reorder at or below", "4");
  await p.fill("Restock to", "10");
  await p.fill("Reason", "Restock every Friday");
  await p.modal.getByLabel("I checked these unit quantities for this office.").check();
  await p.save("Save target");
}
test("map an existing shelf and reorder up to its office target while leaving the practice stock target unchanged", async ({
  practice: p,
  page,
}) => {
  const { east, item } = await setup(p, page);
  const stock = page.locator(".ss-wrap");
  await expect(stock).toContainText("Unassigned");
  await assign(p, east);
  await target(p, east);
  await expect(stock).toContainText("Order 8");
  await expect(stock).toContainText("$13.00");
  await p.shot("office-stock");
  await p.click("Inspect");
  const preview = page.locator("#work-paper");
  await expect(preview).toContainText("F-500");
  await expect(preview).toContainText("Restock every Friday");
  await p.click("Close preview");
  await p.click("Draft order");
  await expect(p.modal.getByLabel("Units to order")).toHaveValue("8");
  await p.fill("Order reference", "SITE-100");
  await p.click("Save office draft");
  await expect(p.modal).toBeHidden();
  await expect(page.locator("#notice")).toContainText("Purchase draft saved in Orders.");
  await expect(stock).toContainText("8 in drafts");
  await expect(p.button("Draft order")).toHaveCount(0);
  await p.click("Print levels");
  await expect(preview).toContainText("DM-100");
  await expect(preview).not.toContainText("Alex Rivera");
  await p.click("Close preview");
  const [csv] = await Promise.all([page.waitForEvent("download"), p.click("Export levels")]);
  const text = require("node:fs").readFileSync(await csv.path(), "utf8");
  expect(text).toContain("Supply EAST");
  expect(text).toContain("DM-100");
  expect(text).not.toContain("F-500");
  const s = await p.api("state");
  expect(s.supply_items[0]).toEqual(item);
  expect(s.supply_orders[0]).toMatchObject({
    status: "draft",
    destination: "A Cabinet",
    site_restock: { site_id: east.id, recommended: 8 },
  });
  expect(s.ledger).toEqual([]);
});
test("late activity stops a stale order and retains the draft on a phone", async ({
  practice: p,
  page,
}) => {
  const { east, item } = await setup(p, page);
  await assign(p, east);
  await target(p, east);
  await page.setViewportSize({ width: 390, height: 830 });
  await expect(page.locator(".ss-wrap")).toContainText("Order 8");
  await p.shot("office-stock-phone");
  expect(
    await page.evaluate(() => document.documentElement.scrollWidth - innerWidth),
  ).toBeLessThanOrEqual(1);
  await p.click("Draft order");
  await p.fill("Order reference", "PREVIEW-183");
  await p.api("supplies/opening", {
    item_id: item.id,
    request_id: "site-stock-opening-002",
    quantity: 2,
    batch: "F-530",
    location: "a cabinet",
    expiry: "2099-03-01",
    unit_cents: 650,
    note: "Late delivery",
  });
  await p.click("Save office draft");
  await expect(page.locator("#form-error")).toContainText("changed");
  await expect(p.modal.getByLabel("Order reference")).toHaveValue("PREVIEW-183");
  expect((await p.api("state")).supply_orders).toEqual([]);
  await p.click("Cancel");
  await p.click("Refresh");
  await expect(page.locator(".ss-wrap")).toContainText("Order 6");
});
test("a new item target can show empty stock at a second office without assigning the same shelf twice", async ({
  practice: p,
  page,
}) => {
  const { east, west } = await setup(p, page);
  await assign(p, east);
  await target(p, west);
  await expect(page.locator(".ss-wrap")).toContainText("Order 10");
  await expect(p.button("Draft order")).toHaveCount(0);
  await p.click("Assign location");
  await p.fill("Storage label", "B Cabinet");
  await p.modal.getByLabel("Stock office").selectOption(String(west.id));
  await p.fill("Reason", "Open office");
  await p.modal.locator("[name=confirm]").check();
  await p.save("Save assignment");
  await expect(p.button("Draft order")).toBeVisible();
  await page.locator('[name="ss-office"]').selectOption(String(west.id));
  await p.click("Apply filters");
  const view = page.locator(".ss-wrap .panel").first().locator("tbody");
  await expect(view).toContainText("Supply WEST");
  await expect(view).not.toContainText("Supply EAST");
  await p.click("Target");
  await p.modal.getByLabel("Remove this local target").check();
  await p.fill("Reason", "No longer ordered");
  await p.modal.locator("[name=confirm]").check();
  await p.save("Save target");
  await expect(page.locator(".ss-wrap")).toContainText("No matching levels");
});
