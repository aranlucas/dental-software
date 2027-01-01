"use strict";
const { test, expect } = require("./practice.cjs");
const { readFile, writeFile } = require("node:fs/promises");
const { join } = require("node:path");
async function open(page, p) {
  const { click, api, fill, modal } = p;
  const today = await page.evaluate(() => localDate());
  const r = await api("care/referrals", {
    patient_id: 1,
    direction: "outgoing",
    contact: "Dr. Branch",
    specialty: "Fictional care",
    reason: "Internal history",
    due_date: today,
  });
  const d = await api("documents", {
    patient_id: 1,
    name: "hidden.pdf",
    category: "Private chart",
    media_type: "application/pdf",
    content_base64: Buffer.from("%PDF-1.4\nfictional").toString("base64"),
  });
  await api("documents", {
    patient_id: 4,
    name: "unrelated.pdf",
    category: "Other chart",
    media_type: "application/pdf",
    content_base64: Buffer.from("%PDF-1.4\nunrelated").toString("base64"),
  });
  await click("Inbox");
  await click("Referral follow-up");
  await click("Refresh");
  await click("Review");
  await click("Prepare packet");
  await expect(modal).not.toContainText("unrelated.pdf");
  await fill("Practice callback", "555-0154");
  await fill("Letter to the recipient", "Demo only <b>literal</b>");
  await modal.locator(`[name=file_${d.id}]`).check();
  await fill(`Recipient title for file #${d.id}`, "Requested attachment");
  await click("Preview packet");
  const letter = modal.locator(".cr-letter");
  await expect(letter).toContainText("Dr. Branch");
  await expect(letter).toContainText("<b>literal</b>");
  await expect(letter).not.toContainText("hidden.pdf");
  await expect(letter).not.toContainText("202-555-0110");
  return { d, r, letter };
}
async function confirm(p) {
  await p.fill("Type the recipient name exactly as shown", "Dr. Branch");
  await p.fill("Basis for release (internal)", "Internal authority");
  await p.modal.locator("[name=originals_checked]").check();
  await p.modal.locator("[name=confirm]").check();
  await p.save("Approve packet");
}
test("approve the exact referral letter, download an archive and withdraw after outside delivery", async ({
  page,
  practice: p,
}) => {
  const { click, modal, fill, shot, save } = p;
  const { letter } = await open(page, p);
  await fill("Letter to the recipient", "Reviewed message");
  await expect(letter).toHaveCount(0);
  await expect(p.button("Approve packet", modal)).toBeDisabled();
  await click("Preview packet");
  await expect(letter).toContainText("Reviewed message");
  await shot("consult-package");
  await confirm(p);
  const [file] = await Promise.all([page.waitForEvent("download"), click("Save ZIP")]);
  const zip = await readFile(await file.path());
  expect(zip.readUInt32LE(0)).toBe(0x04034b50);
  expect(zip.toString()).not.toMatch(
    /hidden\.pdf|Internal history|Internal authority|unrelated\.pdf|202-555-0110/,
  );
  if (process.env.ENAMEL_EVIDENCE)
    await writeFile(join(process.env.ENAMEL_EVIDENCE, "referral.zip"), zip);
  await click("Print letter");
  await expect(page.locator("#work-paper")).toContainText("Requested attachment");
  await click("Close preview");
  await click("Log delivery");
  await fill("Internal handling note", "Dropped off");
  await modal.locator("[name=confirm]").check();
  await save("Log delivery");
  await click("Withdraw packet");
  await fill("Internal handling note", "New review needed");
  await modal.locator("[name=confirm]").check();
  await save("Withdraw packet");
  await expect(p.button("Save ZIP")).toHaveCount(0);
  await expect(page.locator(".consults")).toContainText("Withdrawn");
});
test("cancel before preview and return to another form, then refuse a stale file at print time", async ({
  page,
  practice: p,
}) => {
  const { api, click, button, modal } = p;
  const { d } = await open(page, p);
  await confirm(p);
  await click("Prepare packet");
  await expect(button("Approve packet", modal)).toBeDisabled();
  await click("Close dialog");
  await click("Log progress");
  await expect(button("Save changes", modal)).toBeEnabled();
  await click("Close dialog");
  await click("Print letter");
  await expect(page.locator("#work-paper")).toBeVisible();
  await api(`documents/${d.id}/metadata`, { revision: d.revision, note: "Changed" }, "PUT");
  await click("Print");
  await expect(page.locator("#work-paper")).not.toBeVisible();
  await expect(page.locator("#notice")).toContainText("changed");
});
