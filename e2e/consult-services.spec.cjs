"use strict";
const { test, expect } = require("./practice.cjs");
const fs = require("node:fs/promises");
async function create(page, p, direction) {
  const { api, click, fill, modal } = p;
  const today = await page.evaluate(() => localDate());
  const r = await api("care/referrals", {
    patient_id: 1,
    contact: "Dr. Example",
    direction,
    specialty: "General",
    reason: "Private referral note",
    due_date: today,
  });
  const cat = await api("procedure-catalog", {
    code: "DEMO-EXAM",
    description: "Demonstration examination",
    reason: "Example",
    active: true,
  });
  await click("Inbox");
  await click("Referral follow-up");
  await click("Refresh");
  await click("Review");
  await click("Request service");
  await modal.locator("[name=catalog]").selectOption(String(cat.id));
  await expect(modal.locator("[name=code]")).toHaveValue("DEMO-EXAM");
  await expect(modal.locator("[name=description]")).toHaveJSProperty("readOnly", true);
  await fill("Requested on", await page.evaluate(() => dayOffset(localDate(), -5)));
  await fill("Target date", await page.evaluate(() => dayOffset(localDate(), -1)));
  await sign(p, "Request service");
  return r;
}
async function sign(p, name) {
  await p.fill("Reason or next step", "Staff-only follow-up");
  await p.modal.locator("input[name=confirm]").check();
  await p.save(name);
}
test("follow the outstanding list through local completion and reopen the referral link without changing a charge", async ({
  page,
  practice: p,
}) => {
  const { api, click, modal, shot } = p;
  await api("procedures/3/complete", {});
  const before = await api("state");
  await create(page, p, "incoming");
  await click("Referred services");
  const host = page.locator(".consults");
  await expect(host.locator("tbody")).toContainText("Past target");
  await shot("referred-worklist");
  await click("Review");
  await click("Record outcome");
  await modal.locator("[name=procedure_id]").selectOption("3");
  await sign(p, "Record outcome");
  await expect(host).toContainText("Procedure #3");
  await click("Reopen service");
  await sign(p, "Reopen service");
  await click("Record outcome");
  await modal.locator("[name=result]").selectOption("withdrawn");
  await sign(p, "Record outcome");
  await expect(host).toContainText("Withdrawn");
  const after = await api("state");
  expect(after.procedures).toEqual(before.procedures);
  expect(after.ledger).toEqual(before.ledger);
});
test("document reported outside completion and print or export the requested service without a staff note", async ({
  page,
  practice: p,
}) => {
  const { api, click, fill } = p;
  await create(page, p, "outgoing");
  await click("Record outcome");
  await fill("Source of completion", "Outside letter");
  await sign(p, "Record outcome");
  await click("Referred services");
  const host = page.locator(".consults");
  await expect(host).toContainText("No service requests match");
  await host.locator("[name=status]").selectOption("completed");
  await click("Apply filters");
  await expect(host.locator("tbody")).toContainText("Outside letter");
  const [file] = await Promise.all([page.waitForEvent("download"), click("Export services")]);
  const csv = await fs.readFile(await file.path(), "utf8");
  expect(csv).toContain("DEMO-EXAM");
  expect(csv).not.toMatch(/Staff-only|Private referral|Outside letter/);
  await click("Print services");
  await expect(page.locator("#work-paper")).toContainText("Demonstration examination");
  await click("Close preview");
  expect((await api("state")).ledger).toEqual([]);
});
