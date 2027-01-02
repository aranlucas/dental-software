"use strict";
const { test, expect } = require("./practice.cjs");
const { prepared, submit } = require("./professional.cjs");
test("match both quantities and modifiers on an 835, preview the original $85 and post each adjustment once", async ({
  page,
  practice: p,
}) => {
  const { api, click, modal, save, button } = p;
  const { c } = await prepared(page, p);
  await submit(p);
  const file = (await api("state")).claim_files[0];
  const pay = file.profile.values,
    day = c.service_date.replaceAll("-", "");
  const data = `ST*835*1234~BPR*I*55*C*CHK************${day}~TRN*1*DEMO-PROF~N1*PR*Fictional Medical*PI*${pay.payer_id}~N1*PE*${pay.organization}*XX*${pay.billing_npi}~CLP*ENAMEL-${c.id}*1*85*55*20*12*TEST~NM1*QC*1*RIVERA*ALEX****MI*TEST-123~SVC*HC:X1234:Q1:Q2*85*55**2*HC:X1234:Q1:Q2*2~DTM*472*${day}~CAS*CO*45*10~CAS*PR*1*20~REF*6R*ENAMEL-3~SE*13*1234~`;
  await click("Electronic advice");
  await click("Import 835");
  await modal
    .getByLabel("Payment file")
    .setInputFiles({ name: "medical.835", mimeType: "text/plain", buffer: Buffer.from(data) });
  await modal.getByLabel(/only fictional/).check();
  await save("Import for review");
  await click("Match claims");
  await expect(modal.getByLabel("Match claim 1")).toHaveValue(String(c.id));
  await expect(modal.getByLabel("Procedure for line 1")).toHaveValue("3");
  await expect(modal).toContainText("X1234 · Q1 · Q2 · 2 units");
  await modal.getByLabel(/Post CO 45/).check();
  await p.shot("pro-advice");
  await button("Preview remittance", modal).click();
  await expect(page.locator(".era-center")).toContainText("$85.00 → $20.00");
  expect((await api("state")).ledger).toHaveLength(1);
  await click("Confirm remittance");
  await modal.getByLabel(/I verified/).check();
  await save("Post remittance");
  await expect(page.locator(".era-center")).toContainText("DEMO-PROF");
  expect((await api("state")).ledger.map((l) => l.amount_cents)).toEqual([8500, -5500, -1000]);
  await click("Details");
  await expect(page.locator("#work-paper")).toContainText("X1234 · Q1 · Q2 · 2 units");
  await expect(page.locator("#work-paper")).toContainText(pay.billing_npi);
});
test("verify a professional claim status reply and keep the reported payment off the ledger", async ({
  page,
  practice: p,
}) => {
  const { api, click, fill, modal, save } = p;
  const { c } = await prepared(page, p);
  await submit(p);
  await click("Status inquiries");
  const row = page.locator(".ci-row");
  await expect(row).toContainText("Fictional Medical · 837P");
  if (!(await row.evaluate((x) => x.open))) await row.locator(":scope > summary").click();
  await click("New 276 inquiry");
  await fill("Payer claim number if known", "TEST-18");
  await click("Preview 276");
  await expect(modal.locator("#ci-output")).toContainText("X1234 · Q1 · Q2 · 2 units");
  await modal.getByLabel(/verified this claim/).check();
  await save("Prepare 276");
  await click("Record 276 handoff");
  await fill("Handoff reference", "Professional test reference 1");
  await modal.getByRole("checkbox").check();
  await save("Save 276 handoff");
  const q = (await api("state")).status_inquiries[0],
    r = q.request,
    day = r.service_date.replaceAll("-", ""),
    date = q.sent_on.replaceAll("-", ""),
    pay = r.route;
  const base = `ST*277*0001*005010X212~BHT*0010*08*TEST-456*${date}*1212*DG~HL*1**20*1~NM1*PR*2*Fictional Medical*****PI*${pay.payer_id}~HL*2*1*21*1~NM1*41*2*${pay.organization}*****46*${pay.sender}~HL*3*2*19*1~NM1*1P*2*${pay.organization}*****XX*${pay.billing_npi}~HL*4*3*22*0~NM1*IL*1*RIVERA*ALEX****MI*TEST-123~TRN*2*${r.trace}~STC*F1:65*${day}**85*65~REF*1K*TEST-18~REF*EJ*ENAMEL-${c.id}~DTP*472*RD8*${day}-${day}~SVC*HC:X1234:Q1:Q2*85*65****2~STC*F1:65*${day}~REF*FJ*ENAMEL-3~DTP*472*D8*${day}~`;
  const raw = base + `SE*${base.split("~").length}*0001~`;
  await click("Import status 277");
  await fill("Or paste 277", raw.replace("Q1:Q2", "Q2:Q1"));
  await click("Match 277");
  await expect(modal.locator("#form-error")).toContainText("reported procedure");
  await fill("Or paste 277", raw);
  await click("Match 277");
  await expect(modal.locator("#ci-output")).toContainText("X1234 · Q1 · Q2 · 2 units");
  await modal.getByLabel("Follow-up category").selectOption("note");
  await fill("Staff review note", "Confirm pending electronic advice");
  await modal.getByLabel(/verified the claim, status/).check();
  await p.shot("pro-277");
  await save("Record status response");
  await expect(row).toContainText("Reported $65.00");
  const after = await api("state");
  expect(after.ledger.map((x) => x.amount_cents)).toEqual([8500]);
  expect(after.claims[0].status).toBe("submitted");
});
