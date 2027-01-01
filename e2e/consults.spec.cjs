"use strict";
const { test, expect } = require("./practice.cjs");
const { readFileSync } = require("node:fs");
async function setup(page, p, direction, patient_id = 1) {
  const { api, click } = p;
  const due_date = await page.evaluate(() => dayOffset(localDate(), -1));
  const ref = await api("care/referrals", {
    patient_id,
    direction,
    contact: "Dr. Fiction",
    specialty: "Endodontics",
    tooth: "13",
    reason: "Private reason",
    due_date,
  });
  await click("Inbox");
  await click("Referral follow-up");
  await click("Refresh");
  const host = page.locator(".consults");
  await expect(host).toContainText("Dr. Fiction");
  return { host, ref };
}
async function sign(p, name, message = "Review entered") {
  await p.fill("Reason or next step", message);
  await p.modal.locator("input[name=confirm]").check();
  await p.save(name);
}
test("assign an incoming referral, accept it and recheck a visit when the schedule changes", async ({
  page,
  practice: p,
}) => {
  const { api, modal, click, shot } = p;
  const { host } = await setup(page, p, "incoming", 4);
  await click("Review");
  await expect(host).toContainText("Jamie Chen");
  await click("Assign follow-up");
  await modal.getByLabel("Clinical owner").selectOption("1");
  await modal.getByLabel("Follow-up priority").selectOption("urgent");
  await sign(p, "Assign follow-up");
  await click("Accept referral");
  await sign(p, "Accept referral");
  await click("Link appointment");
  const choices = modal.locator("select[name=appointment_id]");
  await expect(choices.locator('option[value="2"]')).toHaveCount(0);
  await choices.selectOption("5");
  await sign(p, "Link appointment");
  await shot("consult-incoming");
  await expect(host).toContainText("Originally linked to #5");
  const a = (await api("state")).appointments.find((v) => v.id === 5);
  await api("appointments/5/edit", { status: "cancelled", expected_appointment: a });
  await click("Refresh");
  await expect(host).toContainText("Rebooking needed");
  await click("Back to list");
  await host.locator("[name=show]").selectOption("changed");
  await click("Apply filters");
  await expect(host.locator("tbody")).toContainText("Jamie Chen");
  await page.setViewportSize({ width: 390, height: 840 });
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
  await host.locator("tbody").scrollIntoViewIfNeeded();
  await shot("consult-phone");
  await click("Review");
  await click("Unlink visit");
  await sign(p, "Unlink visit", "Office confirmed cancellation");
  await expect(host).toContainText("No visit linked");
  await click("Chart referrals");
  await expect(page.locator("#content")).toContainText("Office confirmed cancellation");
  await click("Follow-up");
  await expect(host).toContainText("Link appointment");
});
test("attach a returned report, filter the open list, exclude notes from CSV, sign and close", async ({
  page,
  practice: p,
}) => {
  const { click, api, fill, modal, shot, save } = p;
  const pdf = await api("documents", {
    patient_id: 1,
    name: "Consultation.pdf",
    category: "Private chart",
    media_type: "application/pdf",
    content_base64: Buffer.from("%PDF-1.5\nExample").toString("base64"),
  });
  const { host } = await setup(page, p, "outgoing");
  await click("Review");
  await click("Outside visit");
  await fill("Visit location", "Fictional Specialists");
  await sign(p, "Outside visit");
  await click("Record report");
  await fill("Report summary", "Clinical transcription from the specialist");
  await modal.getByLabel("Chart document").selectOption(String(pdf.id));
  await sign(p, "Record report", "Needs review in private");
  await expect(host).toContainText("Awaiting clinical review");
  await expect(host).toContainText("Consultation.pdf");
  await click("Back to list");
  await host.locator("[name=show]").selectOption("pending");
  await click("Apply filters");
  await expect(host.locator("tbody")).toContainText("Awaiting review");
  await shot("consult-board");
  const [file] = await Promise.all([page.waitForEvent("download"), click("Export list")]);
  const csv = readFileSync(await file.path(), "utf8");
  expect(csv).toContain("Dr. Fiction");
  expect(csv).not.toMatch(
    /Private reason|Clinical transcription|Needs review in private|Consultation.pdf/,
  );
  await click("Print list");
  await expect(page.locator("#work-paper")).toContainText("Fictional Specialists");
  await click("Close preview");
  await click("Review");
  await click("Sign review");
  await modal.getByLabel("Review outcome").selectOption("no_action");
  await sign(p, "Sign review", "Reviewed by clinical team");
  await expect(host).toContainText("No further action");
  await click("Log progress");
  await modal.getByRole("combobox", { name: "Progress", exact: true }).selectOption("closed");
  await fill("Outcome or next step", "Discussed with patient");
  await save();
  await expect(host).toContainText("Reopen referral");
  await click("Back to list");
  await expect(host).toContainText("No referrals match");
  expect((await api("state")).ledger).toEqual([]);
});
