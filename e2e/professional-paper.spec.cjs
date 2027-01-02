"use strict";
const { test, expect } = require("./practice.cjs");
const { prepareClaim, details, prepared, submit } = require("./professional.cjs");
async function pdfPages(page, id) {
  await page.emulateMedia({ media: "print" });
  const bytes = await page.pdf({
    format: "Letter",
    margin: { left: "0.4in", right: "0.4in", top: "0.5in", bottom: "0.5in" },
    path: process.env.ENAMEL_EVIDENCE
      ? `${process.env.ENAMEL_EVIDENCE}/medical-${id}.pdf`
      : undefined,
  });
  await page.emulateMedia({ media: "screen" });
  return (bytes.toString("latin1").match(/\/Type\s*\/Page\b/g) || []).length;
}
test("print a reviewed professional draft and stop a second print after clinical coding changes", async ({
  page,
  practice: p,
}) => {
  const { change } = await prepareClaim(page, p, "");
  await details(p);
  await p.fill("Medical code 1", "Q1234");
  await p.modal
    .getByRole("textbox", { name: "Reason for a new or different code 1" })
    .fill("Private staff reason");
  await p.modal.getByLabel(/I reviewed/).check();
  await p.save("Save claim details");
  await page.evaluate(() => {
    window.print = () => (window.paperPrints = (window.paperPrints || 0) + 1);
  });
  await p.click("Review worksheet");
  const sheet = page.locator(".cw-medical");
  await expect(sheet).toContainText("Reviewed draft");
  await expect(sheet).toContainText("Q1234");
  await expect(sheet).not.toContainText("Private staff reason");
  await p.click("Print");
  await expect.poll(() => page.evaluate(() => window.paperPrints)).toBe(1);
  await change();
  await p.click("Print");
  await expect(sheet).toHaveCount(0);
  await expect(page.locator("#notice")).toContainText("needs review");
  expect(await page.evaluate(() => window.paperPrints)).toBe(1);
  const data = await p.api("state");
  expect(data.claim_files).toHaveLength(0);
  expect(data.ledger).toHaveLength(1);
});
test("reprint one recorded professional worksheet with the submitted patient and provider details", async ({
  page,
  practice: p,
}) => {
  const { c } = await prepared(page, p);
  const sheet = page.locator(".cw-medical");
  await p.click("File worksheets");
  await expect(sheet).toHaveCount(1);
  await expect(sheet).toContainText(`Professional claim #${c.id}`);
  await expect(sheet).toContainText("1990-04-12");
  await expect(sheet).toContainText("X1234");
  await expect(sheet.locator("tbody td").nth(1)).toContainText(c.service_date);
  await expect(sheet).toContainText("Q1 · Q2");
  await expect(sheet.locator("tbody td").nth(3)).toHaveText("A, B");
  await expect(sheet.locator("tbody td").nth(4)).toHaveText("2");
  await expect(sheet).toContainText("$85.00");
  await expect(sheet).not.toContainText("DEMO-EXAM");
  await expect(sheet).not.toContainText("Fictional private review");
  await expect(sheet).toContainText("Not valid for submission");
  await p.shot("medical-single");
  expect(await pdfPages(page, "one")).toBe(1);
  await p.click("Close preview");
  await submit(p);
  await p.api("patients/1", { dob: "1990-05-05" }, "PUT");
  await page.evaluate(() => load());
  await p.click("Claim worklist");
  const row = page.locator(".rcm-entry").filter({ hasText: "Alex Rivera" });
  await row.locator("summary").first().click();
  await row.getByRole("button", { name: "Recorded 837P worksheet" }).click();
  await expect(sheet).toContainText("1990-04-12");
  await expect(sheet).not.toContainText("1990-05-05");
  await page.setViewportSize({ width: 390, height: 860 });
  await p.shot("medical-sheet-phone");
  expect(await sheet.evaluate((e) => e.scrollWidth - e.clientWidth)).toBeLessThan(2);
  await p.click("Close preview");
  await row.getByRole("button", { name: "Claim worksheet", exact: true }).click();
  await expect(page.locator(".cw-page")).toContainText("1990-05-05");
  expect((await p.api("state")).ledger.map((x) => x.amount_cents)).toEqual([8500]);
});
test("paginate seven reviewed services with twelve ordered diagnosis references on two Letter sheets", async ({
  page,
  practice: p,
}) => {
  const { api } = p;
  const { c } = await prepareClaim(page, p);
  const ids = [],
    codes = [],
    diagnoses = [];
  for (let i = 0; i < 7; i++) {
    const code = `Q010${i}`,
      service = await api("procedures", {
        patient_id: 1,
        code: "LOCAL",
        description: "Example procedure",
        medical_code: code,
        fee_cents: 1000 * (i + 1),
      });
    const chosen = Array.from({ length: 4 }, (_, j) => `X9${i % 3}.00${j}`);
    if (i < 3) diagnoses.push(...chosen);
    await api("diagnosis/review", {
      patient_id: 1,
      action: "record",
      service_date: c.service_date,
      provider: "Dr. Morgan",
      services: [
        {
          procedure_id: service.id,
          code: service.code,
          description: service.description,
          tooth: service.tooth,
          surfaces: service.surfaces,
          status: service.status,
          previous_id: null,
        },
      ],
      codes: chosen.map((code) => ({ code })),
      notes: "Private fictional review",
      request_id: `medical-report-test-${i}`,
      confirm: true,
    });
    await api(`procedures/${service.id}/complete`, {});
    ids.push(service.id);
    codes.push({ procedure_id: service.id, code, units: i + 1, modifiers: ["Q1", "Q2"] });
  }
  const next = await api("claims/create", {
    patient_id: 1,
    enrollment_id: c.enrollment_id,
    procedure_ids: ids,
  });
  await api(`claims/${next.id}/status`, { status: "ready" }, "PUT");
  const r = (await api("exchange/queue")).find((x) => x.claim_id === next.id);
  const values = {
    given: "Alex",
    family: "Rivera",
    subscriber_given: "Alex",
    subscriber_family: "Rivera",
    street: "25 Fictional St",
    city: "Example",
    region: "OR",
    zip: "97000",
    sex: "U",
    group: "XX1",
    assignment: "Y",
    release: "I",
    authorization: "AUTH-1",
    attachment_ref: "",
    prior: [],
    diagnoses,
    codes,
    professional: {
      place: "24",
      referring: { given: "Jordan", family: "Fiction", npi: "0000000020" },
      facility: {
        name: "Test Center",
        street: "10 Test Street",
        city: "Example",
        region: "OR",
        zip: "97000",
        npi: "0000000030",
      },
    },
  };
  await api("exchange/details", {
    claim_id: next.id,
    patient_id: 1,
    last_id: null,
    source_digest: r.source_digest,
    values,
    confirm: true,
  });
  await page.evaluate(() => load());
  await p.click("Review worksheet");
  const sheets = page.locator(".cw-medical");
  await expect(sheets).toHaveCount(2);
  await expect(sheets.first().locator("tbody tr")).toHaveCount(6);
  await expect(sheets.last().locator("tbody tr")).toHaveCount(1);
  await expect(sheets.locator("tbody tr td:nth-child(2)")).toHaveText(
    Array(7).fill(c.service_date + "POS 24"),
  );
  await expect(sheets.first()).toContainText("I, J, K, L");
  await expect(sheets.last()).toContainText("L X92.003");
  await expect(sheets.first().locator("tfoot")).toContainText("$210.00");
  await expect(sheets.last().locator("tfoot")).toContainText("$70.00");
  await expect(sheets.last().locator(".cw-top")).toContainText("$280.00");
  await expect(sheets.last()).toContainText("AUTH-1");
  await expect(sheets.last()).toContainText("Jordan Fiction");
  await expect(sheets.first()).toContainText("Test Center");
  await p.shot("medical-many");
  expect(await pdfPages(page, "seven")).toBe(2);
});
