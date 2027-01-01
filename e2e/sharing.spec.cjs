"use strict";
const { test, expect } = require("./practice.cjs");
const fs = require("node:fs/promises");
async function release(page, practice, includePDF = true) {
  const { api, click, save, modal, shot } = practice;
  const png = await page.evaluate(() => {
    const c = document.createElement("canvas");
    c.width = 500;
    c.height = 300;
    const ctx = c.getContext("2d");
    ctx.fillStyle = "#173a33";
    ctx.fillRect(0, 0, 500, 300);
    ctx.fillStyle = "#bde9cf";
    ctx.font = "bold 28px sans-serif";
    ctx.fillText("Fictional image", 145, 158);
    return c.toDataURL().split(",")[1];
  });
  const doc = {
    patient_id: 1,
    name: "Internal chart image.png",
    note: "Do not share this private note",
    category: "Internal planning",
    media_type: "image/png",
    content_base64: png,
  };
  await api("documents", { ...doc, patient_id: 4, name: "Other patient image.png" });
  const pdf = Buffer.from("%PDF-1.7\nTest PDF\n%%EOF");
  if (includePDF)
    await api("documents", {
      ...doc,
      name: "Internal records.pdf",
      media_type: "application/pdf",
      content_base64: pdf.toString("base64"),
    });
  await api("documents", doc);
  await page.evaluate(() => load());
  await click("Imaging");
  await click("File sharing");
  const picker = page.locator("#share-list");
  await expect(picker).not.toContainText("Other patient");
  await picker.getByLabel(/Internal chart image/).check();
  if (includePDF) {
    await page.getByLabel("Find a document").fill("pdf");
    await expect(picker.locator(".share-doc:visible")).toHaveCount(1);
    await picker.getByLabel(/Internal records/).check();
    await expect(page.locator("#share-count")).toHaveText("2 of 10 selected");
  }
  await click("Review files");
  await expect(modal.getByAltText("Full image 1")).toBeVisible();
  await modal.getByLabel("Release title").fill("Your visit files");
  await modal.getByLabel("Patient title for file 1").fill("Front view <Demo>");
  if (includePDF) await modal.getByLabel("Patient title for file 2").fill("Take-home copy");
  await modal.getByLabel(/I reviewed every full file/).check();
  await modal.getByLabel(/I verified the patient/).check();
  await shot("share-check");
  await save("Prepare release");
  await expect(page.locator("#share-page")).toContainText("Your visit files");
  await shot("share-release");
  await click("Issue pass with files");
  const opt = modal.getByLabel("Shared files (optional)");
  await expect(opt).not.toHaveValue("");
  await click("Issue one-time pass");
  const pass = await page.getByLabel("Patient pass", { exact: true }).inputValue();
  await expect(page.locator("#portal-pass-dialog")).toContainText("File release #");
  await click("Done");
  return { pass, pdf };
}
async function enter(page, practiceURL, pass) {
  await page.goto(practiceURL + "/portal.html");
  await page.getByLabel("Patient pass").fill(pass);
  await page.getByRole("button", { name: "Open my portal" }).click();
  await expect(page.locator("#my-files")).toContainText("Front view <Demo>");
}
test("a patient opens the reviewed image, saves a PDF and confirms receipt without staff metadata", async ({
  page,
  practice,
  practiceURL,
}) => {
  const { click, api, shot } = practice;
  const { pass, pdf } = await release(page, practice);
  await page.setViewportSize({ width: 390, height: 844 });
  await enter(page, practiceURL, pass);
  const panel = page.locator("#my-files");
  for (const hidden of ["Internal", "private note", "Other patient", "penicillin"])
    await expect(page.locator("body")).not.toContainText(hidden);
  expect(await panel.evaluate((el) => el.scrollWidth <= el.clientWidth + 1)).toBe(true);
  await click("View image");
  const image = page.locator("#modal img");
  await expect.poll(() => image.evaluate((el) => el.naturalWidth)).toBe(500);
  await shot("share-image");
  await click("Done viewing");
  await expect(image).toHaveCount(0);
  await click("Save PDF");
  await click("Cancel");
  await expect(panel.getByRole("button", { name: "Confirm receipt", exact: true })).toHaveCount(0);
  expect((await api("state")).share_receipts).toHaveLength(0);
  await click("Save PDF");
  await page.getByLabel("I am using a device I control.").check();
  const [download] = await Promise.all([page.waitForEvent("download"), click("Save file")]);
  expect(download.suggestedFilename()).toBe("enamel-file.pdf");
  expect(await fs.readFile(await download.path())).toEqual(pdf);
  await panel.scrollIntoViewIfNeeded();
  await shot("share-mobile");
  await click("Confirm receipt");
  await page.getByLabel("I received all of these files.").check();
  await click("Send receipt");
  await expect(panel).toContainText("You confirmed receipt.");
  const state = await api("state");
  expect(state.share_receipts).toHaveLength(1);
  await click("Finish & sign out");
  await expect(page.locator("#my-files")).toHaveCount(0);
  await expect(page.locator("body")).not.toContainText("Your visit files");
});
test("withdrawing files while a personal pass is open leaves visits available and clears the file list", async ({
  page,
  practice,
  practiceURL,
}) => {
  const { click, modal, save } = practice;
  const { pass } = await release(page, practice, false);
  const visitor = await page.context().newPage();
  try {
    await enter(visitor, practiceURL, pass);
    await click("Withdraw files");
    await modal.getByLabel("Reason for withdrawal").fill("Letter superseded");
    await modal.getByRole("checkbox").check();
    await save("Withdraw release");
    await expect(page.locator("#share-page")).toContainText("Withdrawn");
    await visitor.getByRole("button", { name: "View image" }).click();
    await expect(visitor.locator("#my-files")).toHaveCount(0);
    await expect(visitor.locator("#status")).toContainText("withdrawn");
    await expect(visitor.getByRole("heading", { name: "Appointments", exact: true })).toBeVisible();
    await expect(visitor.locator("img")).toHaveCount(0);
  } finally {
    await visitor.close();
  }
});
