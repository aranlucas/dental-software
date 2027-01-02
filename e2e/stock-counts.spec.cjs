"use strict";
const { test, expect } = require("./practice.cjs");
const acknowledge = (p) => p.modal.locator('[name="confirm"]').check();
const row = (p, lot) => p.modal.locator(`[name=lot_${lot.lot_id}]`);
async function setup(p, page) {
  const supplier = await p.api("supplies/suppliers", { name: "Sample supplies", active: true });
  const item = await p.api("supplies/items", {
    name: "Practice masks",
    sku: "MASK",
    barcode: "008700",
    supplier_id: supplier.id,
    category: "PPE",
    unit: "box",
    unit_cents: 800,
    track_expiry: true,
    active: true,
    location: "Blue cupboard",
    target: 50,
    reorder: 10,
  });
  const open = (quantity, batch) =>
    p.api("supplies/opening", {
      request_id: `open-blue-cupboard-${batch}`,
      item_id: item.id,
      location: "Blue cupboard",
      unit_cents: 750,
      quantity,
      batch,
      expiry: "2099-04-28",
      note: "Opening",
    });
  const a = await open(37, "LAP"),
    b = await open(29, "CAP");
  await page.evaluate(() => load());
  await p.click("Supplies");
  await p.click("Physical counts");
  return { a, b, item };
}
async function plan(p, repeat = 0) {
  await p.click("Schedule count");
  await p.modal.getByLabel("Supply category").selectOption("PPE");
  await p.fill("Repeat after posting (days)", String(repeat));
  await p.fill("Count instructions", "Check the label on each box");
  await acknowledge(p);
  await p.save("Schedule count");
  await p.click("Start count");
  await acknowledge(p);
  await p.save("Start count");
}
async function submit(p) {
  await p.modal.getByLabel("Save as").selectOption("submit");
  await p.fill("Counter notes", "Rechecked on shelf");
  await acknowledge(p);
  await p.save("Submit for review");
}
test("scan matching batches on a blind count, resume partial entries and post only the reviewed differences", async ({
  page,
  practice: p,
}) => {
  const { a, b } = await setup(p, page);
  await plan(p, 28);
  await p.click("Print worksheet");
  const paper = page.locator("#work-paper");
  await expect(paper).toContainText("LAP");
  await expect(paper).toContainText("CAP");
  await expect(paper).not.toContainText("37");
  await expect(paper).not.toContainText("29");
  await expect(paper).not.toContainText("Alex Rivera");
  await p.click("Close preview");
  await p.click("Enter counts");
  const barcode = p.modal.getByLabel("Scan barcode, SKU or batch");
  await barcode.fill("008700");
  await barcode.press("Enter");
  await expect(p.modal.locator("#sc-picked")).toContainText("2 matching lots");
  await expect(row(p, a)).toBeFocused();
  await expect(row(p, a)).toHaveValue("");
  await row(p, a).fill("35");
  await row(p, a).press("Enter");
  await expect(barcode).toBeFocused();
  await barcode.fill("MASK");
  await barcode.press("Enter");
  await expect(row(p, b)).toBeFocused();
  await expect(p.modal).toContainText("1 of 2 counted");
  await p.shot("stock-count");
  await acknowledge(p);
  await p.save("Save progress");
  const before = await p.api("state");
  expect(before.supply_lots.map((l) => l.quantity)).toEqual([37, 29]);
  await p.click("Enter counts");
  await expect(row(p, a)).toHaveValue("35");
  await barcode.fill("CAP");
  await barcode.press("Enter");
  await expect(row(p, b)).toBeFocused();
  await row(p, b).fill("29");
  await submit(p);
  await p.click("Review differences");
  await expect(p.modal).toContainText("Rechecked on shelf");
  await expect(p.modal).toContainText("-$15.00");
  await expect(p.modal).toContainText("1 lot balance will change");
  await p.shot("stock-count-review");
  await p.fill("Review note", "One box was misplaced, one discarded");
  await acknowledge(p);
  await p.save("Post count");
  await expect(page.locator(".sc-wrap")).toContainText("Planned");
  await page.getByLabel("Count status").selectOption("posted");
  await p.click("Filter counts");
  await p.click("Count history");
  await expect(paper).toContainText("Stock movements");
  await expect(paper).toContainText("Rechecked on shelf");
  await p.click("Close preview");
  const [file] = await Promise.all([page.waitForEvent("download"), p.click("Export counts")]);
  expect(require("node:fs").readFileSync(await file.path(), "utf8")).toContain("-1500");
  const after = await p.api("state");
  expect(after.supply_lots.map((l) => l.quantity)).toEqual([35, 29]);
  expect(after.supply_moves.at(-1)).toMatchObject({
    kind: "count",
    change: -2,
    count_id: after.supply_counts[0].id,
  });
  expect(after.supply_counts[1].previous_id).toBe(after.supply_counts[0].id);
  expect(after.ledger).toEqual([]);
  await p.click("Movement log");
  await p.click("Count #" + after.supply_counts[0].id);
  await expect(page.locator(".sc-wrap tbody")).toContainText("Posted");
});
test("a clinician using a supply during approval prevents stale adjustments, preserves the first count and allows a fresh round on a phone", async ({
  page,
  practice: p,
}) => {
  const { a, b } = await setup(p, page);
  await plan(p);
  await page.setViewportSize({ width: 390, height: 810 });
  await p.click("Enter counts");
  await row(p, a).fill("37");
  await row(p, b).fill("24");
  await p.shot("stock-count-phone");
  expect(await p.modal.evaluate((el) => el.scrollWidth - el.clientWidth)).toBeLessThanOrEqual(1);
  await submit(p);
  await p.click("Review differences");
  await p.fill("Review note", "Spot checked");
  await acknowledge(p);
  await p.api("supplies/use", {
    lot_id: a.lot_id,
    revision: 1,
    quantity: 2,
    request_id: "during-review-issue-stock",
    note: "Late issue",
  });
  await p.click("Post count");
  await expect(page.locator("#form-error")).toContainText("Stock changed");
  await expect(p.modal.getByLabel("Review note")).toHaveValue("Spot checked");
  await p.click("Cancel");
  await p.click("Start recount");
  await p.fill("Reason", "Two boxes used during count");
  await acknowledge(p);
  await p.save("Start recount");
  await expect(page.locator(".sc-wrap tbody")).toContainText("Round 2");
  await p.click("Enter counts");
  await expect(row(p, b)).toHaveValue("");
  await row(p, b).fill("29");
  await row(p, a).fill("35");
  await submit(p);
  await p.click("Review differences");
  await expect(p.modal).toContainText("$0.00");
  await p.fill("Review note", "Both match");
  await acknowledge(p);
  await p.save("Post count");
  const st = await p.api("state");
  expect(st.supply_counts[0]).toMatchObject({ status: "posted", changes: 0, round: 2 });
  expect(st.supply_count_steps.filter((s) => s.comparison)).toHaveLength(2);
  expect(st.supply_moves).toHaveLength(3);
});
test("an unlisted batch gets no count, an incomplete sheet remains editable and cancellation stops recurrence", async ({
  practice: p,
  page,
}) => {
  const { a } = await setup(p, page);
  await plan(p, 7);
  await p.click("Enter counts");
  const barcode = p.modal.getByLabel("Scan barcode, SKU or batch");
  await barcode.fill("X123");
  await barcode.press("Enter");
  await expect(p.modal).toContainText("No match on this count sheet");
  await row(p, a).fill("0");
  await p.modal.getByLabel("Save as").selectOption("submit");
  await p.fill("Counter notes", "New lot not on sheet");
  await acknowledge(p);
  await p.click("Submit for review");
  await expect(page.locator("#form-error")).toContainText("every physical quantity");
  await expect(row(p, a)).toHaveValue("0");
  await p.click("Cancel");
  await p.click("Cancel count");
  await p.fill("Reason", "Move to different shelf");
  await acknowledge(p);
  await p.save("Cancel count");
  const st = await p.api("state");
  expect(st.supply_counts).toHaveLength(1);
  expect(st.supply_counts[0].status).toBe("cancelled");
  expect(st.supply_lots[0].quantity).toBe(37);
});
