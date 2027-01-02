"use strict";
const { test, expect } = require("./practice.cjs");
async function setup(page, practice) {
  const template = await practice.api("form-templates/create", {
    title: "Visit discussion",
    kind: "consent",
    body: "Review the example treatment information.",
    fields: [
      { key: "questions", label: "Questions for the practice", type: "text", required: false },
    ],
  });
  await page.evaluate(() => load());
  await practice.click("Forms");
  await practice.click("Consents");
  return template;
}
async function create(page, practice) {
  const { click, modal, save, shot } = practice;
  await click("Prepare consent");
  await modal.getByRole("checkbox", { name: /DEMO-EXAM/ }).check();
  await click("Preview consent");
  const review = modal.locator(".care-consent-review");
  await expect(review).toContainText("Visit discussion");
  const witness = modal.getByRole("checkbox", { name: /Request a separate witness/ });
  await witness.check();
  await expect(review).toHaveCount(0);
  await click("Preview consent");
  await expect(review).toContainText("Provider and witness requested");
  await modal.getByRole("checkbox", { name: /I verified the patient/ }).check();
  await shot("consent-preview");
  await save("Create unsigned consent");
  await expect(page.locator("#content")).toContainText("DEMO-EXAM");
}
test("review a service-specific consent, sign on a phone and check that only the selected treatment is shown", async ({
  page,
  practice,
  practiceURL,
}) => {
  const { click, api, fill, shot } = practice;
  await setup(page, practice);
  await create(page, practice);
  const f = (await api("state")).patient_forms.at(-1);
  await click("Offer to patient");
  await expect(practice.modal.getByRole("checkbox", { name: /Visit discussion/ })).toBeChecked();
  await click("Issue one-time pass");
  const pass = await page.getByLabel("Patient pass", { exact: true }).inputValue();
  await page.goto(practiceURL + "/portal.html");
  await page.setViewportSize({ width: 390, height: 844 });
  await fill("Patient pass", pass);
  await click("Open my portal");
  await click("Review form");
  await expect(page.locator(".care-agreement")).toContainText("DEMO-EXAM");
  await expect(page.locator("#fields")).not.toContainText("$85");
  await shot("consent-scope-phone");
  await fill("Your full name", "Alex Rivera");
  await page.getByRole("checkbox", { name: /I reviewed the form/ }).check();
  await click("Sign & submit");
  await click("View signed form");
  await expect(page.locator(".signed-form-copy .care-agreement")).toContainText("DEMO-EXAM");
  const state = await api("state");
  expect(state.patient_forms.at(-1).consent).toEqual(f.consent);
  expect(state.patient_forms.at(-1).status).toBe("final");
  expect(state.ledger).toHaveLength(0);
});
test("the desk can inspect and retire an unsigned request without accepting care", async ({
  page,
  practice,
}) => {
  const { click, api, fill, save, shot } = practice;
  await setup(page, practice);
  await page.setViewportSize({ width: 375, height: 812 });
  await create(page, practice);
  await shot("consent-list-phone");
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(375);
  await click("Open consent");
  await expect(page.locator("#content .care-agreement")).toContainText("DEMO-EXAM");
  await click("Back to forms");
  await click("Consents");
  await click("Close draft");
  await fill("Reason for closing", "Changed visit");
  await practice.modal.getByRole("checkbox", { name: /Keep this draft/ }).check();
  await save("Close unsigned form");
  await expect(page.locator("#content")).toContainText("Changed visit");
  await expect(practice.button("Offer to patient")).toHaveCount(0);
  await click("Open consent");
  await expect(practice.button("Review and attest")).toHaveCount(0);
  expect((await api("state")).procedures[0].status).toBe("planned");
});
test("a revised template between preview and submission leaves the consent unsigned and unissued", async ({
  page,
  practice,
}) => {
  const tpl = await setup(page, practice);
  await practice.click("Prepare consent");
  await practice.modal.getByRole("checkbox", { name: /DEMO-EXAM/ }).check();
  await practice.click("Preview consent");
  await practice.modal.getByRole("checkbox", { name: /I verified the patient/ }).check();
  await practice.api(`form-templates/${tpl.id}/versions`, {
    revision: 1,
    kind: "consent",
    title: "Changed wording",
    body: "A different agreement.",
    fields: [],
  });
  await practice.click("Create unsigned consent");
  await expect(page.locator("#form-error")).toContainText("preview changed");
  await expect(practice.modal.getByRole("checkbox", { name: /DEMO-EXAM/ })).toBeChecked();
  expect((await practice.api("state")).patient_forms).toHaveLength(0);
  await practice.click("Preview consent");
  await expect(practice.modal.locator(".care-consent-review")).toContainText("Changed wording");
  await expect(
    practice.modal.getByRole("checkbox", { name: /I verified the patient/ }),
  ).not.toBeChecked();
});
