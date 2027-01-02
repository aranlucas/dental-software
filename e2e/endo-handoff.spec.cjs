const { test, expect } = require("./practice.cjs");
const { endoCase } = require("./endo-fixture.cjs");
async function open(practice, page) {
  const { api, click, fill, modal } = practice;
  const { today, request, base } = await endoCase(practice, page);
  const r = await api("care/referrals", {
    patient_id: 1,
    contact: "Dr. White",
    direction: "incoming",
    tooth: "14",
    specialty: "General care",
    reason: "Private reason",
    due_date: today,
  });
  request.referral_id = r.id;
  request.treatment.canals[0].notes = "Private canal note";
  await api("endo/record", request);
  const review = {
    ...base,
    case_id: request.case_id,
    referral_id: r.id,
    revision: 2,
    service_date: today,
    action: "review",
    stage: "monitor",
    review: {
      symptoms: "Fictional symptoms",
      examination: "Example clinical notes",
      report_note: "Reviewed with specialist",
      priority: "priority",
      outcome: "healing",
      findings: "Reported progress",
    },
    request_id: "outcome-for-specialist",
  };
  const e = await api("endo/record", review);
  await page.evaluate(() => load());
  await click("Chart");
  await click("Endodontics");
  await click("Referral · Dr. White");
  await click("Prepare packet");
  await fill("Practice callback", "555-0168");
  await fill("Letter to the recipient", "Accompanying message");
  await modal.getByLabel("Current canal measurements and materials").check();
  await modal.getByLabel("Note for this referring office").check();
  await click("Preview packet");
  return { review, e };
}
test("individually review findings for a referring office and print the approved text only", async ({
  practice,
  page,
}) => {
  const { click, modal, fill, shot, save } = practice;
  await open(practice, page);
  const preview = modal.locator(".cr-letter");
  await expect(preview).toContainText("Reviewed with specialist");
  await expect(preview).toContainText("20.25 mm");
  await expect(preview).not.toContainText("Reported progress");
  await expect(preview).not.toContainText("Private canal note");
  await modal.getByLabel("Latest outcome and assessment").check();
  await expect(preview).toHaveCount(0);
  await click("Preview packet");
  await expect(preview).toContainText("Reported progress");
  await preview.evaluate((el) => el.scrollIntoView());
  await shot("endo-recipient");
  await fill("Type the recipient name exactly as shown", "Dr. White");
  await fill("Basis for release (internal)", "Reviewed by clinician");
  await modal.locator("[name=confirm]").check();
  await save("Approve packet");
  await click("Print letter");
  const copy = page.locator("#work-paper");
  await expect(copy).toContainText("Accompanying message");
  await expect(copy).toContainText("20.25 mm");
  await expect(copy).not.toContainText("Private canal note");
  await expect(copy).not.toContainText("Private reason");
  await expect(copy).not.toContainText("Fictional symptoms");
});
test("a corrected endodontic source blocks a previously previewed referral letter", async ({
  practice,
  page,
}) => {
  const { click, fill, modal, api } = practice;
  const { review, e } = await open(practice, page);
  await api("endo/record", {
    ...review,
    revision: 3,
    request_id: "updated-clinical-outcome",
    supersedes_id: e.id,
    reason: "Correction",
    review: { ...review.review, report_note: "Updated statement" },
  });
  await fill("Type the recipient name exactly as shown", "Dr. White");
  await fill("Basis for release (internal)", "Reviewed by clinician");
  await modal.locator("[name=confirm]").check();
  await click("Approve packet");
  await expect(page.locator("#form-error")).toContainText("changed");
  await expect(modal.getByLabel("Letter to the recipient")).toHaveValue("Accompanying message");
  expect((await api("state")).consult_packets).toHaveLength(0);
});
