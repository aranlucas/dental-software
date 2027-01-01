const { test, expect } = require("./practice.cjs");
const fs = require("node:fs/promises");
const combo = (p, name) => p.getByRole("combobox", { name, exact: true });
test("map fee columns, publish, revise a price period and compare with the previous version", async ({
  page,
  practice,
}) => {
  const { click, fill, save, shot, modal, api } = practice;
  await click("Manage");
  await click("Fee tools");
  await click("Import fees");
  await page.locator("#ft-file").setInputFiles({
    name: "demo.csv",
    mimeType: "text/csv",
    buffer: Buffer.from(
      "Code,Plan price,Note\nDEMO-EXAM,85.00,not needed\nDEMO-IMG,0,private column\nDEMO-UNPRICED,,skip me\n-TEST,30.00,test",
    ),
  });
  await click("Map columns");
  await combo(page, "Plan price").selectOption("dollars");
  await page.getByRole("checkbox", { name: "Skip blank prices" }).check();
  await fill("Default start date", "2026-01-01");
  await fill("Schedule name", "Example standard");
  await fill("Source or reason", "Published price list");
  await shot("fee-map");
  await click("Review prices");
  await expect(page.locator("#ft-prices")).toContainText("$85.00");
  await expect(page.locator("#ft-prices")).toContainText("$0.00");
  await expect(page.locator("#content")).toContainText("Skipped 1 row");
  expect((await api("state")).fee_schedule_versions).toHaveLength(0);
  await click("Publish revision");
  await modal.getByRole("checkbox").check();
  await save("Publish prices");
  const [original] = (await api("state")).fee_schedule_versions;
  expect(original.fees).toHaveLength(3);
  expect(JSON.stringify(original)).not.toContain("private column");
  await click("Copy / adjust");
  await combo(page, "Publish to").selectOption(String(original.id));
  await combo(page, "Price periods").selectOption("dated");
  await fill("Use fees on", "2026-03-02");
  await fill("New prices from", "2027-02-01");
  await fill("Through (optional)", "2027-03-31");
  await fill("Limit to codes (optional)", "DEMO-EXAM");
  await fill("Percent change", "3.50");
  await fill("Source or reason", "Temporary change");
  await click("Review prices");
  await expect(page.locator("#ft-prices")).toContainText("$87.98");
  await expect(page.locator("#ft-prices")).toContainText("Increased");
  await combo(page, "Changes").selectOption("All");
  await expect(page.locator("#ft-prices")).toContainText("2027-04-01");
  await shot("fee-review");
  await click("Publish revision");
  await modal.getByRole("checkbox").check();
  await save("Publish prices");
  const s = await api("state");
  expect(s.fee_schedule_versions).toHaveLength(2);
  expect(s.fee_schedule_versions[0]).toEqual(original);
  expect(s.fee_schedule_assignments).toHaveLength(0);
  expect(s.billed_fee_assignments).toHaveLength(0);
  expect(s.ledger).toHaveLength(0);
  expect(s.procedures.every((p) => p.fee_cents === 8500)).toBe(true);
  await click("Compare versions");
  await fill("Service day (optional)", "2027-03-15");
  await click("Compare");
  await expect(page.locator("#ft-prices")).toContainText("+$2.98");
  await fill("Search code or scope", "DEMO-EXAM");
  await click("Print prices");
  await expect(page.locator("#work-paper")).toContainText("$87.98");
  await expect(page.locator("#work-paper")).not.toContainText("DEMO-IMG");
  await click("Close preview");
  const dl = page.waitForEvent("download");
  await click("Export version");
  const contents = await fs.readFile(await (await dl).path(), "utf8");
  expect(contents).toContain("87.98");
  expect(contents).toContain("'-TEST");
  const parsed = await page.evaluate((text) => migrationModel.parse(text, 2000), contents);
  expect(parsed.lines.some((r) => r[0] === "-TEST")).toBe(true);
  await page.setViewportSize({ width: 390, height: 844 });
  await shot("fee-mobile");
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
  await click("All schedules");
  await click("Manage assignments");
  await expect(page.locator("#content")).toContainText("Plan assignments pin a version");
});
