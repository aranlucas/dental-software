"use strict";
const { test, expect } = require("./practice.cjs");
const areas = ["ur", "ua", "ul", "lr", "la", "ll"];
async function choices(p, scores) {
  for (const [i, v] of scores.entries())
    if (v !== null) await p.modal.locator(`[data-sx-score="${areas[i]}"]`).selectOption(String(v));
}
async function record(p, method = "PSR") {
  await p.click("New " + method);
  await p.fill("Screening provider", "Dr. Fictional");
}
async function sign(p) {
  await p.modal.getByLabel(/I checked the patient, date/).check();
  await p.save("Sign screening");
}
const form = (scheme, day, request_id = "fictional-screening-today") => ({
  action: "screen",
  patient_id: 1,
  scheme,
  service_date: day,
  identity: { name: "Alex Rivera", dob: "1990-04-12" },
  provider: "Dr. Demo",
  latest_id: null,
  scores: areas.map((area, i) => ({ area, score: i % 4, star: false, bleeding: null })),
  notes: "Private fixture",
  confirm: true,
  request_id,
});
test("record PSR on the keyboard, correct an entry, review from daily work and retract the amendment", async ({
  page,
  practice: p,
}) => {
  const today = await page.evaluate(() => localDate());
  await p.click("Chart");
  await p.click("Screenings");
  await record(p);
  const first = p.modal.locator('[data-sx-score="ur"]');
  await first.focus();
  for (const key of ["0", "b", "b", "ArrowRight", "2", "*", "ArrowDown", "x"])
    await page.keyboard.press(key);
  await expect(p.modal.locator('[name="star_ua"]')).toBeChecked();
  await expect(p.modal.locator('[name="bleed_ur"]')).toHaveValue("no");
  await expect(p.modal.locator('[name="la"]')).toHaveValue("X");
  await choices(p, [null, null, 3, 2, null, 1]);
  await expect(p.modal.locator("#sx-count")).toHaveText("5 of 6 scored · Highest 3");
  await p.fill("Screening notes", "Private fictional observation");
  await p.fill("Follow-up plan", "Recheck with clinician");
  await p.fill("Next screening", today);
  await p.modal.locator('select[name="owner_id"]').selectOption("1");
  await p.shot("screening-entry");
  await sign(p);
  const saved = (await p.api("state")).sextant_screenings[0];
  expect(saved.scores[0].bleeding).toBe(false);
  expect(saved.scores[1].star).toBe(true);
  await expect(page.locator(".sx-record")).toContainText("2*");
  await expect(p.button("PSR")).toContainText("Due today");
  await p.click("Correct screening");
  await choices(p, [4]);
  await p.fill("Reason for this change", "Corrected transcription");
  await sign(p);
  const after = (await p.api("state")).sextant_screenings;
  expect(after[0]).toEqual(saved);
  expect(after[1].supersedes_id).toBe(saved.id);
  await expect(page.locator(".sx-record")).toContainText("Highest 4");
  await p.shot("screening-chart");
  await p.click("Print screening");
  const paper = page.locator("#work-paper");
  await expect(paper).toContainText("Corrected transcription");
  await expect(paper).toContainText("Bleeding no");
  await p.click("Close preview");
  const [file] = await Promise.all([page.waitForEvent("download"), p.click("Export screenings")]);
  const text = await require("node:fs/promises").readFile(await file.path(), "utf8");
  expect(text).toContain("Upper anterior");
  expect(text).toContain("Superseded");
  expect(text).toContain("Corrected transcription");
  await p.click("Inbox");
  await p.click("My work");
  const queue = page.locator("#wd-result");
  await page.locator("#wd-filters [name=source]").selectOption("screenings");
  await expect(queue).toContainText("PSR review");
  await expect(queue).not.toContainText("Private fictional");
  await p.button("Review", queue).click();
  await expect(page.locator(".sx-record")).toContainText("Corrected transcription");
  await p.click("Retract");
  await p.fill("Reason for this change", "Wrong screening date");
  await p.modal.getByLabel(/Retract this screening/).check();
  await p.save("Sign retraction");
  await expect(page.locator(".sx-record")).toContainText("Wrong screening date");
  await expect(p.button("PSR")).toContainText("No current screening");
  await expect(p.button("Correct screening")).toHaveCount(0);
  await p.click("Inbox");
  await p.click("My work");
  await expect(queue).not.toContainText("PSR review");
  const result = await p.api("state");
  expect(result.perio_exams).toEqual([]);
  expect(result.ledger).toEqual([]);
});
test("compare two wear screenings on a phone, keep exclusions separate, and clear selections when switching patients", async ({
  page,
  practice: p,
}) => {
  const before = await page.evaluate(() => dayOffset(localDate(), -14));
  const e = await p.api("screenings/sign", form("BEWE", before));
  await page.evaluate(() => load());
  await p.click("Chart");
  await p.click("Periodontal");
  await p.click("Screening history");
  await page.setViewportSize({ width: 390, height: 844 });
  await p.click("BEWE");
  await record(p, "BEWE");
  await expect(p.modal.getByRole("checkbox", { name: /marker/ })).toHaveCount(0);
  await choices(p, [3, 2, 1, null, 0, 2]);
  await expect(p.modal.locator("#sx-count")).toHaveText("5 of 6 scored · Total 8/15");
  await p.modal.getByLabel(/I checked the patient/).check();
  await p.button("Sign screening", p.modal).click();
  await expect(page.locator("#form-error")).toContainText("missing scores");
  await p.fill("Screening notes", "One area unrecorded");
  await expect(p.modal.getByLabel(/I checked the patient/)).not.toBeChecked();
  await p.modal.locator(".sx-grid").evaluate((el) => el.scrollIntoView({ block: "center" }));
  await p.shot("screening-phone-entry");
  await sign(p);
  await expect(page.locator("#sx-compare")).toHaveValue(String(e.id));
  await expect(page.locator(".sx-record")).toContainText("Prior 0");
  await expect(page.locator(".sx-record")).toContainText("Total 8/15");
  await expect(page.locator(".sx-entry")).toHaveCount(0);
  await page
    .locator(".sx-record .sx-grid")
    .evaluate((el) => el.scrollIntoView({ block: "center" }));
  await p.shot("screening-phone");
  await page.locator("#sx-compare").selectOption("0");
  await expect(page.locator(".sx-record")).not.toContainText("Prior 0");
  await p.click("BPE");
  await expect(page.locator("#content")).toContainText("No BPE recorded");
  await record(p, "BPE");
  await choices(p, [0, 1, 2, 3, 4, "X"]);
  await p.modal.locator(".sx-grid").evaluate((el) => el.scrollIntoView({ block: "center" }));
  await p.shot("screening-bpe-phone");
  await sign(p);
  await expect(p.button("BPE")).toContainText("No review date");
  await page.locator("#patient-select").selectOption("4");
  await expect(page.locator(".sx-record")).toHaveCount(0);
  await expect(page.locator("#content")).not.toContainText("One area unrecorded");
});
test("block competing screening saves and refuse to print an outdated signature", async ({
  page,
  practice: p,
}) => {
  const day = await page.evaluate(() => localDate());
  await p.click("Chart");
  await p.click("Screenings");
  await record(p);
  await choices(p, [1, 0, 0, 1, 2, 3]);
  const q = form("PSR", day);
  const r = await p.api("screenings/sign", q);
  await p.modal.getByLabel(/I checked the patient/).check();
  await p.button("Sign screening", p.modal).click();
  await expect(page.locator("#form-error")).toContainText("latest screening changed");
  await page.keyboard.press("Escape");
  await page.evaluate(() => load());
  await p.click("Print screening");
  const paper = page.locator("#work-paper");
  await expect(paper).toBeVisible();
  await p.api("screenings/sign", {
    ...q,
    latest_id: r.id,
    supersedes_id: r.id,
    notes: "Changed later",
    reason: "Correction",
    request_id: "concurrent-correction-psr",
  });
  await p.button("Print", paper).click();
  await expect(paper).toBeHidden();
  await expect(page.locator("#notice")).toContainText("changed");
});
test("link a final periodontal chart without deriving a screening score, and flag its later correction", async ({
  page,
  practice: p,
}) => {
  const day = await page.evaluate(() => localDate());
  const sites = ["MB", "B", "DB", "ML", "L", "DL"].map((site, i) => ({
    site,
    probing_depth_mm: i,
    gingival_margin_mm: 0,
    bleeding: false,
    suppuration: null,
  }));
  const draft = await p.api("perio-exams/create", {
    patient_id: 1,
    exam_date: day,
    provider: "Dr. Demo",
    teeth: [{ tooth: "8", missing: false, mobility: null, furcation: null, sites }],
  });
  const done = await p.api(`perio-exams/${draft.id}/finalize`, {
    patient_id: 1,
    revision: draft.revision,
  });
  await page.evaluate(() => load());
  await p.click("Chart");
  await p.click("Screenings");
  await record(p, "PSR");
  await p.modal.locator("[name=chart_id]").selectOption(String(done.id));
  await expect(p.modal.locator("#sx-count")).toContainText("0 of 6 scored");
  await choices(p, [0, 0, 1, 2, 0, 0]);
  await sign(p);
  await page.getByText("Measurements by sextant", { exact: true }).click();
  const row = page
    .locator(".sx-record .pd-sextants tbody tr")
    .filter({ hasText: "Upper anterior" });
  await expect(row).toContainText("2.5");
  await expect(row).toContainText("0 / 6");
  await p.click("Print screening");
  await expect(page.locator("#work-paper .pd-sextants")).toContainText("2.5");
  await p.click("Close preview");
  await p.api("perio-exams/create", {
    patient_id: 1,
    corrects_id: done.id,
    correction_reason: "Reviewing chart",
  });
  await page.evaluate(() => load());
  await expect(page.locator(".sx-record")).toContainText("has a correction");
  await p.click("View linked exam");
  await expect(page.locator("#pd-chart")).toHaveAttribute("data-id", String(done.id));
  await expect(p.button("Save draft")).toHaveCount(0);
});
