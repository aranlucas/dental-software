"use strict";
const { test, expect } = require("./practice.cjs");
const { readFile } = require("node:fs/promises");
const { join } = require("node:path");
const btn = (p, name) => p.getByRole("button", { name, exact: true });
async function start(page, practice, practiceURL) {
  const { click, modal } = practice;
  await click("Imaging");
  await click("Incoming files");
  await click("Create upload pass");
  await expect(modal.getByLabel(/Allow this patient to submit/)).toBeChecked();
  await click("Issue one-time pass");
  const code = await page.getByLabel("Patient pass", { exact: true }).inputValue();
  await expect(page.locator("#portal-pass-dialog")).toContainText("File upload enabled");
  await click("Done");
  const kiosk = await page.context().newPage();
  await kiosk.setViewportSize({ width: 390, height: 844 });
  await kiosk.goto(practiceURL + "/portal.html");
  await kiosk.getByLabel("Patient pass").fill(code);
  await btn(kiosk, "Open my portal").click();
  await expect(kiosk.locator("#send-files")).toContainText("5 uploads remaining");
  return kiosk;
}
async function send(kiosk, buffer, pdf = false) {
  await btn(kiosk, "Choose a file").click();
  const modal = kiosk.locator("#modal");
  await modal.getByLabel("File type").selectOption(pdf ? "referral" : "insurance");
  await modal
    .getByLabel("Title for the practice")
    .fill(pdf ? "Sample referral" : "Fictional coverage card <Front>");
  await modal.getByLabel("Comment for staff").fill("From last visit.");
  await modal
    .getByLabel("File to upload")
    .setInputFiles({
      name: pdf ? "local-private.pdf" : "local-private.png",
      mimeType: pdf ? "application/pdf" : "image/png",
      buffer,
    });
  await modal.getByRole("checkbox").check();
  expect(await modal.evaluate((el) => el.scrollWidth <= el.clientWidth + 1)).toBe(true);
  if (process.env.ENAMEL_EVIDENCE)
    await kiosk.screenshot({ path: join(process.env.ENAMEL_EVIDENCE, "patient-upload.png") });
  await btn(kiosk, "Upload for review").click();
  await expect(modal).toBeHidden();
  await expect(kiosk.locator("#send-files")).toContainText("Awaiting review");
}
test("hold a patient upload for personal review and file its exact image in the chart", async ({
  page,
  practice,
  practiceURL,
}) => {
  const { click, modal, api, shot, save } = practice;
  const kiosk = await start(page, practice, practiceURL);
  try {
    const bytes = Buffer.from(
      await kiosk.evaluate(() => {
        const c = document.createElement("canvas");
        c.width = 610;
        c.height = 300;
        const g = c.getContext("2d");
        g.fillStyle = "#ebf6ed";
        g.fillRect(0, 0, c.width, c.height);
        g.fillStyle = "#165343";
        g.fillRect(0, 0, 14, c.height);
        g.font = "bold 30px sans-serif";
        g.fillText("Fictional coverage card", 42, 76);
        g.font = "22px sans-serif";
        g.fillText("Alex Rivera", 42, 142);
        g.fillText("Plan DEMO • Example Dental", 42, 182);
        return c.toDataURL().split(",")[1];
      }),
      "base64",
    );
    await send(kiosk, bytes);
    const s = await api("state");
    expect(s.documents).toHaveLength(0);
    expect(s.patient_uploads).toHaveLength(1);
    expect(JSON.stringify(s.patient_uploads)).not.toContain("local-private.png");
    await click("Refresh");
    await click("File intake");
    const inbox = page.locator("#uf-inbox");
    await expect(inbox).toContainText("Alex Rivera");
    await expect(inbox).toContainText("Fictional coverage card <Front>");
    await inbox.getByLabel("Upload type").selectOption("clinical");
    await expect(inbox).toContainText("No pending files match.");
    await inbox.getByLabel("Upload type").selectOption("insurance");
    await shot("upload-inbox");
    await click("Open patient uploads");
    await click("Review for chart");
    await modal.getByLabel("Chart title without extension").fill("Example coverage");
    await modal.getByLabel("Internal chart note").fill("Review internally with staff");
    await modal.getByLabel(/I verified the patient/).check();
    await modal.getByLabel(/File this original/).check();
    await click("Add to chart");
    await expect(modal.locator("#form-error")).toContainText("Open the submitted file");
    await click("Preview image");
    await expect(modal.getByAltText("Uploaded image")).toBeVisible();
    await shot("upload-review");
    await save("Add to chart");
    await expect(page.locator("#uf-chart")).toContainText("Example coverage.png");
    const after = await api("state");
    expect(after.documents).toHaveLength(1);
    expect(after.documents[0].patient_id).toBe(1);
    expect(after.documents[0].byte_count).toBe(bytes.length);
    await btn(kiosk, "Refresh").click();
    await expect(kiosk.locator("#send-files")).toContainText("Added to chart");
    await expect(kiosk.locator("body")).not.toContainText("Review internally with staff");
    await expect(kiosk.locator("body")).not.toContainText("Example coverage.png");
    await click("File intake");
    await expect(inbox).toContainText("No uploads are waiting for review");
  } finally {
    await kiosk.close();
  }
});
test("review a submitted PDF locally, decline it with an internal reason and show only the outcome", async ({
  page,
  practice,
  practiceURL,
}) => {
  const { api, click, modal, save } = practice;
  const kiosk = await start(page, practice, practiceURL);
  try {
    const bytes = Buffer.from("%PDF-1.7\nFictional example document\n%%EOF\n");
    await send(kiosk, bytes, true);
    await click("Refresh");
    await click("Review for chart");
    const [saved] = await Promise.all([
      page.waitForEvent("download"),
      click("Save PDF for review"),
    ]);
    expect(saved.suggestedFilename()).toBe("enamel-incoming.pdf");
    expect(await readFile(await saved.path())).toEqual(bytes);
    await click("Cancel");
    await click("Decline upload");
    await modal.getByLabel("Private reason").fill("A clear scan is already on file.");
    await modal.getByRole("checkbox").check();
    await save("Decline and remove");
    await expect(page.locator("#uf-chart")).toContainText("A clear scan is already on file.");
    await btn(kiosk, "Refresh").click();
    await expect(kiosk.locator("#send-files")).toContainText("Not filed");
    await expect(kiosk.locator("#send-files")).not.toContainText("clear scan");
    expect((await api("state")).documents).toHaveLength(0);
  } finally {
    await kiosk.close();
  }
});
