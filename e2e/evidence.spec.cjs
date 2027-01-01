"use strict";
const { test, expect } = require("./practice.cjs");
async function seed(page, practice) {
  const { api, click } = practice;
  const p = await api("insurance_plans", {
    carrier: "Fictional Dental",
    plan_name: "Example Plan",
  });
  const e = await api("enrollments", {
    patient_id: 1,
    plan_id: p.id,
    subscriber_name: "Alex Rivera",
    subscriber_id: "HIDDEN-123",
    effective_date: "2020-01-01",
  });
  await api("procedures/3/complete", {});
  const c = await api("claims/create", { patient_id: 1, enrollment_id: e.id, procedure_ids: [3] });
  await api(`claims/${c.id}/status`, { status: "ready" }, "PUT");
  await api("staff", {
    username: "doctor",
    role: "clinician",
    display_name: "Demo Reviewer",
    password: "Fictional-clinician-pass",
  });
  await page.evaluate(() => load());
  await click("Claims");
  return c;
}
async function publish(practice) {
  const { click, save, modal } = practice;
  await click("Attachment rules");
  await click("Create checklist");
  await modal.getByLabel("Radiograph codes").fill("demo-exam");
  await modal.getByLabel("Clinical narrative codes").fill("*");
  await modal.getByLabel("Before submitting").selectOption("yes");
  await modal.getByLabel("Source or reason").fill("Fictional plan manual");
  await modal.getByLabel(/I reviewed the plan/).check();
  await save("Save checklist");
  await click("Claim attachments");
}
test("assign evidence from a plan checklist, then review the claim as the selected clinician without payer or fee details", async ({
  page,
  practice,
}) => {
  const { api, fill, click, modal, save, shot } = practice;
  const c = await seed(page, practice);
  await publish(practice);
  const cards = page.locator("#ev-work .ev-card");
  await expect(cards).toHaveCount(1);
  await expect(cards).toContainText("Submission on hold");
  await api(`claims/${c.id}/status`, { status: "submitted" }, "PUT", 409);
  await click("Review attachments");
  await expect(modal.getByLabel("Radiograph")).toBeChecked();
  await modal.getByLabel("Clinical reviewer").selectOption({ label: "Demo Reviewer" });
  await modal.getByLabel("Request or review reason").fill("Choose the image from today.");
  await modal.getByLabel(/I checked/).check();
  await save("Save review");
  await expect(cards).toContainText("Demo Reviewer");
  await cards.getByText("Attachment history", { exact: false }).click();
  await shot("ev-desk");
  await click("Sign out");
  await fill("Username", "doctor");
  await fill("Password", "Fictional-clinician-pass");
  await click("Sign in");
  await click("Inbox");
  await click("Claim requests");
  await expect(cards).toContainText("Alex Rivera");
  await expect(cards).toContainText("Choose the image from today.");
  await expect(cards).not.toContainText("HIDDEN-123");
  await expect(cards).not.toContainText("Fictional Dental");
  await expect(cards).not.toContainText("$85.00");
  await click("Review notes");
  await click("Claim support");
  await expect(cards).toHaveCount(1);
  await page.setViewportSize({ width: 390, height: 844 });
  await cards.locator("summary").first().click();
  expect(await page.locator("#ev-work").evaluate((e) => e.scrollWidth <= e.clientWidth + 1)).toBe(
    true,
  );
  await shot("ev-chair");
});
test("use an external attachment reference to clear the hold and prefill only this test claim", async ({
  page,
  practice,
}) => {
  const { click, save, modal, shot } = practice;
  await seed(page, practice);
  await publish(practice);
  await click("Review attachments");
  await modal.getByLabel("Review action").selectOption("external");
  await expect(modal.getByLabel("Clinical reviewer")).toBeHidden();
  await modal.getByLabel("Attachment control number").fill("TEST-ATT-007");
  await modal.getByLabel("Request or review reason").fill("Outside delivery");
  await modal.getByLabel(/I checked/).check();
  await save("Save review");
  const cards = page.locator("#ev-work .ev-card");
  await expect(cards).toContainText("TEST-ATT-007");
  await expect(cards).not.toContainText("Submission on hold");
  await page.locator("#ev-filters").getByLabel("Review status").selectOption("blocked");
  await expect(cards).toHaveCount(0);
  await page.locator("#ev-filters").getByLabel("Review status").selectOption("external");
  await expect(cards).toHaveCount(1);
  await click("Claim files");
  await click("Claim details");
  await expect(modal.getByLabel("Separate attachment ID")).toHaveValue("TEST-ATT-007");
  await expect(modal.getByLabel("Separate attachment ID")).toHaveJSProperty("readOnly", true);
  await shot("ev-claim");
});
