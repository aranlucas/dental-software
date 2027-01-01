"use strict";
const { test, expect } = require("./practice.cjs");
async function contact(api, patient_id, permissions) {
  return api("people/contacts", {
    patient_id,
    relative_id: 4,
    name: "Jamie Chen",
    phone: "555-0124",
    relationship: "Guardian",
    permissions,
    starts_on: "2020-01-01",
    source: "Fictional agreement",
    attest: true,
  });
}
async function directory(page, practice) {
  const { api, click } = practice;
  await contact(api, 1, ["scheduling", "guardian"]);
  const other = await contact(api, 7, ["billing"]);
  const { contacts } = await api("representatives/work");
  const r = contacts.find((x) => x.contact_id === other.id);
  await api("representatives/grant", {
    patient_id: 7,
    contact_id: r.contact_id,
    identity: r.identity,
    scopes: ["balance"],
    through: "2099-01-01",
    confirm: true,
    reference: "Fictional agreement only",
    request_id: "verified-guardian-sam-001",
  });
  await api("procedures/9/complete", {});
  await api("procedures/3/complete", {});
  await api("aftercare/sign", {
    patient_id: 1,
    patient_name: "Alex Rivera",
    procedure_ids: [3],
    prompt_ids: [],
    service_date: await page.evaluate(() => localDate()),
    title: "After your visit",
    language: "English",
    body: "These are fictional instructions.",
    request_id: "handout-for-guardian-01",
    confirm: true,
  });
  await page.evaluate(() => load());
  await click("Patients");
  await click("Representatives");
}
async function authorize(practice) {
  const { click, fill, modal, save } = practice;
  await click("Authorize");
  await expect(modal.getByLabel("View individual balance")).toHaveCount(0);
  for (const label of [
    "View selected visits",
    "Confirm shared visits",
    "Read selected instructions",
  ])
    await modal.getByLabel(label).check();
  await fill("Authorized through", "2099-01-01");
  await fill("Authorization reference", "Paper copy reviewed");
  await modal.getByLabel(/I verified both/).check();
  await save("Save authorization");
}
test("issue a limited multi-patient pass, confirm one visit and end access across the two charts", async ({
  page,
  practice,
  practiceURL,
}) => {
  const { api, click, shot, button, modal, save, fill } = practice;
  await directory(page, practice);
  await authorize(practice);
  await click("Prepare pass");
  const chooses = page.locator("#rep-choose");
  await chooses.getByLabel(/Dr. Morgan/).check();
  await chooses.getByLabel(/Allow confirmation/).check();
  await chooses.getByLabel(/After your visit/).check();
  await chooses.getByLabel("Share individual balance total").check();
  await shot("representative-choices");
  await click("Review pass");
  await expect(modal).toContainText("$85.00");
  await expect(modal).toContainText("These are fictional instructions.");
  await modal.getByLabel(/I verified the recipient/).check();
  await button("Issue representative pass", modal).click();
  const pass = page.locator("#portal-pass-dialog");
  await expect(pass).toContainText("Representative access · 2 people");
  const code = await pass.getByLabel("Patient pass").inputValue();
  await button("Done", pass).click();
  const kiosk = await page.context().newPage();
  const errors = [];
  kiosk.on("pageerror", (e) => errors.push(e.message));
  const press = (name) => kiosk.getByRole("button", { name, exact: true }).click();
  await kiosk.setViewportSize({ width: 390, height: 820 });
  await kiosk.goto(`${practiceURL}/portal.html`);
  await kiosk.getByLabel("Patient pass").fill(code);
  await press("Open my portal");
  const content = kiosk.locator("#app");
  await expect(content).toContainText("People on your pass");
  await expect(content).not.toContainText("$85.00");
  await expect(content).not.toContainText("fictional instructions");
  await expect(content).not.toContainText("Forms to complete");
  await press("View Alex Rivera");
  await expect(content).toContainText("These are fictional instructions.");
  await expect(content).not.toContainText("Sam Taylor");
  await expect(content).not.toContainText("Individual balance");
  await expect(content).not.toContainText("Confirm receipt");
  await expect(kiosk.getByRole("button", { name: "Check in" })).toHaveCount(0);
  await press("Confirm visit");
  await expect(kiosk.locator("#modal")).toContainText("Confirm for Alex Rivera?");
  await press("Confirm appointment");
  await expect(kiosk.locator("#status")).toContainText("Visit confirmed for Alex Rivera");
  expect((await api("state")).appointments[0].confirmation).toBe("confirmed");
  expect(await kiosk.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
  if (process.env.ENAMEL_EVIDENCE)
    await kiosk.screenshot({
      path: `${process.env.ENAMEL_EVIDENCE}/representative-mobile.png`,
      animations: "disabled",
    });
  await press("Back to people");
  await press("View Sam Taylor");
  await expect(content).toContainText("$85.00");
  await expect(content).not.toContainText("These are fictional instructions.");
  await expect(content).not.toContainText("Alex Rivera");
  await click("Revoke");
  await fill("Reason for revocation", "Permission withdrawn");
  await modal.getByLabel(/End this authorization/).check();
  await save("Revoke access");
  await expect(page.locator("#rep-panel")).toContainText("Revoked");
  await press("Refresh");
  await expect(kiosk.getByLabel("Patient pass")).toBeVisible();
  await expect(content).not.toContainText("Sam Taylor");
  await kiosk.close();
  expect(errors).toEqual([]);
});
test("review rejects a changed account total before issuing a representative pass", async ({
  page,
  practice,
}) => {
  const { api, click, button, modal } = practice;
  await directory(page, practice);
  await page.setViewportSize({ width: 390, height: 820 });
  await authorize(practice);
  await click("Prepare pass");
  await page.getByLabel("Share individual balance total").check();
  await click("Review pass");
  await expect(modal).toContainText("Sam Taylor");
  await expect(modal).not.toContainText("Alex Rivera");
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
  await api("ledger", {
    patient_id: 7,
    kind: "payment",
    amount_cents: -1000,
    service_date: await page.evaluate(() => localDate()),
    description: "Fictional partial payment",
    method: "cash",
  });
  await modal.getByLabel(/I verified the recipient/).check();
  await button("Issue representative pass", modal).click();
  await expect(modal.locator("#form-error")).toContainText("changed");
  await expect(page.locator("#portal-pass-dialog")).not.toBeVisible();
  await button("Cancel", modal).click();
  await click("Review pass");
  await expect(modal).toContainText("$75.00");
});
