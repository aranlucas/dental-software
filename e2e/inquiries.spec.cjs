"use strict";
const { test, expect } = require("./practice.cjs");
const { readFile } = require("node:fs/promises");
async function submit(page, practice) {
  const { api } = practice;
  const plan = await api("insurance_plans", { carrier: "Fictional Dental", plan_name: "Test PPO" });
  const e = await api("enrollments", {
    patient_id: 1,
    plan_id: plan.id,
    subscriber_name: "Alex Rivera",
    subscriber_id: "EX-1",
    effective_date: "2020-01-01",
  });
  await api("procedures/3/complete", {});
  const c = await api("claims/create", { patient_id: 1, enrollment_id: e.id, procedure_ids: [3] });
  await api(`claims/${c.id}/status`, { status: "ready" }, "PUT");
  await api(`claims/${c.id}/status`, { status: "submitted" }, "PUT");
  await page.evaluate(() => load());
  await practice.click("Claims");
  await page.locator(".rcm-entry details>summary").first().click();
  await practice.click("Check payer status");
  await practice.click("Set up test profile");
  await practice.click("Use fictional example");
  await practice.modal.getByLabel(/fictional routing/).check();
  await practice.save("Save test profile");
  return c;
}
function response(q, trace) {
  const r = q.request,
    day = r.service_date.replaceAll("-", ""),
    date = q.sent_on.replaceAll("-", ""),
    p = r.route;
  const data = `ST*277*0001*005010X212~BHT*0010*08*TEST-456*${date}*1212*DG~HL*1**20*1~NM1*PR*2*Fictional Dental*****PI*${p.payer_id}~HL*2*1*21*1~NM1*41*2*${p.organization}*****46*${p.sender}~HL*3*2*19*1~NM1*1P*2*${p.organization}*****XX*${p.billing_npi}~HL*4*3*22*0~NM1*IL*1*RIVERA*ALEX****MI*EX-1~TRN*2*${trace}~STC*F2:88:QC*${day}**85*0~REF*1K*TEST-18~REF*EJ*ENAMEL-${q.claim_id}~DTP*472*RD8*${day}-${day}~`;
  return data + `SE*${data.split("~").length}*0001~`;
}
test("download a test 276, match a denial, and keep the original charges and balances", async ({
  page,
  practice,
}) => {
  const { api, click, fill, save, modal, shot, button } = practice;
  const c = await submit(page, practice);
  const before = await api("state");
  await click("New 276 inquiry");
  await expect(modal.getByLabel("Patient given name")).toHaveValue("Alex");
  await click("Preview 276");
  await expect(modal.locator("#ci-output")).toContainText("ENAMEL-Q-000000001");
  await fill("Payer claim number if known", "TEST-18");
  await expect(modal.locator("#ci-output")).toBeEmpty();
  await click("Preview 276");
  await modal.locator("summary").click();
  await expect(modal.locator("pre")).toContainText("REF*1K*TEST-18~");
  await modal.getByLabel(/verified this claim/).check();
  await shot("inquiry-prepare");
  await save("Prepare 276");
  await expect(button("New 276 inquiry")).toHaveCount(0);
  const [download] = await Promise.all([page.waitForEvent("download"), click("Download 276")]);
  const raw = await readFile(await download.path(), "utf8");
  expect(download.suggestedFilename()).toBe("enamel-test-276-1.edi");
  expect(raw).toContain("ST*276*0001*005010X212");
  expect(raw).toContain(`REF*EJ*ENAMEL-${c.id}~`);
  expect(raw).not.toContain("DEMO-EXAM");
  await click("Record 276 handoff");
  await fill("Handoff reference", "External test reference 1");
  await modal.getByRole("checkbox").check();
  await save("Save 276 handoff");
  const q = (await api("state")).status_inquiries[0];
  await click("Import status 277");
  await fill("Or paste 277", response(q, "WRONG"));
  await click("Match 277");
  await expect(modal.locator("#form-error")).toContainText("inquiry trace");
  await fill("Or paste 277", response(q, q.request.trace));
  await click("Match 277");
  await expect(modal.locator("#ci-output")).toContainText("F2 · 88 · QC");
  await modal.getByLabel("Follow-up category").selectOption("denial");
  await fill("Staff review note", "Reviewing denial before appeal");
  await modal.getByLabel(/verified the claim, status/).check();
  await shot("inquiry-reply");
  await save("Record status response");
  await expect(page.locator(".ci-row")).toContainText("denial");
  await expect(button("Import status 277")).toHaveCount(0);
  await shot("inquiry-queue");
  await click("Print history");
  await expect(page.locator("#work-paper")).toContainText("Reviewing denial before appeal");
  await click("Close preview");
  await click("Open claim");
  await expect(page.locator(".rcm-entry")).toContainText("denial");
  const s = await api("state");
  expect(s.claims).toEqual(before.claims);
  expect(s.ledger).toEqual(before.ledger);
  expect(s.claim_activities.at(-1).open_issue).toBe("denial");
  expect(s.status_inquiries[0].status).toBe("answered");
});
