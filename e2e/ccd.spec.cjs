"use strict";
const { test, expect } = require("./practice.cjs");
const fs = require("node:fs/promises"),
  path = require("node:path");
const fixture = path.resolve(__dirname, "../tests/fixtures/clinical-summary.xml");
test("compare a CCD with a chart, verify its identity and reconcile only the reviewed entries", async ({
  page,
  practice: p,
}) => {
  await p.click("Chart");
  await p.click("Incoming summaries");
  await p.click("Read summary file");
  await p.modal.getByLabel("Summary file").setInputFiles(fixture);
  await p.click("Compare with chart");
  const body = p.modal.locator("#inc-preview");
  await expect(body).toContainText("C-CDA CCD");
  await expect(body).toContainText("Jazz Example");
  await expect(body).toContainText("Example reaction · Moderate");
  await expect(body).toContainText("Example condition");
  await expect(body).toContainText("Demo medication");
  await expect(body).not.toContainText(/PRIVATE-CHART|Private narrative/);
  await p.fill("Received from", "Fictional referral service");
  await p.modal.locator("[name=confirm]").check();
  await p.save("Save for review");
  await p.click("Reconcile entries");
  const entry = p.modal.locator("[data-inc-line='1']");
  await entry.locator("[data-inc-action]").selectOption("add");
  await entry.getByLabel("Reviewed chart details").fill("Reviewed the original file");
  await entry.getByLabel("Visible alert").selectOption("yes");
  await entry.getByLabel("Reason for decision").fill("Confirmed with the patient");
  await p.click("Preview decisions");
  const proof = p.modal.locator("#inc-plan");
  await expect(proof).toContainText("Example reaction");
  await expect(proof).toContainText("2022-02-20");
  await proof.locator("[name=confirm]").check();
  await p.save("Sign decisions");
  await expect(page.locator(".incoming-chart")).toContainText("2 of 3 pending");
  const st = await p.api("state");
  expect(st.medical_entries).toHaveLength(1);
  expect(st.medical_entries[0]).toMatchObject({
    title: "Fictional compound",
    flag: true,
    severity: "Moderate",
    summary_line: 1,
  });
  await p.shot("ccd-review");
});
test("negated CCD lines can only be left pending or set aside after checking the original", async ({
  page,
  practice: p,
}) => {
  await p.click("Chart");
  await p.click("Incoming summaries");
  await p.click("Read summary file");
  const data = (await fs.readFile(fixture, "utf8")).replace(
    "<observation classCode=",
    `<observation negationInd="true" classCode=`,
  );
  await p.modal
    .getByLabel("Summary file")
    .setInputFiles({ name: "example.xml", mimeType: "application/xml", buffer: Buffer.from(data) });
  await p.click("Compare with chart");
  await expect(p.modal.locator("#inc-preview")).toContainText("Negated statement");
  await p.fill("Received from", "Other office");
  await p.modal.locator("[name=confirm]").check();
  await p.save("Save for review");
  await p.click("Reconcile entries");
  const line = p.modal.locator("[data-inc-line='1']");
  await expect(line.getByLabel("Visible alert")).toBeDisabled();
  await expect(line.getByLabel("Current entry")).toBeDisabled();
  await expect(line.locator("[data-inc-action] option")).toHaveText(["Leave pending", "Leave out"]);
  await page.setViewportSize({ width: 375, height: 808 });
  await p.shot("ccd-review-mobile");
  expect(await p.modal.evaluate((e) => e.scrollWidth - e.clientWidth)).toBeLessThanOrEqual(1);
});
