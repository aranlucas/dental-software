"use strict";
const { test, expect } = require("./practice.cjs");
const { prepareClaim, details, preview, submit } = require("./professional.cjs");
const { readFile } = require("node:fs/promises");
test("review a cross-coded charge, check the 837P and record the test file once without posting again", async ({
  page,
  practice: p,
}) => {
  const { c } = await prepareClaim(page, p);
  const before = await p.api("state");
  await details(p);
  const { modal, fill, save, click } = p;
  await expect(modal.getByLabel("Medical code 1")).toHaveValue("X1234");
  await modal.getByLabel("Place of service").selectOption("24");
  await expect(modal.getByLabel(/Service location differs/)).toBeChecked();
  await fill("Service facility", "Test Center");
  await fill("Facility NPI", "0000000030");
  await fill("Facility street", "20 Main Street");
  await fill("Facility city", "Example");
  await fill("Facility state", "OR");
  await fill("Facility ZIP", "971000000");
  await modal.getByLabel("Include a referring provider").check();
  await fill("Referring provider first name", "Jordan");
  await fill("Referring provider last name", "Test");
  await fill("Referring NPI", "0000000040");
  await fill("Service units 1", "2");
  await fill("Modifiers 1 (optional)", "q1, Q2");
  await modal.getByLabel(/I reviewed/).check();
  await p.shot("professional-service");
  await save("Save claim details");
  await preview(page, p, c);
  await expect(modal).toContainText("X1234 · Q1 · Q2");
  await expect(modal).toContainText("Test Center");
  await p.shot("professional-preview");
  await modal.locator("summary").click();
  await expect(modal.locator("pre")).toContainText("SV1*HC:X1234:Q1:Q2*85.00*UN*2***1:2~");
  await modal.getByLabel(/verified the test file/).check();
  await save("Prepare file");
  const [dl] = await Promise.all([page.waitForEvent("download"), click("Download 837P")]);
  expect(dl.suggestedFilename()).toBe("enamel-test-837p-1.edi");
  const text = await readFile(await dl.path(), "utf8");
  expect(text.slice(102, 106)).toBe("T*:~");
  expect(text).toContain("ST*837*0001*005010X222A1~");
  expect(text).toContain("NM1*DN*1*Test*Jordan****XX*0000000040~");
  expect(text).toContain("NM1*77*2*Test Center*****XX*0000000030~");
  expect(text).not.toContain("SV3*");
  expect(text).not.toContain("Fictional private review");
  await click("Inspect");
  await expect(page.locator("#work-paper")).toContainText("837P · prepared");
  await click("Close preview");
  await submit(p);
  const after = await p.api("state");
  expect(after.claims[0]).toMatchObject({
    status: "submitted",
    export_codes: [{ code: "X1234", modifiers: ["Q1", "Q2"], units: 2 }],
  });
  expect(after.ledger).toEqual(before.ledger);
  expect(after.procedures).toEqual(before.procedures);
});
test("a new code requires a reason and a later clinical review invalidates preparation on mobile", async ({
  page,
  practice: p,
}) => {
  const { c, change } = await prepareClaim(page, p, "", true);
  await details(p);
  await p.fill("Medical code 1", "Z1234");
  const reason = p.modal.getByRole("textbox", { name: "Reason for a new or different code 1" });
  await expect(reason).toHaveAttribute("required", "");
  await reason.fill("Internal coding review.");
  await p.modal.getByLabel(/I reviewed/).check();
  expect(await p.modal.evaluate((el) => el.scrollWidth - el.clientWidth)).toBeLessThan(2);
  await p.shot("professional-mobile");
  await p.save("Save claim details");
  await preview(page, p, c);
  await expect(p.modal).toContainText("Internal coding review.");
  await p.modal.locator("summary").click();
  await expect(p.modal.locator("pre")).not.toContainText("Internal coding review.");
  await change();
  await p.modal.getByLabel(/verified the test file/).check();
  await p.click("Prepare file");
  await expect(page.locator("#form-error")).toContainText("needs review");
  expect((await p.api("state")).claim_files).toHaveLength(0);
});
