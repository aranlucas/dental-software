"use strict";
const { test, expect } = require("./practice.cjs");
const { readFile } = require("node:fs/promises");
test("check an upcoming appointment, verify a dental 271 and retain separate plan benefits", async ({
  page,
  practice,
}) => {
  const { api, click, fill, modal, save, shot } = practice;
  const plan = await api("insurance_plans", { carrier: "Example Dental", plan_name: "Local Demo" });
  await api("enrollments", {
    patient_id: 1,
    plan_id: plan.id,
    subscriber_name: "Alex Rivera",
    subscriber_id: "TEST-1",
    effective_date: "2020-01-01",
  });
  await page.evaluate(() => load());
  await click("Schedule");
  await click("Eligibility");
  const main = page.locator(".elig-page");
  await expect(main).toContainText("needs to add a matching test payer profile");
  await click("Payer profiles");
  await click("Add profile");
  await click("Use fictional example");
  await modal.getByLabel(/fictional routing/).check();
  await save("Save test profile");
  await click("Schedule");
  await click("Eligibility");
  await click("Prepare 270");
  await modal.getByLabel(/verified the fictional patient/).check();
  await save("Prepare inquiry");
  await expect(main).toContainText("Awaiting 271");
  const [dl] = await Promise.all([page.waitForEvent("download"), click("Download 270")]);
  expect(await readFile(await dl.path(), "utf8")).toContain("EQ*35~");
  const state = await api("state"),
    q = state.eligibility_inquiries[0];
  const body = `ST*271*0001*005010X279A1~BHT*0022*11*EXAMPLE*${q.date}*1200~HL*1**20*1~NM1*PR*2*Example Dental*****PI*TESTPAY~HL*2*1*21*1~NM1*1P*2*Practice Example*****XX*0000000000~HL*3*2*22*0~TRN*2*${q.trace}~NM1*IL*1*Rivera*Alex****MI*TEST-1~DMG*D8*${q.dob.replaceAll("-", "")}~EB*1**35~EB*C*IND*35***29*42.50*****Y~EB*A*IND*35*****.20****Y~MSG*Applies to test scenario only~`;
  await click("Import 271");
  await fill("Or paste 271", body + `SE*${body.split("~").length}*0001~`);
  await modal.getByLabel(/only fictional/).check();
  await save("Import for review");
  expect((await api("state")).insurance_verifications).toHaveLength(0);
  await click("Review response");
  await expect(modal).toContainText("Remaining");
  await expect(modal).toContainText("$42.50");
  await expect(modal).toContainText("20%");
  await expect(modal.getByText("Alex Rivera · 1990-04-12")).toBeInViewport();
  await shot("eligibility-review");
  await modal.getByLabel("Review result").selectOption("verified");
  await fill("Verification note", "Confirmed test coverage for the selected date");
  await modal.getByLabel(/I reviewed the member/).check();
  await save("Record review");
  await expect(main.locator("tbody tr").first()).toContainText(/verified/i);
  await click("Inquiry history");
  await click("Details");
  await expect(page.locator("#work-paper")).toContainText("Deductible");
  await click("Close preview");
  const verified = await api("state");
  expect(verified.insurance_verifications[0].electronic_response).toBe(true);
  expect(verified.insurance_plans).toEqual(state.insurance_plans);
  await page.setViewportSize({ width: 390, height: 860 });
  await shot("eligibility-mobile");
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
  await click("Manual verification");
  await expect(page.locator("#content")).toContainText("Insurance verification");
});
