"use strict";
const { test, expect } = require("./practice.cjs");
const { readFileSync } = require("node:fs");
// Read the uncompressed conversion files directly from the ZIP directory.
// Keep this exercise portable across runners without command-line unzip.
function files(bytes) {
  const end = bytes.lastIndexOf(Buffer.from([80, 75, 5, 6]));
  expect(end).toBeGreaterThan(0);
  const result = new Map();
  const count = bytes.readUInt16LE(end + 10);
  let marker = bytes.readUInt32LE(end + 16);
  for (let n = 0; n < count; n++) {
    expect(bytes.readUInt32LE(marker)).toBe(0x02014b50);
    expect(bytes.readUInt16LE(marker + 10)).toBe(0);
    const len = bytes.readUInt16LE(marker + 28);
    const name = bytes.toString("utf8", marker + 46, marker + 46 + len);
    const header = bytes.readUInt32LE(marker + 42);
    expect(bytes.readUInt32LE(header)).toBe(0x04034b50);
    const body = header + 30 + bytes.readUInt16LE(header + 26) + bytes.readUInt16LE(header + 28);
    result.set(name, bytes.subarray(body, body + bytes.readUInt32LE(marker + 24)));
    marker += 46 + len + bytes.readUInt16LE(marker + 30) + bytes.readUInt16LE(marker + 32);
  }
  return result;
}
test("transfer a roster, signed credit, care and a historical note to a second isolated workspace", async ({
  page,
  practice,
  emptyPracticeURL,
}) => {
  const { api, click, modal, fill, save, shot } = practice;
  const p = await api("patients", {
    name: "=Fictional, Álvarez",
    phone: "+1 202 555 0198",
    postal_code: "01234",
    dob: "1990-08-22",
    guarantor_id: 1,
  });
  await api("ledger", {
    patient_id: 1,
    kind: "charge",
    description: "Unsettled visit",
    amount_cents: 13300,
  });
  await api("ledger", {
    patient_id: p.id,
    kind: "payment",
    description: "Account credit",
    amount_cents: 1950,
  });
  await api("notes", { patient_id: p.id, body: 'First line\nLine with a comma, and a quote ".' });
  await click("Manage");
  await click("Practice transfer");
  for (const name of ["Opening entries", "Active care", "Prior care"])
    await page.getByLabel(name, { exact: true }).check();
  await click("Review transfer");
  await expect(page.locator("#transfer")).toContainText("$113.50");
  await expect(page.locator("#transfer")).not.toContainText("fails new patient validation");
  await shot("transfer-review");
  await page.locator("#transfer-confirm").check();
  const wait = page.waitForEvent("download");
  await click("Download transfer ZIP");
  const zip = files(readFileSync(await (await wait).path()));
  const manifest = JSON.parse(zip.get("manifest.json"));
  expect(manifest.manifest.totals.account).toMatchObject({
    net: 11350,
    debits: 13300,
    credits: 1950,
  });
  expect(zip.get("conversion/01-roster-0001.csv").toString()).toContain("'=Fictional");
  await page.goto(emptyPracticeURL);
  await fill("Username", "admin");
  await fill("Display name", "Fictional receiver");
  await fill("Password", "Fictional-receiver-passphrase");
  await click("Create administrator");
  await click("Manage");
  await click("Patient import");
  await fill("Source system", "Transfer A");
  const file = async (id, name) =>
    page.locator("#" + id).setInputFiles({
      name: name + ".csv",
      mimeType: "text/csv",
      buffer: zip.get(`conversion/${name}-0001.csv`),
    });
  const approve = async (label) => {
    await modal.getByRole("checkbox").check();
    await save(label);
  };
  await file("migration-file", "01-roster");
  await click("Map fields");
  await click("Check patients");
  await click("Preview import");
  await approve("Import patients");
  await click("Opening balances");
  await file("balance-file", "02-openings");
  await fill("Prior system net total ($)", "113.50");
  await click("Review balances");
  await approve("Post opening balances");
  await click("Care import");
  await file("care-file", "03-care");
  await click("Match resources");
  await click("Preview care");
  await approve("Import care");
  await click("History import");
  await file("prior-file", "04-history");
  await click("Review history file");
  await approve("Import history");
  const after = await page.evaluate(() => state);
  const parent = after.patients.find((q) => q.name === "Alex Rivera");
  const dependent = after.patients.find((q) => q.name.startsWith("=Fictional"));
  expect(dependent).toMatchObject({
    name: p.name,
    phone: p.phone,
    postal_code: "01234",
    guarantor_id: parent.id,
  });
  expect(after.ledger.map((line) => line.amount_cents).sort((a, b) => a - b)).toEqual([
    -1950, 13300,
  ]);
  expect(after.procedures.filter((line) => line.status === "planned")).toHaveLength(4);
  expect(after.prior_care[0]).toMatchObject({
    patient_id: dependent.id,
    body: 'First line\nLine with a comma, and a quote ".',
  });
  expect(after.notes).toHaveLength(0);
  expect((await api("state")).ledger[0].kind).toBe("charge");
});
