"use strict";
const { test, expect } = require("./practice.cjs");
async function start(p) {
  await p.click("Chart");
  await p.click("Periodontal");
  await p.click("New exam");
  await p.fill("Provider", "Fictional perio");
  await p.modal.getByLabel(/enter gingival margins/).check();
  await p.save("Start chart");
}
test("chart junction and site grades, compare with a correction, retain the final and export both", async ({
  page,
  practice: p,
}) => {
  const cell = (s) => p.button("Tooth " + s);
  await start(p);
  await cell("1 DB Depth").click();
  await page.keyboard.press("4");
  await p.click("Tooth 16");
  await cell("16 DB MGJ").click();
  await page.keyboard.press("0");
  await expect(cell("17 DB MGJ")).toBeFocused();
  await p.click("20");
  await expect(cell("17 DB MGJ")).toHaveText("20");
  await cell("17 L MGJ").click();
  await page.keyboard.press("3");
  await cell("17 L Site grade").click();
  await page.keyboard.press("4");
  await expect(page.locator("#notice")).toContainText("outside");
  await expect(cell("17 L Site grade")).toHaveText("·");
  await p.click("2");
  await expect(cell("17 L Site grade")).toHaveText("2");
  await p.click("Tooth 17");
  await p.click("Tooth status");
  await p.modal.getByRole("combobox", { name: "Furcation", exact: true }).selectOption("1");
  await p.button("Apply to draft", p.modal).click();
  await expect(page.locator(".pd-read")).toContainText("Furcation 1");
  await cell("17 L Site grade").click();
  await page.evaluate(() => document.querySelector(".pd-read").scrollIntoView({ block: "start" }));
  await p.shot("perio-site-grade");
  await p.click("Save draft");
  await expect(page.locator("#notice")).toContainText("Draft saved");
  await p.click("Finalize exam");
  await p.modal.getByLabel(/partial exam/).check();
  await p.modal.getByLabel(/Finalize as/).check();
  await p.save("Finalize and lock");
  const original = (await p.api("state")).perio_exams[0];
  const t = original.teeth.find((t) => t.tooth === "17");
  expect(t.furcation).toBe(1);
  expect(t.sites.find((x) => x.site === "L")).toMatchObject({ mgj_mm: 3, furcation_grade: 2 });
  await p.click("Exams");
  await p.click("Correct");
  await p.fill("Correction reason", "Correct two measurements");
  await p.modal.getByRole("checkbox").check();
  await p.save("Create correction");
  await p.click("Tooth 17");
  await cell("17 L MGJ").click();
  await page.keyboard.press("5");
  await cell("17 L Site grade").click();
  await page.keyboard.press("0");
  await page.locator("#pd-filter").selectOption("differences");
  await page.locator("#pd-metric").selectOption("mgj_mm");
  const table = page.locator(".pd-changes");
  await expect(table.locator("tbody tr")).toHaveCount(1);
  await expect(table).toContainText("3→5");
  await expect(table).toContainText("2→0");
  await p.click("Graphic chart");
  await expect(page.locator(".pg-scale")).toContainText("Mucogingival junction");
  await page.locator('[data-pg-site="17:L"]').click();
  await p.click("Show readings");
  await expect(page.locator("#pg-readings tbody tr").last().locator("td").last()).toHaveText("+2");
  await p.click("Go to chart site");
  await expect(cell("17 L MGJ")).toBeFocused();
  await p.click("Print exam");
  await expect(page.locator("#work-paper")).toContainText("2→0");
  await p.click("Close preview");
  const [file] = await Promise.all([page.waitForEvent("download"), p.click("Export CSV")]);
  const csv = await require("node:fs/promises").readFile(await file.path(), "utf8");
  expect(csv).toContain("Site grade");
  expect(csv).toContain("MGJ");
  await p.click("Save draft");
  await expect(page.locator("#notice")).toContainText("Draft saved");
  const { perio_exams, ledger } = await p.api("state");
  expect(perio_exams[0]).toEqual(original);
  expect(
    perio_exams[1].teeth.find((t) => t.tooth === "17").sites.find((s) => s.site === "L"),
  ).toMatchObject({ mgj_mm: 5, furcation_grade: 0 });
  expect(ledger).toEqual([]);
});
test("upper lingual entry skips MGJ and reviewed commands preserve site grade zero on the phone", async ({
  page,
  practice: p,
}) => {
  await start(p);
  await page.setViewportSize({ width: 390, height: 844 });
  await p.click("Tooth 1 DL Calculus");
  await expect(p.button("MGJ")).toBeDisabled();
  await expect(p.button("Tooth 1 DL MGJ")).toHaveCount(0);
  await page.keyboard.press("ArrowDown");
  await expect(p.button("Tooth 1 DL Site grade")).toBeFocused();
  await page.keyboard.press("ArrowUp");
  await expect(p.button("Tooth 1 DL Calculus")).toBeFocused();
  await p.click("Voice & commands");
  const field = p.modal.getByLabel("Chart command");
  for (const cmd of ["Tooth 16 DB", "Junction four zero", "Site grade zero", "Furcation 2"]) {
    await field.fill(cmd);
    await field.press("Enter");
  }
  await p.modal.getByLabel(/checked every proposed/).check();
  await p.button("Apply readings to draft", p.modal).click();
  await expect(p.button("Tooth 17 DB MGJ")).toHaveText("0");
  await expect(p.button("Tooth 17 B Site grade")).toHaveText("0");
  await expect(page.locator(".pd-read")).toContainText("Furcation 2");
  await page.locator(".pd-read").evaluate((el) => el.scrollIntoView({ block: "start" }));
  await p.shot("perio-site-phone");
  expect(
    await page
      .locator(".pd-controls button")
      .evaluateAll((list) =>
        list
          .filter((b) => b.scrollWidth > b.clientWidth + 1 || b.scrollHeight > b.clientHeight + 1)
          .map((b) => b.textContent),
      ),
  ).toEqual([]);
  await p.click("Undo");
  await p.click("Tooth 16");
  await expect(p.button("Tooth 16 DB MGJ")).toHaveText("·");
  await p.click("Redo");
  await p.click("Tooth 16");
  await expect(p.button("Tooth 16 DB MGJ")).toHaveText("4");
});
