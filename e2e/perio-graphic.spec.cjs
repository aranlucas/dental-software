"use strict";
const { test, expect } = require("./practice.cjs"),
  M = require("../static/perio-model.js");
async function seed(p, page, times = 3) {
  const out = [];
  for (let i = 0; i < times; i++) {
    const date = await page.evaluate((i) => dayOffset(localDate(), -30 * i), times - i - 1);
    const teeth = M.numbers.map((n, k) => {
      const t = M.empty(n);
      if (i === times - 1 && (n === "3" || n === "15")) {
        t.sites = [];
        if (n === "3") t.missing = true;
        else t.skip_reason = "Fictional reason for omission";
        return t;
      }
      if (n === "5") t.implant = true;
      t.mobility = k % 3;
      for (const [j, x] of t.sites.entries()) {
        x.probing_depth_mm = ((i + k + 2 * j) % 5) + 1;
        x.gingival_margin_mm = ((k + i) % 4) - 2;
        x.plaque = (k + j) % 4 === 1;
        x.bleeding = (i + k + j) % 4 === 0;
        x.calculus = false;
        if (n === "9" && x.site === "B") x.probing_depth_mm = null;
      }
      return t;
    });
    const exam = await p.api("perio-exams/create", {
      patient_id: 1,
      exam_date: date,
      provider: "Dr. Example " + (i + 1),
      teeth,
      margin_convention: "coronal_positive",
    });
    out.push(
      i === times - 1
        ? exam
        : await p.api(`perio-exams/${exam.id}/finalize`, {
            revision: exam.revision,
            patient_id: 1,
          }),
    );
  }
  await page.evaluate(() => load());
  await p.click("Chart");
  await p.click("Periodontal");
  await p.click("Open draft");
  return out;
}
const picker = (page, k) => page.locator(`[data-pg-select="${k}"]`);
const site = (page, k) => page.locator(`[data-pg-site="${k}"]`);
test("compare all four surfaces across three exams and return from the selected site to an unsaved reading", async ({
  page,
  practice: p,
}) => {
  const [first, second, exam] = await seed(p, page);
  await p.click("Tooth 1");
  await p.click("Tooth 1 DB Depth");
  await page.keyboard.press("7");
  await p.click("Graphic chart");
  await expect(page.locator(".pg-face")).toHaveCount(4);
  await expect(page.locator("[data-pg-site]")).toHaveCount(192);
  await expect(picker(page, "third")).toBeDisabled();
  await picker(page, "previous").selectOption(String(second.id));
  await picker(page, "third").selectOption(String(first.id));
  await expect(page.locator(".pg-legend")).toContainText("Dr. Example 1");
  await expect(page.locator(".pg-legend")).toContainText("Dr. Example 2");
  await expect(page.locator(".pg-legend")).toContainText("Dr. Example 3");
  await expect(page.locator(".pg-face [data-shape=implant]")).toHaveCount(2);
  await p.click("Show readings");
  await expect(page.locator("#pg-readings")).toBeVisible();
  await site(page, "1:DB").click();
  await expect(page.locator("#pg-details")).toContainText("7 mm");
  await expect(page.locator(".pg-table tbody tr")).toHaveCount(3);
  await p.click("Hide readings");
  await expect(page.locator("#pg-readings")).toBeHidden();
  await page.evaluate(() => window.scrollTo(0, 0));
  await p.shot("perio-graphics");
  await page.locator(".pg-viewport").evaluate((el) => el.scrollIntoView({ block: "start" }));
  await page.evaluate(() => window.scrollBy(0, -75));
  await p.shot("perio-arch");
  await site(page, "1:DB").focus();
  await page.keyboard.press("ArrowRight");
  await expect(site(page, "1:B")).toHaveAttribute("aria-pressed", "true");
  await page.keyboard.press("ArrowDown");
  await expect(site(page, "1:L")).toHaveAttribute("aria-pressed", "true");
  await picker(page, "metric").selectOption("gingival_margin_mm");
  await picker(page, "flag").selectOption("plaque");
  await expect(page.locator("#pg-details")).toContainText("Gingival margin");
  await p.click("Print graphic");
  const paper = page.locator("#work-paper");
  await expect(paper.locator(".pg-sheet")).toHaveCount(2);
  await expect(paper.locator(".pg-face")).toHaveCount(4);
  await expect(paper).toContainText("Unsaved draft readings");
  await expect(paper).toContainText("Dr. Example 1");
  await expect(paper).toContainText("Plaque");
  await p.shot("perio-graphic-print");
  const pdf = await page.pdf({
    format: "Letter",
    printBackground: true,
    margin: { top: "0.35in", bottom: "0.35in", left: "0.35in", right: "0.35in" },
  });
  expect(pdf.toString("latin1").match(/\/Type\s*\/Page\b/g)).toHaveLength(2);
  await p.click("Close preview");
  const [file] = await Promise.all([page.waitForEvent("download"), p.click("Export readings")]);
  expect(file.suggestedFilename()).toContain("unsaved.csv");
  const csv = await require("node:fs/promises").readFile(await file.path(), "utf8");
  for (const e of [first, second, exam]) expect(csv).toContain(e.provider);
  await p.click("Go to chart site");
  await expect(p.button("Tooth 1 L Margin")).toHaveAttribute("aria-pressed", "true");
  await expect(p.button("Tooth 1 DB Depth")).toHaveText("7");
  const state = await p.api("state");
  expect(state.perio_exams).toEqual([first, second, exam]);
  expect(state.ledger).toEqual([]);
});
test("inspect omissions and isolate surfaces on a phone, then switch patients without carrying the graphic", async ({
  page,
  practice: p,
}) => {
  const [first] = await seed(p, page, 2);
  await p.click("Graphic chart");
  await picker(page, "previous").selectOption(String(first.id));
  await picker(page, "metric").selectOption("cal");
  await page.setViewportSize({ width: 390, height: 844 });
  await picker(page, "view").selectOption("ub");
  await expect(page.locator(".pg-face")).toHaveCount(1);
  await p.click("Show readings");
  await site(page, "3:MB").click();
  await expect(page.locator("#pg-details")).toContainText("Missing");
  await expect(page.locator("#pg-details")).toContainText("unrecorded");
  await site(page, "15:B").click();
  await expect(page.locator("#pg-details")).toContainText("Fictional reason for omission");
  await p.click("Previous site");
  await expect(site(page, "15:MB")).toHaveAttribute("aria-pressed", "true");
  await p.shot("perio-graphic-phone");
  await p.click("Print graphic");
  await expect(page.locator("#work-paper .pg-face")).toHaveCount(1);
  await expect(page.locator("#work-paper .pg-sheet")).toContainText("Upper · Buccal");
  await p.click("Close preview");
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth + 1)).toBe(
    true,
  );
  await page.setViewportSize({ width: 1280, height: 744 });
  await page.locator("#patient-select").selectOption("4");
  await expect(page.locator(".pg-face")).toHaveCount(0);
  await expect(page.locator("#content")).not.toContainText("Fictional reason for omission");
});
