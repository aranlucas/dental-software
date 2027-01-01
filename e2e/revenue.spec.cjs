"use strict";
const { test, expect } = require("./practice.cjs");
test("preauthorization through claim batches, payer review, receipt and allocation", async ({
  page,
  practice,
}) => {
  const { api, save, fill, click, button, modal, shot } = practice;
  const plan = await api("insurance_plans", {
    carrier: "Harbor Dental",
    plan_name: "Standard PPO",
    coverage_percent: 80,
  });
  await api("enrollments", {
    patient_id: 1,
    plan_id: plan.id,
    subscriber_name: "Alex Rivera",
    subscriber_id: "RIVERA-1",
    effective_date: "2020-01-01",
  });
  await page.evaluate(() => load());
  await click("Claims");
  await click("Preauthorizations");
  await click("Request preauthorization");
  await modal.getByRole("checkbox", { name: /DEMO-EXAM/ }).check();
  await fill("Narrative", "Review the planned examination.");
  await save("Save request");
  const paper = page.locator("#work-paper");
  await page.locator(".prior-request summary").click();
  await click("Request worksheet");
  await expect(paper).toContainText("Proposed fees");
  await expect(paper).toContainText("Review the planned examination.");
  await expect(paper).toContainText("No guarantee of benefits");
  await click("Close preview");
  await click("Record response");
  await modal.getByRole("combobox", { name: "Response" }).selectOption("partial");
  await fill("Authorization or reference", "P-300");
  await fill("Approved amount ($)", "70.00");
  await fill("Payer response or reason", "Fictional response.");
  await save("Save response");
  await expect(page.getByText("$70.00 approved")).toBeVisible();
  await api("procedures/3/complete", {});
  await page.evaluate(() => load());
  await click("Unbilled");
  await click("Draft claim");
  await save("Save draft");
  const snapshot = await api("state");
  const claim = snapshot.claims[0];
  expect(claim.authorizations[0].reference).toEqual("P-300");
  const select = () =>
    page.getByRole("checkbox", { name: `Claim #${claim.id} for Alex Rivera` }).check();
  await select();
  await click("Mark ready");
  await fill("Batch reference", "Group A");
  await modal.getByRole("checkbox").check();
  await save("Save ready batch");
  await select();
  await click("Record submission");
  await fill("Batch reference", "Submitted B");
  await modal.getByRole("checkbox").check();
  await save("Save submission");
  await click("Batches");
  await page.getByText(/Submitted B ·/).click();
  await click("Batch worksheets");
  await expect(paper).toContainText("Batch Submitted B");
  await expect(paper).toContainText("P-300");
  await expect(paper).toContainText("RIVERA-1");
  await click("Close preview");
  const [out] = await Promise.all([page.waitForEvent("download"), click("Export batch")]);
  expect(out.suggestedFilename()).toMatch(/enamel-claims-\d+\.json/);
  await click("Claim worklist");
  await click("Activity");
  await modal.getByRole("combobox", { name: "Follow-up type" }).selectOption("denial");
  await fill("Activity note", "Fictional denial for review");
  await fill("Next follow-up", "2031-01-18");
  await save("Record activity");
  await expect(page.locator("summary").getByText("denial", { exact: true })).toBeVisible();
  await shot("claims");
  await select();
  await click("Post remittance");
  await fill("Check or EFT reference", "EFT-1");
  await fill("Deposit total ($)", "61.00");
  await fill("Payment ($)", "60.00");
  await fill("Deductible ($)", "15");
  await fill("Write-off ($)", "10");
  await modal.getByRole("checkbox", { name: /Post reported/ }).check();
  await click("Preview posting");
  await expect(modal.getByRole("alert")).toContainText("control total");
  await fill("Deposit total ($)", "60.00");
  await click("Preview posting");
  await expect(button("Confirm posting")).toBeVisible();
  await shot("remittance");
  expect((await api("state")).ledger).toHaveLength(1);
  await click("Confirm posting");
  await modal.getByRole("checkbox").check();
  await save("Post to ledger");
  const final = await api("state");
  expect(final.claims[0]).toMatchObject({ status: "received", paid_cents: 6000 });
  expect(final.ledger.map((l) => l.amount_cents)).toEqual([8500, -6000, -1000]);
  expect(final.allocations.map((l) => l.amount_cents)).toEqual([1000, 6000]);
  expect(final.claim_outcomes[0].writeoffs_posted).toBeTruthy();
  expect(final.remittances).toHaveLength(1);
  expect((await api("patients/1/account")).balance_cents).toEqual(1500);
  await page.setViewportSize({ width: 390, height: 844 });
  await click("Claim worklist");
  await page.getByRole("combobox", { name: "View", exact: true }).selectOption("received");
  await shot("claims-mobile");
  expect(await page.evaluate(() => document.body.scrollWidth)).toBeLessThanOrEqual(390);
});
test("print separate claim worksheets, isolate one patient and reprint the frozen batch", async ({
  practice,
  page,
}) => {
  const { api, click, save, modal, fill, shot } = practice;
  const plan = await api("insurance_plans", {
    carrier: "Testing Dental",
    plan_name: "Frozen plan",
  });
  const ids = [];
  for (const patient_id of [1, 4]) {
    const l = await api("enrollments", {
      patient_id,
      plan_id: plan.id,
      subscriber_name: patient_id === 1 ? "Alex Rivera" : "Jamie Chen",
      subscriber_id: `TEST-${patient_id}`,
      effective_date: "2020-01-01",
    });
    await api(`procedures/${patient_id + 2}/complete`, {});
    const c = await api("claims/create", {
      patient_id,
      enrollment_id: l.id,
      procedure_ids: [patient_id + 2],
    });
    ids.push(c.id);
  }
  await api(`revenue/claims/${ids[0]}/activities`, {
    patient_id: 1,
    expected_status: "draft",
    kind: "note",
    note: "Internal follow-up stays private",
    document_ids: [],
  });
  await page.evaluate(() => load());
  await click("Claims");
  await click("Claim worklist");
  for (const id of ids) await page.locator(`[data-claim-id="${id}"]`).check();
  await click("Print selected");
  const dialog = page.locator("#work-paper"),
    sheets = dialog.locator("article.cw-page");
  await expect(sheets).toHaveCount(2);
  await expect(sheets.first()).toContainText("Alex Rivera");
  await expect(sheets.first()).not.toContainText("Jamie Chen");
  await expect(sheets.last()).toContainText("Jamie Chen");
  await expect(dialog).not.toContainText("Internal follow-up stays private");
  await expect(dialog).toContainText("Not valid for submission");
  const count = async (label) => {
    await page.emulateMedia({ media: "print" });
    await expect(sheets.first().getByText(/Fictional data · Internal review/)).toBeVisible();
    await expect(dialog.locator(".paper-controls")).toBeHidden();
    const pdf = await page.pdf({
      format: "Letter",
      margin: { left: "0.4in", right: "0.4in", top: "0.5in", bottom: "0.5in" },
      path: process.env.ENAMEL_EVIDENCE
        ? `${process.env.ENAMEL_EVIDENCE}/claim-${label}.pdf`
        : undefined,
    });
    await page.emulateMedia({ media: "screen" });
    return (pdf.toString("latin1").match(/\/Type\s*\/Page\b/g) || []).length;
  };
  expect(await count("batch")).toBe(2);
  await dialog.getByRole("combobox", { name: "Show" }).selectOption("1");
  await expect(sheets).toHaveCount(1);
  await expect(sheets).not.toContainText("TEST-1");
  await expect(sheets).toContainText("TEST-4");
  expect(await count("single")).toBe(1);
  await page.setViewportSize({ width: 390, height: 844 });
  await shot("worksheet-mobile");
  expect(await dialog.evaluate((el) => el.scrollWidth - el.clientWidth)).toBeLessThanOrEqual(1);
  await page.setViewportSize({ width: 1280, height: 820 });
  await click("Close preview");
  const before = await api("state");
  expect(before.claims.every((c) => c.status === "draft")).toBeTruthy();
  expect(before.claim_batches).toHaveLength(0);
  await click("Mark ready");
  await fill("Batch reference", "Two reviewed claims");
  await modal.getByRole("checkbox").check();
  await save("Save ready batch");
  await api("patients/1", { dob: "1982-11-05" }, "PUT");
  await page.evaluate(() => load());
  await click("Batches");
  await page.getByText(/Two reviewed claims ·/).click();
  await click("Batch worksheets");
  await expect(sheets).toHaveCount(2);
  await expect(sheets.first()).toContainText(before.patients.find((p) => p.id === 1).dob);
  await expect(sheets.first()).not.toContainText("1982-11-05");
  await click("Close preview");
  await click("Claim worklist");
  const alex = page.locator(".rcm-entry").filter({ hasText: "Alex Rivera" });
  await alex.locator("summary").click();
  await alex.getByRole("button", { name: "Claim worksheet" }).click();
  await expect(sheets).toHaveCount(1);
  await expect(sheets).toContainText("1982-11-05");
  expect((await api("state")).ledger).toEqual(before.ledger);
});
