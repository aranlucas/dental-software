"use strict";
const { test, expect } = require("./practice.cjs");
const { summaryFixture } = require("./summary-fixture.cjs");
const approve = async (p, button) => {
  await p.modal.locator("[name=confirm]").check();
  await p.save(button);
};
test("prepare a limited visit summary at checkout, sign, print, deliver, correct and withdraw it", async ({
  page,
  practice: p,
}) => {
  const { click, fill, modal, button, shot } = p;
  await summaryFixture(p, page);
  await click("Daily huddle");
  await click("Check out");
  await click("Prepare summary");
  await expect(modal.getByLabel("History to include")).toHaveValue("2");
  await expect(modal.getByLabel("From (optional)")).toBeHidden();
  await modal.getByLabel("Vital signs", { exact: true }).check();
  await modal.getByLabel("Allergies", { exact: true }).check();
  await modal.getByLabel("Reported medications", { exact: true }).check();
  await modal.getByLabel(/Visit handout/).check();
  await fill("Message for the patient", "A <b>fictional</b> visit\nSecond line");
  await fill("Next steps (optional)", "Review your agreed plan.");
  await shot("summary-editor");
  await click("Preview patient copy");
  const preview = modal.locator(".hs-doc");
  await expect(preview).toContainText("DEMO-EXAM");
  await expect(preview).toContainText("72 bpm");
  await expect(preview).toContainText("Fictional compound");
  await expect(preview).toContainText("unknown");
  await expect(preview).toContainText("<b>fictional</b>");
  await expect(preview).toContainText("Example handout text.");
  await expect(preview).not.toContainText(/Private|Jamie|Health conditions|8500|\$85/);
  await click("Change selection");
  await modal.getByLabel("Reported medications", { exact: true }).uncheck();
  await click("Preview patient copy");
  await expect(preview).not.toContainText("Reported medications");
  await shot("summary-preview");
  await approve(p, "Sign summary");
  const copy = page.locator(".hs-card");
  await expect(copy).toContainText("Signed by Practice Admin");
  await shot("summary-signed");
  await click("Log paper delivery");
  await fill("Private handoff note", "Private pickup reference");
  await approve(p, "Record handoff");
  await expect(page.locator(".hs-page")).toContainText("Private pickup reference");
  await click("Print copy");
  const print = page.locator("#work-paper");
  await expect(print).toContainText("Visit handout");
  await expect(print).not.toContainText(/Private|8500|\$85/);
  if (process.env.ENAMEL_EVIDENCE)
    await page.pdf({
      path: require("node:path").join(process.env.ENAMEL_EVIDENCE, "clinical-summary.pdf"),
      format: "Letter",
      printBackground: true,
    });
  await click("Close preview");
  await click("Correct");
  await fill("Private correction reason", "Private reason for change");
  await modal
    .getByRole("textbox", { name: "Message for the patient", exact: true })
    .fill("Updated visit summary");
  await click("Preview patient copy");
  await expect(preview).not.toContainText(/Private/);
  await approve(p, "Sign summary");
  await expect(copy).toContainText("Updated visit summary");
  await click("Previous version");
  await expect(button("Print copy")).toHaveCount(0);
  await expect(copy).toContainText("fictional");
  await click("Replacement");
  await click("Withdraw");
  await fill("Private withdrawal reason", "Copy withdrawn");
  await approve(p, "Confirm withdrawal");
  await expect(button("Print copy")).toHaveCount(0);
  await expect(page.locator(".hs-page")).toContainText("Withdrawn");
  await page.setViewportSize({ width: 375, height: 800 });
  await shot("summary-phone");
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(375);
  expect((await p.api("state")).clinical_summaries.map((s) => s.status)).toEqual([
    "superseded",
    "withdrawn",
  ]);
});
test("medical review availability, chart scope and concurrent changes before signing and printing", async ({
  page,
  practice: p,
}) => {
  const { click, modal, fill, button } = p;
  await click("Chart");
  await click("Health summary");
  await click("New summary");
  await expect(modal.getByLabel("Allergies", { exact: true })).toBeDisabled();
  await click("Cancel");
  const { prepare, removeVital } = await summaryFixture(p, page);
  await prepare();
  await page.evaluate(() => load());
  await click("New summary");
  await modal.getByLabel("Vital signs", { exact: true }).check();
  await fill("Message for the patient", "Visit overview.");
  await click("Preview patient copy");
  await expect(modal).toContainText("72 bpm");
  await removeVital();
  await modal.locator("[name=confirm]").check();
  await click("Sign summary");
  await expect(page.locator("#form-error")).toContainText("changed");
  await click("Cancel");
  await click("Print copy");
  await expect(page.locator("#notice")).toContainText("no longer current");
  await expect(page.locator("#work-paper")).not.toBeVisible();
  await page.locator("#patient-select").selectOption("4");
  await expect(button("Open summary")).toHaveCount(0);
  await expect(page.locator(".hs-page")).not.toContainText("Alex");
});
