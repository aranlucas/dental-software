"use strict";
const { test, expect } = require("./practice.cjs");
async function compare(p, page) {
  const dup = await p.api("patients", {
    name: "Alex Rivera",
    dob: "1990-04-12",
    phone: "2025550110",
    medical_alerts: "Legacy chart alert",
  });
  await p.api("notes", { patient_id: dup.id, body: "Fictional specimen referral #4" });
  await p.api("notes", { patient_id: 1, body: "First visit exam" });
  const pair = { left: 1, right: dup.id };
  const prior = await p.api("duplicates/compare", pair);
  await p.api("duplicates/review", {
    ...pair,
    digest: prior.digest,
    action: "same",
    keep_id: 1,
    confirm: true,
    request_id: "demo-confirm-identities",
    reason: "Fictional registration check",
  });
  await page.evaluate(() => load());
  await p.click("Patients");
  await p.click("Duplicate review");
  await page.locator("#du-filters [name=filter]").selectOption("same");
  await p.click("Apply filters");
  await p.click("Compare");
  return dup;
}
async function sign(p, id) {
  await p.fill("Duplicate chart number", String(id));
  await p.fill("Link decision", "Verified example history");
  await p.modal.locator("[name=confirm]").check();
}
test("file a duplicate, compare both original histories and reopen the archived chart independently", async ({
  page,
  practice: p,
}) => {
  const r = await compare(p, page);
  await p.click("Review archival");
  const plan = page.locator("#du-plan");
  await expect(plan).toContainText("Records staying on chart #" + r.id);
  await p.shot("archive-plan");
  await p.click("Archive duplicate");
  await sign(p, r.id);
  await p.save("Confirm archival");
  await expect(page.locator("#du-comparison")).toContainText("Archived duplicate");
  await p.click("Directory");
  await expect(page.locator("#content tbody tr").filter({ hasText: "Alex Rivera" })).toHaveCount(1);
  await p.click("Overview");
  await p.click("Compare history");
  const history = page.locator("#du-history");
  await expect(history).toContainText("Legacy chart alert");
  await expect(history).toContainText("Fictional specimen referral");
  await expect(history).toContainText("First visit exam");
  await history.getByLabel("Find entries").fill("specimen");
  await p.click("Filter entries");
  await expect(history).not.toContainText("First visit exam");
  await history.locator("summary").first().click();
  await expect(history.locator("summary")).toContainText("Chart #" + r.id);
  await p.shot("combined-timeline");
  await p.click("Close history");
  await p.click("Open archived #" + r.id);
  await expect(page.locator(".du-archive")).toContainText("Archived duplicate");
  await p.click("Open preferred chart");
  await expect(page.locator("#patient-select")).toHaveValue("1");
  await p.click("Manage link");
  await p.click("Review restoration");
  await p.click("Restore chart");
  await sign(p, r.id);
  await p.save("Confirm restoration");
  await expect(page.locator("#du-comparison")).toContainText("Profile changed");
  await expect(page.locator(".du-archive")).toHaveCount(0);
  await p.click("Directory");
  await expect(page.locator("#content tbody tr").filter({ hasText: "Alex Rivera" })).toHaveCount(2);
});
test("a new treatment blocks stale archival and a mobile review shows the outstanding work", async ({
  page,
  practice: p,
}) => {
  const r = await compare(p, page);
  await p.click("Review archival");
  await p.click("Archive duplicate");
  await sign(p, r.id);
  await p.api("procedures", {
    patient_id: r.id,
    code: "DEMO",
    description: "Demo chart",
    fee_cents: 3000,
  });
  await p.button("Confirm archival", p.modal).click();
  await expect(p.modal.locator("#form-error")).toContainText("changed");
  await expect(p.modal.locator("[name=reason]")).toHaveValue("Verified example history");
  await page.keyboard.press("Escape");
  await page.setViewportSize({ width: 375, height: 800 });
  await p.click("Review archival");
  await expect(page.locator("#du-plan")).toContainText("Open treatment");
  await expect(p.button("Archive duplicate")).toHaveCount(0);
  await p.shot("archive-holds");
  expect(
    await page.evaluate(() => document.documentElement.scrollWidth - innerWidth),
  ).toBeLessThanOrEqual(1);
});
