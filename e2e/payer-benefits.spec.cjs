"use strict";
const { test, expect } = require("./practice.cjs");
async function verified(page, p, eb, base = {}) {
  const plan = await p.api("insurance_plans", {
    carrier: "Example Dental",
    plan_name: "Local Demo",
    ...base,
  });
  const e = await p.api("enrollments", {
    patient_id: 1,
    plan_id: plan.id,
    subscriber_name: "Alex Rivera",
    subscriber_id: "TEST-1",
    effective_date: "2020-01-01",
  });
  await page.evaluate(() => load());
  await p.click("Eligibility");
  await p.click("Payer profiles");
  await p.click("Add profile");
  await p.click("Use fictional example");
  await p.modal.getByLabel(/fictional routing/).check();
  await p.save("Save test profile");
  await p.click("Schedule");
  await p.click("Eligibility");
  await p.click("Selected patient");
  const date = await page.evaluate(() => localDate());
  await p.fill("Service date", date);
  await p.click("Apply");
  await p.click("Prepare 270");
  await p.modal.getByLabel(/verified the fictional patient/).check();
  await p.save("Prepare inquiry");
  const q = (await p.api("state")).eligibility_inquiries[0];
  const body = `ST*271*0001*005010X279A1~BHT*0022*11*EXAMPLE*${q.date}*1200~HL*1**20*1~NM1*PR*2*Example Dental*****PI*TESTPAY~HL*2*1*21*1~NM1*1P*2*Practice Example*****XX*0000000000~HL*3*2*22*0~TRN*2*${q.trace}~NM1*IL*1*Rivera*Alex****MI*TEST-1~DMG*D8*${q.dob.replaceAll("-", "")}~EB*1**35~${eb}`;
  const r = await p.api(`eligibility/${q.id}/import`, {
    content: body + `SE*${body.split("~").length}*0001~`,
    revision: 1,
    confirm: true,
  });
  await p.api(`eligibility/${q.id}/review`, {
    revision: 2,
    status: "verified",
    note: "Review dated coverage",
    confirm: true,
    response_id: r.id,
  });
  await p.click("Refresh");
  await expect(p.button("Compare benefits")).toBeVisible();
  return { e, q, plan, date };
}
const fixture =
  "EB*F*IND*35*GP*PPO*23*1800*****Y~EB*F*IND*35*GP*PPO*29*1475*****Y~EB*C*IND*35*GP*PPO*23*75*****Y~EB*C*IND*35*GP*PPO*29*20*****Y~EB*F*FAM*35*GP*PPO*23*3600*****Y~EB*F*IND*35*GP*Alternate*23*900*****N~";
test("publish an explicit network and selected 271 figures, require fresh estimates and preserve a printable signed receipt", async ({
  page,
  practice: p,
}) => {
  const { plan } = await verified(page, p, fixture, {
    annual_max_cents: 200000,
    coverage_percent: 90,
  });
  await p.click("Compare benefits");
  const m = p.modal;
  const networks = m.getByLabel("Network and plan option");
  await expect(m.locator(".pb-field")).toHaveCount(0);
  await networks.selectOption({ label: "Out of network · GP · Alternate" });
  await expect(m).toContainText("$900.00");
  await m.getByLabel("Individual annual maximum").check();
  await networks.selectOption({ label: "In network · GP · PPO" });
  await expect(m.getByLabel("Individual annual maximum")).not.toBeChecked();
  await expect(m).not.toContainText("$900.00");
  await expect(m).toContainText("$1,800.00");
  await expect(m).toContainText("$325.00");
  await m.getByLabel("Benefits used elsewhere").check();
  await m.getByLabel("Review reason").fill("Matched annual amounts in network");
  await p.click("Preview selected amounts");
  await expect(m.locator("#form-error")).toContainText("matching annual limit");
  await m.getByLabel("Individual annual maximum").check();
  await m.getByLabel("Family annual maximum").check();
  await p.shot("benefit-selection");
  await p.click("Preview selected amounts");
  const box = m.locator("#pb-results");
  await expect(box).toContainText("1 patient");
  await expect(box).toContainText("Review selected benefits");
  await p.shot("benefit-selection-preview");
  expect((await p.api("state")).insurance_plans[0]).toEqual(plan);
  await m.getByLabel("Review reason").fill("Checked all applicable maximums and prior use");
  await expect(box).toBeEmpty();
  await expect(p.button("Publish selected benefits")).toBeDisabled();
  await p.click("Preview selected amounts");
  await expect(box.locator("input")).toHaveCount(5);
  for (const input of await box.locator("input").all()) await input.check();
  await p.save("Publish selected benefits");
  const state = await p.api("state");
  expect(state.insurance_plans[0]).toMatchObject({
    annual_max_cents: 180000,
    deductible_cents: 0,
    coverage_percent: 90,
  });
  expect(state.benefit_calendars[0].terms.family_max_cents).toBe(360000);
  expect(state.benefit_usage[0]).toMatchObject({ used_cents: 32500, deductible_cents: 0 });
  expect(state.ledger).toHaveLength(0);
  await expect(page.locator(".elig-page")).toContainText(/changed/i);
  await p.click("Inquiry history");
  await p.click("Benefit receipt");
  const paper = page.locator("#work-paper");
  await expect(paper).toContainText("Checked all applicable maximums");
  await expect(paper).toContainText("In network · GP · PPO");
  const download = page.waitForEvent("download");
  await p.click("Export receipt");
  const path = await (await download).path();
  const data = JSON.parse(require("node:fs").readFileSync(path, "utf8"));
  expect(data).toEqual(state.payer_benefit_reviews[0]);
});
test("on a phone, skip ambiguous limits, compare only usage, reject intervening changes, and retain the next dialog's submit action", async ({
  page,
  practice: p,
}) => {
  const { e, date } = await verified(page, p, fixture + "EB*C*IND*35*GP*PPO*23*200*****Y~", {
    annual_max_cents: 180000,
  });
  await page.setViewportSize({ width: 390, height: 830 });
  const m = p.modal;
  await p.click("Compare benefits");
  await m.locator("#cancel").click();
  await p.click("Prepare 270");
  await expect(p.button("Prepare inquiry")).toBeEnabled();
  await m.locator("#cancel").click();
  await p.click("Compare benefits");
  await m.getByLabel("Network and plan option").selectOption({ label: "In network · GP · PPO" });
  await expect(m).toContainText("Multiple amounts");
  await expect(m.getByLabel("Individual deductible")).toHaveCount(0);
  await m.getByLabel("Benefits used elsewhere").check();
  await m.getByLabel("Review reason").fill("Verified usage with previous claims");
  await p.click("Preview selected amounts");
  const box = m.locator("#pb-results");
  await expect(box.locator("input")).toHaveCount(3);
  await expect(box).not.toContainText("all patients");
  expect(await m.evaluate((el) => el.scrollWidth <= el.clientWidth + 1)).toBe(true);
  await p.shot("benefit-selection-phone");
  for (const input of await box.locator("input").all()) await input.check();
  const input = { patient_id: 1, enrollment_id: e.id, service_date: date };
  const current = await p.api("benefits/balance", input);
  await p.api("benefits/record", {
    ...input,
    digest: current.digest,
    used_cents: 1000,
    deductible_cents: 0,
    source: "New payer information",
    confirm: true,
    request_id: "concurrent-benefit-usage",
  });
  await p.click("Publish selected benefits");
  await expect(m.locator("#form-error")).toContainText("changed");
  expect((await p.api("state")).payer_benefit_reviews).toEqual([]);
});
