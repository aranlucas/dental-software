"use strict";
const { test, expect } = require("./practice.cjs");
const { writeFile } = require("node:fs/promises");
const { join } = require("node:path");
test("print only the chosen treatment, fee and code details and preserve the accepted option", async ({
  page,
  practice,
}) => {
  const { click, api, shot } = practice;
  const extra = await api("procedures", {
    patient_id: 1,
    code: "DEMO-ADD",
    description: "Additional service",
    fee_cents: 4500,
    tooth: "8",
  });
  const day = await page.evaluate(() => localDate());
  const line = { procedure_id: 3, phase: 1, fee_cents: 8500 };
  const c = await api("care/cases", {
    patient_id: 1,
    name: "Care options",
    follow_up: day,
    options: [
      { name: "Visit only", notes: "Private alternative note", lines: [line] },
      {
        name: "Two visits",
        notes: "Private option note",
        insurance_cents: 4000,
        lines: [line, { procedure_id: extra.id, phase: 2, fee_cents: 4500 }],
      },
    ],
  });
  const route = `care/cases/${c.id}/decision`;
  await api(route, {
    patient_id: 1,
    revision: 1,
    status: "deferred",
    note: "Private callback details",
    follow_up: day,
  });
  await page.evaluate(() => load());
  await click("Treatment");
  await click("Cases");
  await expect(page.locator("#content")).toContainText("Private callback details");
  await click("Print case");
  const paper = page.locator("#work-paper"),
    body = paper.locator(".paper-pages");
  await expect(body.locator(".tp-handout")).toHaveCount(2);
  await expect(body).toContainText("Compare options");
  await expect(body).toContainText("$90.00");
  await expect(body).not.toContainText("Private");
  await expect(body).not.toContainText("DEMO-ADD");
  await shot("case-handout");
  await page.emulateMedia({ media: "print" });
  const pdf = await page.pdf({
    format: "Letter",
    margin: { top: "12mm", bottom: "12mm", left: "12mm", right: "12mm" },
  });
  if (process.env.ENAMEL_EVIDENCE)
    await writeFile(join(process.env.ENAMEL_EVIDENCE, "case-estimate.pdf"), pdf);
  expect(pdf.toString("latin1").match(/\/Type\s*\/Page\b/g)).toHaveLength(2);
  await page.emulateMedia({ media: "screen" });
  await paper.getByLabel("Codes", { exact: true }).check();
  await expect(body).toContainText("DEMO-ADD");
  await paper.locator("#tp-choice").selectOption("1");
  await expect(body).not.toContainText("Visit only");
  await paper.getByLabel("Fees", { exact: true }).uncheck();
  await expect(body).not.toContainText("$");
  await expect(body).toContainText("Phase 2");
  await click("Close preview");
  await api(route, {
    patient_id: 1,
    revision: 2,
    status: "accepted",
    option_index: 1,
    note: "Private decision record",
    attest: true,
    signer: "Alex Rivera",
  });
  await page.evaluate(() => load());
  await click("Print case");
  await expect(paper.locator("#tp-choice")).toHaveValue("1");
  await expect(body).toContainText("Accepted");
  await expect(body).toContainText("Decision recorded for Alex Rivera");
  await expect(body).not.toContainText("Visit only");
  await expect(body).not.toContainText("Private");
  await expect(body).toContainText("$130.00");
  await expect(body).toContainText("$90.00");
  await shot("case-decision");
});
test("recheck the proposal when a second staff session withdraws care during print preview", async ({
  page,
  practice,
}) => {
  const { api, click } = practice;
  const item = await api("care/cases", {
    patient_id: 1,
    name: "Review copy",
    follow_up: await page.evaluate(() => localDate()),
    options: [{ name: "Visit", lines: [{ procedure_id: 3, phase: 1, fee_cents: 8500 }] }],
  });
  await page.evaluate(() => {
    window.print = () => {
      window.unexpectedPrint = true;
    };
    return load();
  });
  await click("Treatment");
  await click("Cases");
  await click("Print case");
  await expect(page.locator(".tp-handout")).toHaveCount(1);
  await api(`care/cases/${item.id}/decision`, {
    patient_id: 1,
    revision: 1,
    status: "withdrawn",
    note: "Staff-only note",
  });
  await click("Print");
  await expect(page.locator("#work-paper")).not.toBeVisible();
  await expect(page.locator("#notice")).toContainText("changed");
  expect(await page.evaluate(() => window.unexpectedPrint)).toBeFalsy();
});
