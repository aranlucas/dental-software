"use strict";
const { test, expect } = require("./practice.cjs");
const { readFile } = require("node:fs/promises");
test("validate a ready claim, inspect a test file, download and record an outside submission", async ({
  practice,
  page,
}) => {
  const { api, fill, click, modal, save, shot } = practice;
  const p = await api("insurance_plans", { carrier: "Example Dental", plan_name: "Local Demo" });
  const e = await api("enrollments", {
    patient_id: 1,
    plan_id: p.id,
    subscriber_name: "Alex Rivera",
    subscriber_id: "TRAINING-1",
    effective_date: "2020-01-01",
  });
  const today = await page.evaluate(() => localDate());
  await api("prostheses/record", {
    patient_id: 1,
    revision: 0,
    action: "register",
    provider: "Dr. Example",
    service_date: today,
    details: {
      kind: "bridge",
      arch: "upper",
      sites: ["9"],
      supports: ["8", "10"],
      label: "Fictional bridge",
      source: "office",
      placement: "replacement",
      placed_on: today,
      replacement_reason: "Fictional replacement",
      implant_ids: [],
    },
    notes: "Fictional placement",
    procedure_ids: [3],
    request_id: "exchange-service-link-1",
    confirm: true,
  });
  await api("dentition/sign", {
    patient_id: 1,
    observed_date: today,
    provider: "Dr. Example",
    note: "Do not include in claims",
    entries: [
      { tooth: "9", status: "missing", prior_ids: [] },
      { tooth: "5", status: "missing", prior_ids: [] },
      { tooth: "24", status: "missing", prior_ids: [], exclude_claim: true },
    ],
    confirm: true,
    request_id: "exchange-status-check-10",
  });
  const first = (await api("state")).procedures.find((p) => p.id === 3);
  await api("diagnosis/review", {
    patient_id: 1,
    provider: "Dr. Example",
    service_date: today,
    action: "record",
    codes: [{ code: "X99.001" }, { code: "Z77.777" }, { code: "A00.XX" }],
    notes: "Private test documentation",
    services: [
      {
        procedure_id: first.id,
        code: first.code,
        description: first.description,
        tooth: first.tooth,
        surfaces: first.surfaces,
        status: first.status,
        previous_id: null,
      },
    ],
    request_id: "diagnosis-for-test-claim-1",
    confirm: true,
  });
  await api("procedures/3/complete", {});
  const c = await api("claims/create", { patient_id: 1, enrollment_id: e.id, procedure_ids: [3] });
  await api(`claims/${c.id}/status`, { status: "ready" }, "PUT");
  await page.evaluate(() => load());
  await click("Claims");
  await click("Claim files");
  const root = page.locator(".ex-page");
  await expect(root).toContainText("An administrator must add a payer profile");
  await click("Add profile");
  await click("Use fictional example");
  await modal.getByLabel(/fictional routing/).check();
  await save("Save test profile");
  await click("Claim details");
  await fill("Patient street", "77 Fictional Road");
  await fill("Patient city", "Example");
  await fill("Patient state", "WA");
  await fill("Patient ZIP", "98000");
  await modal.getByLabel("Benefits assigned").selectOption("Y");
  await modal.getByLabel("Release of information").selectOption("I");
  await fill("Predetermination reference", "PC-135");
  await fill("Referral reference", "RF-188");
  await fill("Claim note (up to 80 characters)", "Fictional test file");
  await expect(modal.locator(".ex-statuses input")).toHaveCount(2);
  await modal.getByLabel(/Tooth 9 · Missing/).check();
  await shot("exchange-teeth");
  await modal
    .getByRole("combobox", { name: "Claim diagnosis A · Principal" })
    .selectOption("Z77.777");
  await modal.getByRole("combobox", { name: "Claim diagnosis B" }).selectOption("X99.001");
  await shot("exchange-diagnosis");
  await fill("File code 1", "D0000");
  await expect(modal.locator(".ex-registration")).toContainText("upper bridge");
  await modal.getByLabel("Oral area 1").selectOption("01");
  await fill("Tooth IDs 1", "8 9, 10");
  await modal.getByRole("combobox", { name: "Placement 1", exact: true }).selectOption("R");
  await modal.getByLabel("Prior date type 1").selectOption("estimated");
  await fill("Prior placement date 1", "2019-09-24");
  await shot("exchange-sites");
  await modal.getByLabel(/I reviewed/).check();
  await save("Save claim details");
  await root.getByLabel(`#${c.id}`, { exact: true }).check();
  await shot("exchange-checks");
  await click("Preview 837D");
  await modal.locator("summary").click();
  await expect(modal.locator("pre")).toContainText("005010X224A2");
  await modal.getByLabel(/verified the test file/).check();
  await save("Prepare file");
  await expect(root).toContainText("000000001");
  const [dl] = await Promise.all([page.waitForEvent("download"), click("Download 837D")]);
  expect(dl.suggestedFilename()).toBe("enamel-test-837d-1.edi");
  const contents = await readFile(await dl.path(), "utf8");
  expect(contents.slice(102, 106)).toBe("T*:~");
  expect(contents).toContain("DN2*9*M****JP~");
  expect(contents).not.toContain("DN2*5*");
  expect(contents).not.toContain("DN2*24*");
  expect(contents).toContain("NTE*ADD*Fictional test file~");
  expect(contents).toContain("HI*ABK:Z77777*ABF:X99001~");
  expect(contents).toContain(`CLM*ENAMEL-${c.id}*85.00`);
  expect(contents.replaceAll("\r\n", "")).toContain(
    "SV3*AD:D0000*85.00**01*R******2:1~TOO*JP*8~TOO*JP*9~TOO*JP*10~DTP*139*D8*20190924~REF*6R*ENAMEL-3~",
  );
  expect((await api("state")).claims[0].status).toBe("ready");
  await click("File worksheets");
  const sheet = page.locator(".cw-page");
  await expect(sheet).toContainText("D0000");
  await expect(sheet).toContainText("Teeth 8, 9, 10");
  await expect(sheet).toContainText("Replacement · estimated prior placement 2019-09-24");
  await expect(sheet).toContainText("#9 missing");
  await expect(sheet).not.toContainText("#5 missing");
  await expect(sheet).toContainText("A Z77.777 · B X99.001");
  await expect(sheet).toContainText("B, A");
  await expect(sheet).not.toContainText("A00.XX");
  await expect(sheet).not.toContainText("Private test documentation");
  await expect(sheet).toContainText("Fictional test file");
  await expect(sheet).toContainText("77 Fictional Road");
  await shot("claim-file-sheet");
  await click("Close preview");
  await click("Inspect");
  await expect(page.locator("#work-paper")).toContainText("SV3*AD:D0000*85.00");
  const [manifest] = await Promise.all([page.waitForEvent("download"), click("Export manifest")]);
  const text = await readFile(await manifest.path(), "utf8");
  const detail = JSON.parse(text).items[0];
  expect(detail.source.packet.tooth_statuses.map((f) => f.tooth)).toEqual(["9"]);
  expect(text).not.toContain("Do not include in claims");
  expect(text).not.toContain("Private test documentation");
  expect(text).not.toContain("A00.XX");
  expect(detail.source.packet.lines[0].coding.codes).toEqual(["X99.001", "Z77.777"]);
  await click("Close preview");
  await click("Record submission");
  await fill("Submission reference", "SIMULATED-202");
  await modal.getByLabel(/I verified the outside/).check();
  await save("Record submission");
  const state = await api("state");
  expect(state.claims[0].status).toBe("submitted");
  expect(state.ledger).toHaveLength(1);

  await click("View responses");
  const response = async (content, label) => {
    await click("Import response");
    await fill("Or paste response", content);
    await modal.getByLabel(/verified that this file/).check();
    await click("Preview responses");
    await expect(root.locator(".ack-report")).toContainText(label);
    await click("Confirm responses");
    await modal.getByLabel(/I verified each test/).check();
    await save("Record responses");
  };
  await response("ST*999*9991*005010X231A1~AK1*HC*1~AK9*A*1*1*1~SE*4*9991~", "format accepted");
  const day = c.service_date.replaceAll("-", "");
  const reply = `BHT*0085*08*EXAMPLE*${day}*0930*TH~HL*1**20*1~NM1*PR*2*Example Dental*****PI*TESTPAY~HL*2*1*21*1~NM1*41*2*Practice Example*****46*TESTOFFICE~TRN*2*0000000010001~HL*3*2*19*1~NM1*85*2*Practice Example*****XX*0000000000~HL*4*3*PT~NM1*QC*1*Rivera*Alex****MI*TRAINING-1~TRN*2*ENAMEL-${c.id}~STC*A7:21*${day}*U*85~DTP*472*D8*${day}~`;
  await response(
    `ST*277*2771*005010X214~${reply}SE*${reply.split("~").length + 1}*2771~`,
    "rejected",
  );
  await shot("ack-history");
  await click("Review corrections");
  await expect(root).toContainText("Correction");
  await click("Claim details");
  await expect(modal.getByLabel("Tooth IDs 1")).toHaveValue("8, 9, 10");
  await expect(modal.getByLabel("Prior placement date 1")).toHaveValue("2019-09-24");
  await expect(modal.getByLabel(/Tooth 9 · Missing/)).toBeChecked();
  await expect(modal.getByLabel(/Tooth 5 · Missing/)).not.toBeChecked();
  await fill("Group number (optional)", "UPDATED");
  await modal.getByLabel(/I reviewed/).check();
  await save("Save claim details");
  await root.getByLabel(`#${c.id}`, { exact: true }).check();
  await click("Preview 837D");
  await modal.getByLabel(/verified the test file/).check();
  await save("Prepare file");
  await click("Record submission");
  await fill("Submission reference", "SIMULATED-203");
  await modal.getByLabel(/I verified the outside/).check();
  await save("Record submission");
  const again = await api("state");
  expect(again.claim_files).toHaveLength(2);
  expect(again.claim_activities.at(-1).kind).toBe("resubmitted");
  expect(again.ledger).toEqual(state.ledger);
  await page.setViewportSize({ width: 390, height: 860 });
  await shot("exchange-mobile");
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
});
