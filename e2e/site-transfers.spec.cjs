"use strict";
const { test, expect } = require("./practice.cjs");
async function setup(p, page) {
  const add = async (code, target) => {
    const site = await p.api("office/sites", { name: "Sample " + code, code, active: true });
    const shelf = await p.api("supplies/sites/assign", {
      location: code + " Bin",
      site_id: site.id,
      site_revision: 1,
      confirm: true,
      request_id: `setup-transfer-shelf-${code}`,
      reason: "Open location",
    });
    await p.api("supplies/sites/target", {
      site_id: site.id,
      item_id: item.id,
      item_revision: item.revision,
      site_revision: 1,
      minimum: 4,
      target,
      request_id: `minimum-transfer-${code}`,
      confirm: true,
      reason: "Friday restock",
    });
    return { site, shelf };
  };
  const supplier = await p.api("supplies/suppliers", {
    name: "Sample protective gear",
    active: true,
  });
  const item = await p.api("supplies/items", {
    name: "Demo masks",
    sku: "M-101",
    unit: "box",
    unit_cents: 1400,
    reorder: 10,
    target: 15,
    category: "PPE",
    supplier_id: supplier.id,
    location: "EAST Bin",
    track_expiry: true,
    active: true,
  });
  const east = await add("EAST", 9),
    west = await add("WEST", 7);
  const initial = await p.api("supplies/opening", {
    quantity: 15,
    batch: "LOT-815",
    expiry: "2099-05-01",
    unit_cents: 1300,
    item_id: item.id,
    request_id: "opening-of-office-stock",
    location: "EAST Bin",
    note: "Count",
  });
  await page.evaluate(() => load());
  await p.click("Supplies");
  await p.click("Office stock");
  return { east, west, initial };
}
async function request(p, page) {
  await p.click("Request from another office (6 spare)");
  await expect(p.modal.getByLabel("Units requested")).toHaveValue("6");
  await expect(p.modal.getByLabel("Receiving shelf")).toContainText("WEST Bin");
  await p.fill("Reason for transfer", "Use extras at West");
  await p.modal.locator("[name=confirm]").check();
  await p.save("Save transfer request");
  await expect(page.locator(".tx-wrap tbody")).toContainText("Requested");
}
async function post(p, title, submit, amount, label = "Units received") {
  await p.click(title);
  if (title === "Approve and dispatch") await p.fill("Dispatch reference", "Office bag 7");
  if (amount) await p.fill(label, String(amount));
  await p.fill("Transfer note", "Counted with courier");
  await p.modal.locator("[name=confirm]").check();
  await p.save(submit);
}
test("request from office surplus, dispatch, print the handoff, reconcile partial counts and trace the original lot", async ({
  practice: p,
  page,
}) => {
  await setup(p, page);
  await request(p, page);
  await post(p, "Approve and dispatch", "Confirm dispatch");
  await expect(page.locator(".tx-wrap tbody")).toContainText("6 in transit");
  await p.shot("transfer-outbound");
  await p.click("Office levels");
  await expect(page.locator(".ss-wrap tbody").first()).toContainText("6 in transit");
  await expect(page.locator(".ss-wrap tbody").first()).toContainText("Order 1");
  await p.click("Inventory");
  await expect(page.locator("#content")).toContainText("6 in transit");
  await expect(page.locator("#content")).not.toContainText("Order 6");
  await p.click("Office transfers");
  await p.click("Transfer details");
  const paper = page.locator("#work-paper");
  await expect(paper).toContainText("LOT-815");
  await expect(paper).toContainText("Office bag 7");
  await expect(paper).toContainText("Units packed");
  await expect(paper).not.toContainText("Alex Rivera");
  await p.click("Close preview");
  await post(p, "Receive units", "Confirm receipt", 3);
  await expect(page.locator(".tx-wrap tbody")).toContainText("3 in transit");
  await post(p, "Return to source", "Confirm return", 2, "Units returned");
  await post(p, "Record loss", "Confirm loss", 1, "Units lost");
  await expect(page.locator(".tx-wrap")).toContainText("No matching transfers");
  await page.getByLabel("Shipment status").selectOption("closed");
  await p.click("Filter transfers");
  await expect(page.locator(".tx-wrap tbody")).toContainText("3 received · 2 returned · 1 lost");
  await p.click("Transfer details");
  await expect(paper).toContainText("Record loss");
  await p.click("Close preview");
  const [download] = await Promise.all([
    page.waitForEvent("download"),
    p.click("Export transfers"),
  ]);
  const lines = require("node:fs").readFileSync(await download.path(), "utf8");
  expect(lines).toContain("Office bag 7");
  expect(lines).not.toContain("Counted with courier");
  await p.click("Trace lot");
  await expect(paper).toContainText("WEST Bin");
  await expect(paper).toContainText("EAST Bin");
  await p.click("Close preview");
  const s = await p.api("state");
  expect(s.supply_lots.map((r) => r.quantity)).toEqual([9, 3, 2]);
  expect(s.ledger).toEqual([]);
});
test("receive held stock on a phone after a concurrent quarantine makes the first review stale", async ({
  page,
  practice: p,
}) => {
  const { initial } = await setup(p, page);
  await request(p, page);
  await post(p, "Approve and dispatch", "Confirm dispatch");
  await page.setViewportSize({ width: 390, height: 840 });
  await page.locator(".tx-wrap tbody").scrollIntoViewIfNeeded();
  await p.shot("transfer-phone");
  expect(
    await page.evaluate(() => document.documentElement.scrollWidth - innerWidth),
  ).toBeLessThanOrEqual(1);
  await p.click("Receive units");
  await p.fill("Transfer note", "Checked the seals");
  await p.modal.locator("[name=confirm]").check();
  await p.api("supplies/holds", {
    lot_id: initial.lot_id,
    held: true,
    reason: "Review batch",
    request_id: "office-transfer-alert",
  });
  await p.click("Confirm receipt");
  await expect(page.locator("#form-error")).toContainText("hold or expiration changed");
  await expect(p.modal.getByLabel("Transfer note")).toHaveValue("Checked the seals");
  await p.click("Cancel");
  await p.click("Refresh");
  await expect(page.locator(".tx-wrap tbody")).toContainText("Held or expired");
  await p.click("Receive units");
  await p.fill("Transfer note", "Marked the shelf");
  await p.modal
    .getByLabel("This batch is held or expired. I will keep it unavailable for use.")
    .check();
  await p.save("Confirm receipt");
  await p.click("Office levels");
  const row = page.locator(".ss-wrap tbody tr").filter({ hasText: "Sample WEST" }).first();
  await expect(row).toContainText("6 unavailable");
  await expect(row).toContainText("Order 7");
  const s = await p.api("state");
  expect(s.supply_transfers[0].status).toBe("received");
  expect(s.supply_transfer_actions[1].unavailable).toBeTruthy();
});
test("review a request in the daily queue and decline it without changing the lot", async ({
  page,
  practice: p,
}) => {
  await setup(p, page);
  await request(p, page);
  await p.click("Inbox");
  await p.click("Daily work");
  await page.locator('#wd-counters [data-work="wd-when:all"]').click();
  await page.locator("select[name=source]").selectOption("transfers");
  await expect(page.locator("#content")).toContainText("Requested · Demo masks");
  await page.locator('[data-work^="tx-open:"]').click();
  await expect(page.locator(".tx-wrap tbody")).toContainText("LOT-815");
  await post(p, "Decline", "Confirm decline");
  const s = await p.api("state");
  expect(s.supply_transfers[0].status).toBe("declined");
  expect(s.supply_moves).toHaveLength(1);
});
