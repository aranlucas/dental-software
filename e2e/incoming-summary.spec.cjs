"use strict";
const { test, expect } = require("./practice.cjs");
const { summaryFixture } = require("./summary-fixture.cjs");
const file = (x) => ({
  name: "fictional.json",
  mimeType: "application/json",
  buffer: Buffer.from(JSON.stringify(x)),
});
async function source(p, page) {
  const { prepare } = await summaryFixture(p, page);
  const s = await prepare();
  const doc = await p.api("summaries/structured", {
    summary_id: s.id,
    patient_id: 1,
    source_digest: s.source_digest,
    recipient: "Demo office",
    purpose: "Fictional transfer",
    request_id: "summary-transfer-test",
    confirm: true,
  });
  await page.evaluate(() => load());
  await p.click("Chart");
  await p.click("Medical lists");
  await p.click("Compare outside summaries");
  await p.click("Read summary file");
  return doc;
}
test("read a structured summary, compare active entries, ignore untrusted narratives and keep an idempotent receipt", async ({
  page,
  practice: p,
}) => {
  const doc = await source(p, page);
  const medical = doc.entry.find((e) => e.resource.resourceType === "AllergyIntolerance").resource;
  medical.reaction[0].manifestation[0].text = "<b>Example reaction</b>";
  medical.text.div =
    '<div xmlns="http://www.w3.org/1999/xhtml"><img src="https://example.invalid/untrusted"/></div>';
  const attempts = [];
  page.on("request", (r) => {
    if (r.url().includes("example.invalid")) attempts.push(r.url());
  });
  await p.modal.getByLabel("Summary file").setInputFiles(file(doc));
  await p.click("Compare with chart");
  const review = p.modal.locator("#inc-preview");
  await expect(review).toContainText("Same name in chart");
  await expect(review).toContainText("<b>Example reaction</b>");
  await expect(review).not.toContainText(/Example handout text|Private vital notes|untrusted/);
  await expect(review.locator("img")).toHaveCount(0);
  expect((await p.api("state")).incoming_summaries).toHaveLength(0);
  await p.shot("inc-compare");
  await p.fill("Received from", "Outside office");
  await p.modal.locator("[name=confirm]").check();
  await p.save("Save for review");
  const panel = page.locator(".incoming-chart");
  await expect(panel).toContainText("Outside office");
  await expect(panel).toContainText("Same name in chart");
  await p.shot("inc-chart");
  const saved = await p.api("state");
  expect(saved.incoming_summaries).toHaveLength(1);
  expect(saved.medical_entries).toHaveLength(1);
  expect(saved.list_reviews).toHaveLength(1);
  expect(JSON.stringify(saved.incoming_summaries)).not.toMatch(
    /<img|example.invalid|handout text|Private allergy detail/,
  );
  await p.click("All incoming summaries");
  await p.click("Compare lists");
  await page.setViewportSize({ width: 375, height: 790 });
  await p.shot("inc-chart-mobile");
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(375);
  await p.click("All incoming summaries");
  await p.click("Read summary file");
  await p.modal.getByLabel("Summary file").setInputFiles(file(doc));
  await p.click("Compare with chart");
  await expect(p.modal.locator("#form-error")).toContainText("already in the practice");
  expect(attempts).toEqual([]);
});
test("changing the selected file invalidates preview and rejects an incorrect date of birth", async ({
  page,
  practice: p,
}) => {
  const doc = await source(p, page);
  const input = p.modal.getByLabel("Summary file");
  await input.setInputFiles(file(doc));
  await p.click("Compare with chart");
  await expect(p.modal.locator("#inc-preview")).toContainText("Matching name and birth date");
  doc.entry[1].resource.birthDate = "1994-01-01";
  await input.setInputFiles(file(doc));
  await expect(p.modal.locator("#inc-preview")).toBeEmpty();
  await p.click("Save for review");
  await expect(p.modal.locator("#form-error")).toContainText("Compare the file");
  await p.click("Compare with chart");
  await expect(p.modal.locator("#form-error")).toContainText("name and date of birth");
  expect((await p.api("state")).incoming_summaries).toHaveLength(0);
});
async function receive(p, page) {
  const doc = await source(p, page);
  const a = doc.entry.find((e) => e.resource.resourceType === "AllergyIntolerance").resource;
  a.reaction[0].manifestation[0].text = "Outside example reaction";
  const id = "a114463f-b093-4dcd-9c92-fd4574fb46a6";
  const fullUrl = "urn:uuid:" + id;
  doc.entry.push({
    fullUrl,
    resource: {
      id,
      resourceType: "MedicationStatement",
      status: "active",
      subject: doc.entry[0].resource.subject,
      medicationCodeableConcept: { text: "Demo medication" },
    },
  });
  doc.entry[0].resource.section.push({
    title: "Outside medication",
    entry: [{ reference: fullUrl }],
  });
  const input = p.modal.getByLabel("Summary file");
  await input.setInputFiles(file(doc));
  await p.click("Compare with chart");
  await p.fill("Received from", "Example dental practice");
  await p.modal.locator("[name=confirm]").check();
  await p.save("Save for review");
  await p.click("Inbox");
  await p.click("Summary reviews");
  await p.click("Review source");
  await p.click("Reconcile entries");
}
const choose = async (p, line, action) => {
  const area = p.modal.locator(`[data-inc-line="${line}"]`);
  await area.locator("[data-inc-action]").selectOption(action);
  await area.getByLabel("Reason for decision").fill("Confirmed with the fictional patient");
  if (action === "match" || action === "revise")
    await area.getByLabel("Current entry").selectOption({ index: 1 });
  if (action === "revise" || action === "add") {
    await area.getByLabel("Reviewed chart details").fill("Reconciled detail from the patient");
    await area.getByLabel("Visible alert").selectOption("yes");
  }
};
test("review pending lines in stages, preserve prior versions and follow the source link from the chart", async ({
  page,
  practice: p,
}) => {
  await receive(p, page);
  await choose(p, 1, "revise");
  await p.shot("inc-edit");
  await p.click("Preview decisions");
  const proof = p.modal.locator("#inc-plan");
  await expect(proof).toContainText("1 pending");
  await expect(proof).toContainText("Outside example reaction");
  await expect(proof).toContainText("Reconciled detail from the patient");
  expect((await p.api("state")).medical_entries).toHaveLength(1);
  await p.shot("inc-decisions");
  await p.click("Edit decisions");
  await p.click("Preview decisions");
  await proof.locator("[name=confirm]").check();
  await p.save("Sign decisions");
  await expect(page.locator(".incoming-chart")).toContainText("1 of 2 pending");
  await p.click("Reconcile entries");
  await expect(p.modal.locator("[data-inc-line]")).toHaveCount(1);
  await choose(p, 2, "add");
  await p.click("Preview decisions");
  await proof.locator("[name=confirm]").check();
  await p.save("Sign decisions");
  await expect(page.locator(".incoming-chart")).toContainText(
    "All supplied entries have a decision",
  );
  const saved = await p.api("state");
  expect(saved.medical_entries).toHaveLength(3);
  expect(saved.medical_entries[0].reaction).toBe("Test reaction");
  expect(saved.medical_entries[1].previous_id).toBe(saved.medical_entries[0].id);
  expect(saved.medical_entries[2].summary_line).toBe(2);
  expect(saved.summary_reconciliations).toHaveLength(2);
  expect(saved.list_reviews).toHaveLength(1);
  await p.click("Go to medical lists");
  await expect(page.locator("#content")).toContainText("Updated since review");
  await p.button("Review source").last().click();
  await page.locator(".inc-trail summary").first().click();
  await expect(page.locator(".inc-trail").first()).toContainText(
    "Reconciled detail from the patient",
  );
  await p.click("Inbox");
  await p.click("Summary reviews");
  await expect(page.locator("#content")).toContainText(
    "All incoming summary entries have been reviewed",
  );
});
test("a concurrent medical change blocks all pending decisions on a phone-sized display", async ({
  page,
  practice: p,
}) => {
  await receive(p, page);
  await choose(p, 1, "match");
  await choose(p, 2, "skip");
  await p.click("Preview decisions");
  await page.setViewportSize({ width: 375, height: 782 });
  const proof = p.modal.locator("#inc-plan");
  await expect(proof).toContainText("0 pending");
  await p.shot("inc-decisions-mobile");
  expect(await p.modal.evaluate((e) => e.scrollWidth - e.clientWidth)).toBeLessThanOrEqual(1);
  await p.api("care/medical-items", {
    patient_id: 1,
    category: "condition",
    title: "Concurrent item",
    body: "Additional context",
    flag: false,
    status: "active",
    source: "Patient",
    attest: true,
  });
  await proof.locator("[name=confirm]").check();
  await p.click("Sign decisions");
  await expect(p.modal.locator("#form-error")).toContainText("changed");
  const s = await p.api("state");
  expect(s.summary_reconciliations).toHaveLength(0);
  expect(s.medical_entries).toHaveLength(2);
});
