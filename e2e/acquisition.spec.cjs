"use strict";
const { test, expect } = require("./practice.cjs");
const { readFile } = require("node:fs/promises");
async function setup(page, practice) {
  const { api, click } = practice;
  const day = await page.evaluate(() => localDate());
  const issue = {
    confirm: true,
    active: true,
    request_id: "source-directory-demo-01",
    details: { kind: "campaign", name: "Fictional open house" },
  };
  const source = await api("sources/directory", issue);
  for (const [patient_id, patient_name] of [
    [1, "Alex Rivera"],
    [7, "Sam Taylor"],
  ]) {
    await api("sources/attribute", {
      patient_id,
      patient_name,
      source_version_id: source.id,
      referred_on: day,
      note: "Private source comment",
      confirm: true,
      request_id: `patient-attribution-demo-${patient_id}`,
    });
  }
  await api("procedures/3", { provider: "Dr. North" }, "PUT");
  await api("procedures/3/complete", {});
  await api("procedures/6/complete", {});
  const charge = (await api("state")).ledger.find((r) => r.procedure_id === 3);
  const cash = await api("ledger", {
    patient_id: 1,
    description: "Private payment memo",
    kind: "payment",
    amount_cents: -9000,
    payment_method: "cash",
  });
  await api("allocations/create", {
    patient_id: 1,
    charge_id: charge.id,
    credit_id: cash.id,
    amount_cents: 5500,
  });
  await page.evaluate(() => load());
  await click("Reports");
  await click("Referral analysis");
  const host = page.locator("#acquisition-results");
  await expect(host.locator(".rcm-summary")).toContainText("$170.00");
  return { source, host };
}
test("drill from a source to actual care and applied receipts without exporting contact notes", async ({
  practice,
  page,
}) => {
  const { click, shot } = practice;
  const { source, host } = await setup(page, practice);
  const label = `Fictional open house · #${source.id}`;
  await expect(host).toContainText("No source");
  await expect(host.locator(".rcm-summary")).toContainText("$55.00");
  await shot("source-summary");
  await click(label);
  await expect(host.locator(".rcm-summary")).toContainText("$85.00");
  await expect(host.locator(".rcm-summary")).toContainText("$30.00");
  await expect(host.locator(".panel")).not.toContainText("Jamie Chen");
  const [f] = await Promise.all([page.waitForEvent("download"), click("Export detail")]);
  const body = await readFile(await f.path(), "utf8");
  expect(body).toContain('"5500"');
  expect(body).toContain("Alex Rivera");
  expect(body).not.toMatch(/Jamie Chen|Private|Sam Taylor/);
  await click("Print report");
  const paper = page.locator("#work-paper");
  await expect(paper).toContainText("Dr. North");
  await expect(paper).not.toContainText("Private");
  await click("Close preview");
  await click("All groups");
  await host.locator("[name=group]").selectOption("provider");
  await host.locator("[name=kind]").selectOption("Marketing");
  await click("Apply filters");
  await click("Dr. North");
  await click("Alex Rivera · #1");
  await expect(page.locator(".src-chart")).toContainText("Fictional open house");
});
test("review referral cohorts on mobile including a patient who has not yet been treated", async ({
  page,
  practice,
}) => {
  const { click, shot } = practice;
  const { host, source } = await setup(page, practice);
  await page.setViewportSize({ width: 390, height: 840 });
  await page.locator("#acquisition-query [name=basis]").selectOption("referrals");
  await click("Run report");
  await expect(host.locator(".rcm-summary")).toContainText("1 treated · 1 first care");
  await expect(host.locator(".rcm-summary")).toContainText("$85.00");
  await click(`Fictional open house · #${source.id}`);
  await expect(host.locator("table")).toContainText("Sam Taylor");
  await expect(host.locator("table")).toContainText("No care");
  await expect(host.locator("table")).not.toContainText("Jamie Chen");
  await expect(host.locator("table")).toHaveClass(/phone-rows/);
  expect(
    await host.locator(".table-wrap").evaluate((node) => node.scrollWidth <= node.clientWidth),
  ).toBe(true);
  await shot("source-mobile");
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
});
