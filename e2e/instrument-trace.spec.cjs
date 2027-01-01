"use strict";
const { test, expect } = require("./practice.cjs");
const { sheetData } = require("./instrument-fixture.cjs");
const setup = async (page, p) => {
  const fixture = await sheetData(p, page);
  await p.api("appointments/2/attendance", { action: "arrive", revision: 0 });
  const used_at = await page.evaluate(() => window.enamelInstruments.dateTime());
  const query = { patient_id: 1, appointment_id: 2, used_at, codes: ["EXAM-42"] };
  const { digest } = await p.api("instruments/preview", query);
  await p.api("instruments/use", {
    query,
    digest,
    request_id: "hold-fixture-first",
    confirm: true,
    note: "Should stay private",
    reassign: false,
  });
  const h = await fixture.decide("held", fixture.release.id);
  await page.evaluate(() => load());
  return { ...fixture, hold: h };
};
const log = async (p, outcome) => {
  await p.modal.getByLabel("Review outcome").selectOption(outcome);
  if (outcome === "withdrawn") await p.modal.locator("[name=permanent]").check();
  await p.fill("Private review note", "Private follow-up");
  await p.modal.locator("[name=confirm]").check();
  await p.save("Save review");
};
test("follow a held load from the daily huddle, log patient follow-up, close and check filtered print and CSV", async ({
  page,
  practice: p,
}) => {
  const { button, click, shot, modal, fill, save } = p;
  const { hold, decide } = await setup(page, p);
  await click("Daily huddle");
  await expect(page.locator("#content")).toContainText("Pack review due");
  await button("Chart", page.locator("tr").filter({ hasText: "Pack review due" })).click();
  await click("Instrument packs");
  await click("Trace packs");
  const trace = page.locator(".it-trace");
  await expect(trace).toContainText("3 to review");
  await expect(button("Sign off")).toHaveCount(0);
  await button("Review", trace.locator("tr").filter({ hasText: "EXAM-42" })).click();
  await expect(modal).toContainText("Alex Rivera");
  await log(p, "callback");
  await click("All packs");
  await click("My follow-ups");
  await expect(trace).toContainText("Callback planned");
  await expect(trace).not.toContainText("SCAN-ME-04");
  await shot("instrument-trace");
  await click("Print trace");
  const paper = page.locator("#work-paper");
  await expect(paper).toContainText("Alex Rivera");
  await expect(paper).not.toContainText(/SCAN-ME-04|Private follow-up|Should stay private/);
  await click("Close preview");
  const file = page.waitForEvent("download");
  await click("Export register");
  const download = await file;
  const csv = require("node:fs").readFileSync(await download.path(), "utf8");
  expect(csv).toContain("EXAM-42");
  expect(csv).not.toMatch(/Private follow-up|SCAN-ME-04|Rivera/);
  await click("View load");
  await click("Review unused packs");
  await expect(modal.locator("[name=trace_pack]:checked")).toHaveCount(2);
  await log(p, "withdrawn");
  await expect(trace).toContainText("1 to review");
  await click("Review");
  await log(p, "resolved");
  await click("Sign off");
  await fill("Sign-off note", "All checked");
  await modal.locator("[name=confirm]").check();
  await save("Confirm sign-off");
  await expect(trace).toContainText("Signed off");
  await shot("instrument-trace-detail");
  await page.setViewportSize({ width: 375, height: 820 });
  await shot("instrument-trace-phone");
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(375);
  await decide("released", hold.id);
  await page.evaluate(() => load());
  await click("Load record");
  await expect(button("Prepare labels")).toHaveCount(0);
});
test("find by chart and code and prevent disposition or printing from stale data", async ({
  page,
  practice: p,
}) => {
  const { button, click, fill, api } = p;
  const { hold, decide } = await setup(page, p);
  await click("Supplies");
  await click("Pack trace");
  await fill("Pack, load, visit or patient", "alex rivera");
  await click("Find packs");
  await expect(button("Review")).toHaveCount(1);
  await fill("Pack, load, visit or patient", "scan-me-04");
  await click("Find packs");
  await expect(page.locator(".it-trace")).not.toContainText("Alex Rivera");
  await click("Review");
  const t = (await api("instruments/trace")).loads[0];
  await api("instruments/trace/review", {
    load_id: t.load_id,
    decision_id: t.decision_id,
    last_id: t.last_id,
    digest: t.digest,
    codes: ["SCAN-ME-04"],
    outcome: "located",
    note: "Second reviewer",
    confirm: true,
    request_id: "concurrent-review-packs",
  });
  await p.modal.getByLabel("Review outcome").selectOption("located");
  await fill("Private review note", "Other review");
  await p.modal.locator("[name=confirm]").check();
  await click("Save review");
  await expect(page.locator("#form-error")).toContainText("changed");
  await click("Cancel");
  await page.evaluate(() => load());
  await click("Print trace");
  await decide("failed", hold.id);
  await click("Print");
  await expect(page.locator("#notice")).toContainText("trace changed");
  await expect(page.locator("#work-paper")).not.toBeVisible();
});
