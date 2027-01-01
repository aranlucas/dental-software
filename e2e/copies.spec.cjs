"use strict";
const { test, expect } = require("./practice.cjs");
const { readFileSync } = require("node:fs");
test("check, omit, approve and close one patient archive with separately selected originals", async ({
  page,
  practice,
}) => {
  const { api, click, button, fill, save, modal, shot } = practice;
  const original = Buffer.from("%PDF-1.7\nSample image file");
  await api("documents", {
    patient_id: 1,
    media_type: "application/pdf",
    name: "Study file.pdf",
    content_base64: original.toString("base64"),
  });
  await api("notes", { patient_id: 1, body: "Omit this entry from copy" });
  await api("notes", { patient_id: 4, body: "Jamie only" });
  await page.evaluate(() => load());
  await click("Patients");
  await click("Record copies");
  await fill("Intended recipient", "Fictional Office");
  await fill("Reason for copy", "Continuing care");
  await page.getByText("Choose originals", { exact: false }).click();
  await page.getByLabel(/Study file.pdf/).check();
  await click("Preview selected records");
  const review = page.locator("#copy-review");
  await expect(review).toContainText("Clinical record · 2");
  await review
    .locator("summary")
    .filter({ hasText: /notes #/ })
    .click();
  await expect(review).toContainText("Omit this entry from copy");
  await review.getByRole("button", { name: /Omit .*notes #/ }).click();
  await expect(review).toContainText("1 omitted");
  await expect(review).not.toContainText("Omit this entry");
  await expect(review).toContainText("Original files · 1");
  await shot("copies-review");
  await click("Review approval");
  await modal.getByRole("checkbox").check();
  await save("Approve copy");
  const wait = page.waitForEvent("download");
  await click("Download ZIP");
  const file = await wait;
  expect(file.suggestedFilename()).toMatch(/^enamel-record-\d+\.zip$/);
  const data = readFileSync(await file.path());
  expect(data.subarray(0, 4)).toEqual(Buffer.from([80, 75, 3, 4]));
  expect(data.includes(original)).toBeTruthy();
  for (const text of ["record.html", "record.json", "Alex Rivera"])
    expect(data.includes(Buffer.from(text))).toBeTruthy();
  for (const text of ["Omit this entry", "Jamie only", "Fictional Office", "penicillin"])
    expect(data.includes(Buffer.from(text))).toBeFalsy();
  await click("Close request");
  await modal.getByRole("combobox", { name: "Outcome", exact: true }).selectOption("in_person");
  await fill("Delivery reference or cancellation reason", "Fictional receipt 367");
  await modal.getByRole("checkbox").check();
  await save("Record outcome");
  await expect(button("Download ZIP")).toHaveCount(0);
  await click("Receipt");
  await expect(page.locator("#work-paper")).toContainText("Fictional receipt 367");
  await page.keyboard.press("Escape");
  await page.locator("#patient-select").selectOption("4");
  await expect(page.locator("#copies")).not.toContainText("Fictional Office");
  await expect(page.locator("#copies")).not.toContainText("Study file");
});
