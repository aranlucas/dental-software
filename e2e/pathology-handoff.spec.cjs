const { test, expect } = require("./practice.cjs");
const { reviewed } = require("./pathology-fixture.cjs");
test("prepare a specialist letter with one reviewed site and exclude the other and internal notes", async ({
  page,
  practice: p,
}) => {
  const { api, click, modal, fill, save, shot } = p;
  const r = await api("care/referrals", {
    patient_id: 1,
    direction: "incoming",
    contact: "Dr. Vale",
    specialty: "General care",
    reason: "Other private clinical text",
    due_date: await page.evaluate(() => localDate()),
  });
  await reviewed(p, page);
  await click("Link report to referral");
  await modal.locator("[name=referral]").selectOption(String(r.id));
  await fill("Internal reason", "Private routing note");
  await modal.locator("[name=confirm]").check();
  await save("Sign referral link");
  await click("Referral · Dr. Vale");
  await click("Prepare packet");
  await fill("Practice callback", "555-0192");
  await fill("Letter to the recipient", "Fictional update");
  await click("Preview packet");
  const preview = modal.locator(".cr-letter");
  await expect(preview).not.toContainText("Original text");
  await modal.getByLabel("Specimen A · Left site · #14").check();
  await expect(preview).toHaveCount(0);
  await click("Preview packet");
  await expect(preview).toContainText("Original text");
  await expect(preview).toContainText("Dr. Path");
  await preview.scrollIntoViewIfNeeded();
  await shot("pathology-handoff");
  await fill("Type the recipient name exactly as shown", "Dr. Vale");
  await fill("Basis for release (internal)", "Reviewed by clinician");
  await modal.locator("[name=confirm]").check();
  await save("Approve packet");
  await click("Print letter");
  const paper = page.locator("#work-paper");
  await expect(paper).toContainText("Original text");
  for (const value of [
    "Review #",
    "Other private clinical text",
    "Private review",
    "Private routing note",
    "Right site",
    "Internal receipt details",
    "Contact patient",
    "Fictional operative narrative",
  ])
    await expect(paper).not.toContainText(value);
});
