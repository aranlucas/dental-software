"use strict";
const { test, expect } = require("./practice.cjs");
test("review and post a matched electronic payment file without retaining the source", async ({
  page,
  practice,
}) => {
  const { api, button, click, save, shot, modal } = practice;
  const p = await api("insurance_plans", { carrier: "Example Dental", plan_name: "Demo PPO" });
  const en = await api("enrollments", {
    patient_id: 1,
    plan_id: p.id,
    subscriber_name: "Alex Rivera",
    subscriber_id: "TEST-01",
    effective_date: "2020-01-01",
  });
  await api("procedures/3/complete", {});
  const c = await api("claims/create", { patient_id: 1, enrollment_id: en.id, procedure_ids: [3] });
  for (const status of ["ready", "submitted"])
    await api(`claims/${c.id}/status`, { status }, "PUT");
  const day = c.service_date.replaceAll("-", "");
  const data = `ST*835*1234~BPR*I*55*C*CHK************${day}~TRN*1*DEMO-CHECK~N1*PR*Example Dental~N1*PE*Northstar Dental~CLP*ENAMEL-${c.id}*1*85*55*20*12*TEST~NM1*QC*1*RIVERA*ALEX****MI*TEST-01~SVC*AD:DEMO-EXAM*85*55~DTM*472*${day}~CAS*CO*45*10~CAS*PR*1*20~REF*6R*ENAMEL-3~SE*13*1234~`;
  await page.evaluate(() => load());
  await click("Claims");
  await click("Electronic advice");
  await click("Import 835");
  await modal
    .getByLabel("Payment file")
    .setInputFiles({ name: "fictional.835", mimeType: "text/plain", buffer: Buffer.from(data) });
  await modal.getByLabel(/only fictional/).check();
  await save("Import for review");
  await click("Match claims");
  await expect(modal.getByLabel("Match claim 1")).toHaveValue(String(c.id));
  await expect(modal.getByLabel("Procedure for line 1")).toHaveValue("3");
  await modal.getByLabel(/Post CO 45/).check();
  await shot("era-matches");
  await button("Preview remittance", modal).click();
  await expect(page.locator(".era-center")).toContainText("$85.00 → $20.00");
  expect((await api("state")).ledger).toHaveLength(1);
  await shot("era-review");
  await click("Confirm remittance");
  await modal.getByLabel(/I verified/).check();
  await save("Post remittance");
  await expect(page.locator(".era-center")).toContainText("DEMO-CHECK");
  expect((await api("state")).ledger.map((x) => x.amount_cents)).toEqual([8500, -5500, -1000]);
  await click("Details");
  await expect(page.locator("#work-paper")).toContainText("CO 45");
  await expect(page.locator("#work-paper")).toContainText("PR 1");
  await click("Close preview");
  await page.setViewportSize({ width: 390, height: 860 });
  await shot("era-mobile");
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
});
