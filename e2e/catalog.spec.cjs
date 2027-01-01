const { test, expect } = require("./practice.cjs");
const choose = (page, name, option) =>
  page.getByRole("combobox", { name, exact: true }).selectOption(option);
test("import a catalog, inspect an exact price, revise selected codes and retain history", async ({
  page,
  practice,
}) => {
  const { click, fill, shot, modal, api, save } = practice;
  await api("insurance/fee-schedules", {
    name: "Example fees",
    purpose: "billed",
    is_global: true,
    reason: "Example file",
    fees: [{ code: "TEST-EXAM", cents: 0, effective_from: "2025-01-01", effective_through: "" }],
  });
  await page.evaluate(() => load());
  await click("Manage");
  await click("Browse procedure codes");
  await click("Import codes");
  const base =
    "Procedure code,Practice label,Category,Timing,Hygiene,Medical mapping,Other\nTEST-EXAM,Practice exam,Example,XXX,no,MAP-7,ignored\nTEST-IMG,Sample image,Example,//X/,no,,private\nTEST-CLN,Cleaning,Hygiene,XX,yes,,unused";
  await page
    .locator("#pc-file")
    .setInputFiles({ name: "codes.csv", mimeType: "text/csv", buffer: Buffer.from(base) });
  await click("Map columns");
  await choose(page, "Practice label", "description");
  await fill("Reason for changes", "Practice code list");
  await click("Preview codes");
  await expect(page.locator("#pc-changes")).toContainText("MAP-7");
  expect((await api("state")).procedure_catalog_versions).toHaveLength(0);
  await click("Publish codes");
  await modal.getByRole("checkbox").check();
  await save("Confirm publication");
  await expect(page.locator("#pc-directory")).toContainText("Practice exam");
  const initial = (await api("state")).procedure_catalog_versions;
  expect(initial).toHaveLength(3);
  expect(JSON.stringify(initial)).not.toContain("ignored");
  await click("Compare prices");
  await modal.getByLabel("Service day", { exact: true }).fill("2026-04-01");
  await modal.getByRole("button", { name: "Show prices", exact: true }).click();
  await expect(page.locator("#pc-directory")).toContainText("$0.00");
  await shot("catalog-prices");
  await fill("Find codes", "map-7");
  await expect(page.locator("#pc-directory tbody tr")).toHaveCount(1);
  await page.getByRole("checkbox", { name: "Select TEST-EXAM", exact: true }).check();
  await fill("Find codes", "TEST-IMG");
  await click("Select matches");
  await click("Show selected");
  await expect(page.locator("#pc-directory tbody tr")).toHaveCount(2);
  const dl = page.waitForEvent("download");
  await click("Export matches");
  expect((await dl).suggestedFilename()).toBe("enamel-procedure-codes.csv");
  await click("Edit selection");
  await choose(page, "Status", "deactivate");
  await page.getByRole("checkbox", { name: "Set category" }).check();
  await fill("Category", "Earlier codes");
  await fill("Reason for changes", "Replaced materials");
  await click("Preview codes");
  await expect(page.locator("#pc-changes")).toContainText("Earlier codes");
  await shot("catalog-bulk");
  await click("Publish codes");
  await expect(modal.getByRole("checkbox")).toHaveCount(2);
  await modal.getByRole("checkbox").first().check();
  await modal.getByRole("checkbox").last().check();
  await save("Confirm publication");
  const saved = (await api("state")).procedure_catalog_versions;
  expect(saved).toHaveLength(5);
  expect(saved.slice(0, 3)).toEqual(initial);
  expect(saved.filter((v) => v.revision === 2 && v.active === false)).toHaveLength(2);
  await fill("Find codes", "TEST-EXAM");
  await click("History");
  await expect(page.locator("#work-paper")).toContainText("Replaced materials");
  await expect(page.locator("#work-paper")).toContainText("Practice code list");
  await click("Close preview");
  await page.setViewportSize({ width: 390, height: 844 });
  await shot("catalog-mobile");
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
  await click("Print list");
  await expect(page.locator("#work-paper")).toContainText("Earlier codes");
  await expect(page.locator("#work-paper")).not.toContainText("TEST-IMG");
  await click("Close preview");
});
