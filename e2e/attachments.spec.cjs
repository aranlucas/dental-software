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
