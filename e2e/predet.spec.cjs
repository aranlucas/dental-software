"use strict";
const { test, expect } = require("./practice.cjs");
async function draft(page, practice, second = true) {
  const { api, modal, click, fill, save } = practice;
  const plan = await api("insurance_plans", {
    carrier: "Example Benefits",
    plan_name: "North PPO",
  });
  const enrollment = await api("enrollments", {
    patient_id: 1,
    plan_id: plan.id,
    subscriber_name: "Alex Rivera",
    subscriber_id: "TEST-PD-1",
    effective_date: "2020-01-01",
  });
  if (second)
    await api("procedures", {
      patient_id: 1,
      code: "DEMO-ADD",
      description: "Follow-up service",
      fee_cents: 4500,
      tooth: "8",
    });
  await page.evaluate(() => load());
  await click("Claims");
  await click("Predeterminations");
  await click("Request estimate");
  await modal.getByLabel(/DEMO-EXAM/).check();
  if (second) await modal.getByLabel(/DEMO-ADD/).check();
  await fill("Request narrative", "Fictional request for planned services.");
  await modal.getByLabel(/checked the treatment/).check();
  await save("Save estimate request");
  return { plan, enrollment };
}
test("request benefits, review two services, amend the patient estimate and match a later claim", async ({
  page,
  practice,
}) => {
  const { click, fill, save, modal, api, shot } = practice;
  const { enrollment } = await draft(page, practice);
  const expand = async () => {
    const entry = page.locator(".pde-entry");
    if (!(await entry.evaluate((el) => el.open))) await entry.locator(":scope > summary").click();
  };
  await expand();
  await click("Print request");
  const sheet = page.locator("#work-paper");
  await expect(sheet).toContainText("Predetermination");
  await expect(sheet).toContainText("Fictional request for planned services.");
  await expect(sheet).toContainText("$130.00");
  await click("Close preview");
  await click("Record handoff");
  await fill("Handoff reference", "Simulated 8");
  await fill("Staff note", "Private handoff note.");
  await modal.getByLabel(/reviewed the request/).check();
  await save("Record handoff");
  await expand();
  await click("Request more information");
  await fill("Staff note", "Waiting on test documentation.");
  await modal.getByLabel(/reviewed the request/).check();
  await save("Record information request");
  await expand();
  await click("Enter estimate");
  await fill("Payer reference", "TEST-REF-07");
  await fill("Expiration date", await page.evaluate(() => dayOffset(localDate(), 120)));
  await fill("Plan estimate 1 ($)", "52.00");
  await fill("Estimated reduction 1 ($)", "8.00");
  await fill("Deductible 1 ($)", "12.00");
  await modal.getByRole("combobox", { name: "Result 2" }).selectOption("excluded");
  await fill("Plan estimate 2 ($)", "0");
  await fill("Payer explanation 2", "Internal reason from the payer");
  await fill("Staff note", "Internal response explanation");
  await expect(modal.locator("#pde-total")).toContainText("Estimated patient share $70.00");
  await shot("predet-entry");
  await modal.getByLabel(/reviewed the request/).check();
  await save("Save payer estimate");
  await expand();
  await expect(page.locator(".pde-entry")).toContainText("Waiting on test documentation.");
  await shot("predet-review");
  await click("Print estimate");
  await expect(sheet).toContainText("Estimated patient share · $70.00");
  await expect(sheet).toContainText("Includes $12.00");
  await expect(sheet).not.toContainText("Internal");
  await expect(sheet).not.toContainText("Private handoff note");
  await expect(sheet).not.toContainText("TEST-PD-1");
  await expect(sheet).toContainText("No payment due");
  await shot("predet-print");
  await click("Close preview");
  await click("Amend estimate");
  await fill("Plan estimate 1 ($)", "51.00");
  await fill("Reason for amendment", "Updated payer correspondence");
  await modal.getByLabel(/reviewed the request/).check();
  await save("Save payer estimate");
  const state = await api("state");
  expect(state.ledger).toHaveLength(0);
  expect(state.preauthorizations).toHaveLength(0);
  expect(state.predeterminations[0].estimate.patient_cents).toBe(7100);
  await api("procedures/3/complete", {});
  const claim = await api("claims/create", {
    patient_id: 1,
    enrollment_id: enrollment.id,
    procedure_ids: [3],
  });
  expect(claim.authorizations).toEqual([]);
  expect(claim.predeterminations[0].procedure_ids).toEqual([3]);
  await page.evaluate(() => load());
  await click("Claim worklist");
  await page.locator(".rcm-entry summary").click();
  await expect(page.locator(".rcm-detail")).toContainText("Predetermination TEST-REF-07");
  await click("Predeterminations");
  await page.setViewportSize({ width: 390, height: 844 });
  await expand();
  await shot("predet-mobile");
  expect(await page.evaluate(() => document.body.scrollWidth)).toBeLessThanOrEqual(390);
});
test("present estimated patient costs, recheck a changed quote, and release the amended option", async ({
  practice,
  page,
  practiceURL,
}) => {
  const { click, modal, fill, button, shot, api, save } = practice;
  await draft(page, practice, false);
  const today = await page.evaluate(() => localDate()),
    expires = await page.evaluate(() => dayOffset(localDate(), 100));
  const id = (await api("state")).predeterminations[0].id;
  const status = (values) =>
    api(`predet/${id}/status`, {
      patient_id: 1,
      confirm: true,
      note: "Confidential staff-only note",
      ...values,
    });
  const r = await status({
    status: "sent",
    revision: 1,
    sent_on: today,
    follow_up: today,
    reference: "Fictional example",
  });
  const reply = (revision, benefit_cents) =>
    status({
      status: "quoted",
      revision,
      received_on: today,
      effective: today,
      expires,
      reference: "Q-2345",
      lines: [
        {
          procedure_id: 3,
          decision: "covered",
          benefit_cents,
          reduction_cents: 800,
          deductible_cents: 1200,
          message: "Private plan message",
        },
      ],
    });
  const q = await reply(r.revision, 5200);
  await page.evaluate(() => load());
  await click("Treatment");
  await click("Cases");
  await click("New case");
  await fill("Case name", "A planned visit");
  await fill("Option name", "Fictional care");
  await modal.getByLabel(/Demonstration examination/).check();
  await modal.getByRole("combobox", { name: "Payer response" }).selectOption(`${id}-${q.revision}`);
  await expect(modal.getByLabel("Est. insurance ($), optional")).toBeDisabled();
  await expect(modal).toContainText("Est. patient $25.00");
  await shot("case-source");
  await save("Present case");
  await expect(page.locator(".work-option")).toContainText("Est. patient $25.00");
  await expect(button("Accept option")).toBeVisible();
  const amended = await reply(q.revision, 3800);
  await page.evaluate(() => load());
  await expect(page.locator(".work-option")).toContainText("estimate needs review");
  await expect(button("Accept option")).toHaveCount(0);
  await click("Review estimate");
  await modal
    .getByRole("combobox", { name: "Payer response" })
    .selectOption(`${id}-${amended.revision}`);
  await expect(modal).toContainText("Est. patient $39.00");
  await fill("Reason for change", "Reconciled revised estimate");
  await modal.getByLabel(/reviewed the revised figures/).check();
  await save("Update estimate");
  await expect(button("Accept option")).toBeVisible();
  await page.getByText("Estimate changes (1)").click();
  await expect(page.locator("#content")).toContainText("Est. patient $25.00");
  await shot("case-revised");
  const tx = (await api("state")).treatment_cases[0];
  expect(tx.revision).toBe(2);
  await click("Inbox");
  await click("Patient portal");
  await click("Create patient pass");
  await modal
    .getByRole("combobox", { name: "Treatment decision (optional)" })
    .selectOption(String(tx.id));
  await click("Issue one-time pass");
  const pass = await page.getByLabel("Patient pass", { exact: true }).inputValue();
  await click("Sign out & open kiosk");
  await expect(page).toHaveURL(practiceURL + "/portal.html");
  await fill("Patient pass", pass);
  await click("Open my portal");
  await expect(page.locator("body")).toContainText("Estimated patient share $39.00");
  await expect(page.locator("body")).toContainText("Estimated reduction $8.00");
  await expect(page.locator("body")).toContainText("deductible of $12.00");
  for (const text of [
    "Private plan message",
    "Confidential staff-only note",
    "TEST-PD-1",
    "Q-2345",
    "Reconciled revised estimate",
  ])
    await expect(page.locator("body")).not.toContainText(text);
  await click("Select this option");
  await expect(page.getByRole("dialog")).toContainText("Estimated patient share $39.00");
  await shot("case-portal");
  await fill("Your full name", "Alex Rivera");
  await page.getByRole("checkbox", { name: /reviewed these options/ }).check();
  await click("Accept option");
  await expect(page.locator("#status")).toContainText("decision has been recorded");
});
test("replace and download a primary benefit file, then match pricing without a payment claim", async ({
  page,
  practice,
}) => {
  const { click, modal, fill, button, save, api, shot } = practice;
  const { readFile } = require("node:fs/promises");
  await draft(page, practice, false);
  const details = page.locator(".pde-entry");
  const open = async () => {
    if (!(await details.evaluate((el) => el.open)))
      await details.locator(":scope > summary").click();
  };
  await open();
  await click("Set up test profile");
  await click("Use fictional example");
  await modal.getByLabel(/fictional routing/).check();
  await save("Save test profile");
  await open();
  await click("Estimate file details");
  await expect(modal.getByLabel("Prior authorization")).toHaveCount(0);
  await expect(modal.getByLabel("Predetermination reference")).toHaveCount(0);
  await fill("Patient street", "1 Test Road");
  await fill("Patient city", "Example");
  await fill("Patient state", "OR");
  await fill("Patient ZIP", "97000");
  await modal.getByLabel("Benefits assigned").selectOption("Y");
  await modal.getByLabel("Release of information").selectOption("I");
  await fill("File code 1", "D0000");
  await fill("File note (up to 80 characters)", "Fictional test review");
  await modal.getByLabel(/reviewed the test request/).check();
  await save("Save estimate details");
  const prepare = async () => {
    await click("Preview estimate file");
    await modal.locator("summary").click();
    await expect(modal.locator("pre")).toContainText("**********PB~");
    await expect(modal.locator("pre")).not.toContainText("DTP*472");
    await expect(modal.locator("pre")).not.toContainText("Fictional request for planned services");
    await modal.getByLabel(/verified this test estimate/).check();
    await save("Prepare estimate file");
    await expect(button("Record handoff")).toHaveCount(0);
    await expect(button("Withdraw request")).toHaveCount(0);
    await expect(button("Record file handoff")).toBeVisible();
  };
  await prepare();
  await click("Inspect estimate file");
  await expect(page.locator("#work-paper")).toContainText("No payment request");
  await click("Close preview");
  const [file] = await Promise.all([
    page.waitForEvent("download"),
    click("Download estimate 837D"),
  ]);
  expect(file.suggestedFilename()).toBe("enamel-test-estimate-837d-1.edi");
  const text = await readFile(await file.path(), "utf8");
  expect(text).toContain("CLM*ENAMEL-EST-");
  expect(text).toContain("NTE*ADD*Fictional test review~");
  expect(text).not.toContain("DTP*472");
  await click("Retire estimate file");
  await fill("Retirement reason", "Check details again");
  await modal.getByRole("checkbox").check();
  await save("Retire file");
  await prepare();
  await shot("estimate-files");
  await click("Record file handoff");
  await fill("Handoff reference", "Example test transfer");
  await modal.getByRole("checkbox").check();
  await save("Save file handoff");
  await expect(button("Enter estimate")).toBeVisible();
  const s = await api("state");
  expect(s.estimate_files.map((f) => f.status)).toEqual(["retired", "recorded"]);
  expect(s.predeterminations[0].status).toBe("sent");
  for (const kind of ["ledger", "claims", "claim_files", "claim_batches"])
    expect(s[kind]).toHaveLength(0);
  await priceExample(page, practice, s);
});
async function priceExample(page, practice, s) {
  const { click, fill, button, modal, api, save, shot } = practice;
  const r = s.predeterminations[0],
    p = s.estimate_files.at(-1).profile.values;
  const [today, expires] = await page.evaluate(() => [localDate(), dayOffset(localDate(), 120)]);
  const make = (member) => {
    const stamp = today.replaceAll("-", "");
    const body = `ST*835*0001~BPR*H*0*C*NON************${stamp}~TRN*1*DEMO-PRICE-24~N1*PR*Example Benefits*PI*${p.payer_id}~N1*PE*${p.organization}*XX*${p.billing_npi}~N3*Unused street~CLP*ENAMEL-EST-${r.id}*25*85*0*25*12*PAYER22~NM1*QC*1*RIVERA*ALEX****MI*${member}~REF*G3*EST-22~SVC*AD:D0000*85*0~DTM*472*19000101~CAS*OA*101*52~CAS*PR*1*12**2*13~CAS*CO*45*8~REF*6R*ENAMEL-EST-3~`;
    return {
      name: "demo.835",
      mimeType: "text/plain",
      buffer: Buffer.from(body + `SE*${body.split("~").length}*0001~`),
    };
  };
  await click("Import pricing 835");
  const file = modal.getByLabel("Pricing file");
  await file.setInputFiles(make("OTHER"));
  await fill("Valid from", today);
  await fill("Valid through", expires);
  await fill("Review note", "Staff-only note for the example");
  await click("Preview pricing");
  await expect(page.locator("#form-error")).toContainText("do not match");
  await file.setInputFiles(make("TEST-PD-1"));
  await click("Preview pricing");
  const result = page.locator("#prc-result");
  await expect(result).toContainText("EST-22");
  await expect(result).toContainText("$52.00");
  await expect(result).toContainText("$25.00");
  await expect(result).toContainText("Deductible $12.00");
  await expect(result).not.toContainText("Unused street");
  await fill("Review note", "Reviewed fictional pricing");
  await expect(result).toBeEmpty();
  await click("Preview pricing");
  await modal.getByLabel(/reviewed the matched services/).check();
  const table = result.locator(".table-wrap");
  await expect
    .poll(() => table.evaluate((el) => el.scrollWidth - el.clientWidth))
    .toBeLessThanOrEqual(1);
  await shot("pricing-preview");
  await page.setViewportSize({ width: 390, height: 844 });
  await expect
    .poll(() => table.evaluate((el) => el.scrollWidth - el.clientWidth))
    .toBeLessThanOrEqual(1);
  await result.locator("table").scrollIntoViewIfNeeded();
  await expect(result.locator("tbody td").first()).toHaveAttribute("data-label", "Service");
  await shot("pricing-mobile");
  await page.setViewportSize({ width: 1280, height: 720 });
  const before = await api("state");
  expect(before.estimate_pricing).toHaveLength(0);
  await save("Record pricing estimate");
  await expect(button("Import pricing 835")).toHaveCount(0);
  await click("Review pricing 835");
  const paper = page.locator("#work-paper");
  await expect(paper).toContainText("DEMO-PRICE-24");
  await expect(paper).toContainText("Pricing only");
  await shot("pricing-paper");
  await click("Close preview");
  const after = await api("state");
  expect(after.predeterminations[0].estimate.reference).toBe("EST-22");
  expect(after.estimate_pricing).toHaveLength(1);
  for (const key of ["ledger", "claims", "electronic_advice", "remittances"])
    expect(after[key]).toHaveLength(0);
}
