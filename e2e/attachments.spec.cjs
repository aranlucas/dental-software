"use strict";
const { test, expect } = require("./practice.cjs");
const fs = require("node:fs/promises");
async function seed(page, practice) {
  const { click, api } = practice;
  const plan = await api("insurance_plans", {
    carrier: "Virtual Dental",
    plan_name: "Fictional plan",
  });
  const e = await api("enrollments", {
    patient_id: 1,
    plan_id: plan.id,
    subscriber_name: "Alex Rivera",
    subscriber_id: "HIDDEN-311",
    effective_date: "2020-01-01",
  });
  await api("procedures/3/complete", {});
  const cl = await api("claims/create", { patient_id: 1, enrollment_id: e.id, procedure_ids: [3] });
  const image = await page.evaluate(() => {
    const c = document.createElement("canvas");
    c.width = 370;
    c.height = 160;
    const ctx = c.getContext("2d");
    ctx.fillStyle = "#214c42";
    ctx.fillRect(0, 0, 370, 160);
    ctx.fillStyle = "white";
    ctx.font = "bold 22px system-ui";
    ctx.fillText("Fictional chart image", 53, 86);
    return c.toDataURL().split(",")[1];
  });
  await api("documents", {
    patient_id: 4,
    name: "Other household member",
    media_type: "image/png",
    content_base64: image,
  });
  await api("documents", {
    patient_id: 1,
    name: "Internal original.png",
    note: "Keep staff details private",
    category: "Private",
    media_type: "image/png",
    content_base64: image,
  });
  const work = await api("evidence/work");
  await api("evidence/event", {
    claim_id: cl.id,
    patient_id: 1,
    digest: work.rows[0].digest,
    status: "requested",
    needs: ["narrative", "radiograph"],
    assignee_id: 1,
    due_date: work.today,
    note: "Clinical review requested",
    request_id: "demo-attachment-request-1",
    confirm: true,
  });
  await page.evaluate(() => load());
  await click("Inbox");
  await click("Claim requests");
}
async function submit(page, practice) {
  const { click, modal, save, shot } = practice;
  await click("Prepare material");
  await expect(modal).not.toContainText("Other household member");
  await modal.getByLabel(/Internal original/).selectOption("radiograph");
  await modal.getByLabel("Clinical narrative").fill("Selection for <review>.");
  await click("Preview selection");
  const preview = modal.locator("#ep-preview");
  await expect(preview).toContainText("Selection for <review>.");
  await expect(preview.locator("review")).toHaveCount(0);
  await expect(preview).not.toContainText("Keep staff details");
  await expect(preview.getByRole("img")).toHaveJSProperty("naturalWidth", 370);
  await shot("ev-proposal");
  await modal.getByLabel("Clinical narrative").fill("Reviewed wording only.");
  await expect(preview).toBeEmpty();
  await click("Preview selection");
  await expect(preview).toContainText("Reviewed wording only.");
  await modal.getByLabel(/I reviewed each original/).check();
  await save("Sign selection");
}
test("preview the exact clinical selection, sign, approve, download and independently confirm an outside attachment", async ({
  practice,
  page,
}) => {
  const { api, click, modal, save, shot } = practice;
  await seed(page, practice);
  await submit(page, practice);
  await click("Review selection");
  await expect(modal).toContainText("Reviewed wording only.");
  await modal.getByLabel("Intended recipient").fill("Fictional payer");
  await modal.getByLabel("Approval note").fill("Approved for testing");
  await modal.getByLabel(/I checked the recipient/).check();
  await save("Approve package");
  await click("Approved package");
  await expect(modal).toContainText("Fictional payer");
  await modal.getByLabel("Outside attachment reference").fill("TEST-DOC-234");
  await modal.getByLabel("Outside delivery note").fill("Staff confirmed test handoff");
  await modal.getByLabel(/I verified outside delivery/).check();
  await click("Record outside delivery");
  await expect(modal).toContainText("Prepare the approved ZIP");
  const [file] = await Promise.all([page.waitForEvent("download"), click("Download approved ZIP")]);
  expect(file.suggestedFilename()).toMatch(/^enamel-attachments-\d+\.zip$/);
  const bytes = await fs.readFile(await file.path());
  expect(bytes.subarray(0, 4)).toEqual(Buffer.from("PK\x03\x04"));
  const preview = bytes.toString();
  expect(preview).toContain("Reviewed wording only.");
  expect(preview).toContain("packet.html");
  expect(preview).not.toMatch(
    /Selection for|Keep staff details|Internal original|HIDDEN-311|Approved for testing/,
  );
  if (process.env.ENAMEL_EVIDENCE)
    await fs.writeFile(
      require("node:path").join(process.env.ENAMEL_EVIDENCE, "claim-packet.zip"),
      bytes,
    );
  await shot("ev-approved");
  await save("Record outside delivery");
  await expect(page.locator("#ev-work")).toContainText("No clinical attachment requests");
  await click("Claims");
  await click("Claim attachments");
  await expect(page.locator(".ev-card")).toContainText("TEST-DOC-234");
  const view = await api("evidence/work");
  expect(view.rows[0].blocked).toBe(false);
});
test("a returned selection stays private and the assignee can review a new selection", async ({
  page,
  practice,
}) => {
  const { click, modal, save } = practice;
  await seed(page, practice);
  await submit(page, practice);
  await click("Return for changes");
  await modal.getByLabel("Reason for returning").fill("Please check the selection.");
  await modal.getByLabel(/I checked/).check();
  await save("Return selection");
  await expect(page.locator(".ev-card")).toContainText("Please check the selection.");
  await click("Prepare material");
  await expect(modal.getByLabel("Clinical narrative")).toHaveValue("");
  await page.setViewportSize({ width: 390, height: 844 });
  expect(await modal.evaluate((e) => e.scrollWidth <= e.clientWidth + 1)).toBe(true);
  await practice.shot("ev-modal-small");
});

async function rejectedAdvice(page, practice, current) {
  const { modal, click, save, api, shot } = practice;
  const f = current.claim_attachment_files[0];
  const raw = `ST*824*0001*005010X186~BGN*11*ACK-TEST-01*${f.date}*131415**${String(f.control).padStart(9, "0")}**U~N1*41*Fictional*PI*TESTPAY~N1*40**46*TESTOFFICE~OTI*TR*TN*NA***${f.date}*${f.time}*${f.control}*0001*275*005010X210~TED*024~RED*NA**94**IBP*E054~SE*8*0001~`;
  await click("Import 824");
  const text = modal.getByLabel("Paste one 824 transaction");
  await text.fill(raw.replace("TESTPAY", "WRONG"));
  await click("Preview response");
  await expect(modal).toContainText("Check the payer and submitter");
  await text.fill(raw);
  await click("Preview response");
  await expect(modal).toContainText("Attachment rejected");
  await expect(modal).toContainText("E054");
  const check = modal.getByLabel(/I checked the 275/);
  await check.check();
  await text.fill("");
  await expect(check).toBeDisabled();
  await expect(check).not.toBeChecked();
  await expect(modal.locator("#aa-preview")).toBeEmpty();
  await modal
    .locator("#aa-file")
    .setInputFiles({ name: "test-advice.824", mimeType: "text/plain", buffer: Buffer.from(raw) });
  await click("Preview response");
  await expect(modal).toContainText("Attachment rejected");
  await check.check();
  await shot("at-advice");
  await save("Record response");
  await page.locator("#at-status").selectOption("accepted");
  await expect(page.locator("#at-list")).toContainText("No matching");
  await page.locator("#at-status").selectOption("rejected");
  await click("824 rejected");
  await expect(modal).toContainText("ACK-TEST-01");
  await expect(modal).toContainText("E054");
  await page.keyboard.press("Escape");
  const after = await api("state");
  expect(after.ledger).toEqual(current.ledger);
  expect(after.claims).toEqual(current.claims);
  expect(after.claim_attachment_responses[0].result).toBe("rejected");
}

async function replacement(page, practice, claim) {
  const { click, modal, api, save, shot } = practice;
  await page.locator("#at-status").selectOption("replace");
  await page.locator("#at-list").getByRole("button", { name: "Claim attachments" }).click();
  await click("Review attachments");
  await modal.getByLabel("Radiograph").uncheck();
  await modal
    .getByLabel("Request or review reason")
    .fill("Review replacement wording for test response");
  await modal.getByLabel("Clinical reviewer").selectOption("1");
  await modal.getByLabel(/I checked the patient/).check();
  await save("Save review");
  await click("Prepare material");
  await modal.getByLabel("Clinical narrative").fill("Replacement clinical wording only");
  await click("Preview selection");
  await expect(modal.locator("#ep-preview")).toContainText("Replacement clinical wording");
  await modal.getByLabel(/I reviewed each original/).check();
  await save("Sign selection");
  await click("Review selection");
  await modal.getByLabel("Intended recipient").fill("Fictional Clearing for Virtual Dental");
  await modal.getByLabel("Approval note").fill("Replacement review");
  await modal.getByLabel(/I checked the recipient/).check();
  await save("Approve package");
  await click("Prepare replacement 275");
  await expect(modal).toContainText("E054");
  await expect(modal).toContainText("REVIEW-A1");
  await expect(modal).toContainText("Replacement clinical wording");
  await modal.getByLabel(/I checked the rejection/).check();
  await save("Prepare replacement");
  await click("Open replacement");
  const [dl] = await Promise.all([page.waitForEvent("download"), click("Download 275")]);
  const body = await fs.readFile(await dl.path(), "utf8");
  expect(body).toContain("TRN*1*REVIEW-A1~");
  expect(body).toContain("BGN*02*000000003*");
  const rtf = Buffer.from(body.match(/<FileData>(.+)<\/FileData>/)[1], "base64").toString();
  expect(rtf).toContain("Replacement clinical wording");
  expect(rtf).not.toContain("Reviewed wording only.");
  await click("Record replacement");
  await modal.getByLabel("Replacement handoff reference").fill("SIM-REPLACE");
  await modal.getByLabel(/I verified the replacement/).check();
  await save("Record replacement");
  await expect(page.locator("#at-list")).toContainText("Replacement 000000003 is recorded");
  await page
    .locator("#at-list")
    .getByRole("button", { name: "Import 824" })
    .scrollIntoViewIfNeeded();
  await shot("at-replacement");
  const state = await api("state");
  expect(state.claims).toEqual([claim]);
  expect(state.claim_files).toHaveLength(1);
  expect(state.claim_attachment_files).toHaveLength(2);
}
test("link a clinical selection, inspect the exported 275 and record the pair with its 837D", async ({
  practice,
  page,
}) => {
  const { api, click, modal, save, shot, fill } = practice;
  await seed(page, practice);
  await submit(page, practice);
  await click("Review selection");
  await modal.getByLabel("Intended recipient").fill("Fictional Clearing for Virtual Dental");
  await modal.getByLabel("Approval note").fill("Reviewed fictional package");
  await modal.getByLabel(/I checked the recipient/).check();
  await save("Approve package");
  const [c] = (await api("state")).claims;
  await api(`claims/${c.id}/status`, { status: "ready" }, "PUT");
  await page.evaluate(() => load());
  await click("Claims");
  await click("Claim attachments");
  await click("Set up test payer");
  await click("Add profile");
  await click("Use fictional example");
  await modal.getByLabel(/fictional routing/).check();
  await save("Save test profile");
  await click("Claim attachments");
  await click("Link test 275");
  await expect(modal).toContainText("Reviewed wording only.");
  await expect(modal).toContainText("TESTRECEIVER");
  await fill("Shared attachment reference", "REVIEW-A1");
  await modal.getByLabel(/I checked the approved contents/).check();
  await shot("at-approve");
  await save("Link to 837D");
  await expect(page.locator(".ev-card")).toContainText("Linked to 275 test");
  await page.locator(".ev-card").getByRole("button", { name: "Attachment files" }).click();
  await click("Review 837D");
  await click("Claim details");
  const input = modal.locator('[name="attachment_ref"]');
  await expect(input).toHaveValue("REVIEW-A1");
  await expect(input).toHaveAttribute("readonly", "");
  await fill("Patient street", "77 Fictional Road");
  await fill("Patient city", "Example");
  await fill("Patient state", "WA");
  await fill("Patient ZIP", "98000");
  await modal.getByLabel("Benefits assigned").selectOption("Y");
  await modal.getByLabel("Release of information").selectOption("I");
  await fill("File code 1", "D0000");
  await modal.getByLabel(/I reviewed/).check();
  await save("Save claim details");
  await page.locator(".ex-page").getByLabel(`#${c.id}`, { exact: true }).check();
  await click("Preview 837D");
  await expect(modal).toContainText("Paired 275 test files");
  await modal.getByLabel(/verified the test file/).check();
  await save("Prepare file");
  const [dental] = await Promise.all([page.waitForEvent("download"), click("Download 837D")]);
  const claim = await fs.readFile(await dental.path(), "utf8");
  expect(claim).toContain("PWK*OZ*EL***AC*REVIEW-A1~");
  expect(claim).not.toContain("Reviewed wording");
  await click("Record submission");
  await fill("Submission reference", "SIM-275");
  await modal.getByLabel(/I verified the joint/).check();
  await modal.getByRole("button", { name: "Record submission" }).click();
  await expect(modal).toContainText("An administrator must download");
  await page.keyboard.press("Escape");
  await click("View 275 files");
  await expect(page.locator("#at-files")).toContainText("REVIEW-A1");
  await page.locator("#at-search").fill("Different");
  await expect(page.locator("#at-list")).toContainText("No matching");
  await page.locator("#at-search").fill("Review-a1");
  await shot("at-files");
  const [support] = await Promise.all([page.waitForEvent("download"), click("Download 275")]);
  expect(support.suggestedFilename()).toBe("enamel-test-275-2.edi");
  const data = await fs.readFile(await support.path(), "utf8");
  expect(data.slice(102, 106)).toBe("T*:~");
  expect(data).toContain("TRN*1*REVIEW-A1~");
  expect(data).toContain(`REF*EJ*ENAMEL-${c.id}~`);
  const [, num, xml] = data.match(/BIN\*(\d+)\*([^~]+)~/);
  expect(Buffer.byteLength(xml)).toBe(+num);
  const raw = Buffer.from(xml.match(/<FileData>(.+)<\/FileData>/)[1], "base64");
  expect(raw.toString()).toContain("Reviewed wording only.");
  expect(raw.toString()).not.toMatch(/Internal original|Keep staff details|HIDDEN-311/);
  expect(raw.toString()).toContain("\\pict\\pngblip 89504e47");
  if (process.env.ENAMEL_EVIDENCE)
    await fs.writeFile(
      require("node:path").join(process.env.ENAMEL_EVIDENCE, "claim-275.edi"),
      data,
    );
  await page.setViewportSize({ width: 390, height: 844 });
  await shot("at-files-small");
  expect(await page.evaluate(() => document.body.scrollWidth <= innerWidth + 1)).toBe(true);
  await page.setViewportSize({ width: 1360, height: 900 });
  await click("View 837D files");
  await click("Record submission");
  await fill("Submission reference", "SIM-275");
  await modal.getByLabel(/I verified the joint/).check();
  await save("Record submission");
  await click("View 275 files");
  await expect(page.locator("#at-list")).toContainText("Handoff recorded");
  await expect(practice.button("Download 275")).toHaveCount(0);
  const current = await api("state");
  expect(current.claims[0].status).toBe("submitted");
  expect(current.claim_attachment_files[0].status).toBe("recorded");
  await rejectedAdvice(page, practice, current);
  await replacement(page, practice, current.claims[0]);
});
