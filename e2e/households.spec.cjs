"use strict";
const { test, expect } = require("./practice.cjs");
const first = (p, i = 0) => p.locator("fieldset.hh-card").nth(i);
async function enter(page, index, given, surname, dob) {
  const box = first(page, index);
  await box.getByLabel("Given name").fill(given);
  await box.getByLabel("Surname").fill(surname);
  await box.getByLabel("Date of birth").fill(dob);
}
test("register three people with a guarantor in the middle and independent phone and address choices", async ({
  page,
  practice: p,
}) => {
  const { click, fill, api, modal, save, shot } = p;
  await click("Patients");
  await click("Add household");
  await fill("Household phone", "202-555-0167");
  await fill("Street address", "15 Demo Avenue");
  await enter(page, 0, "Sky", "Lake", "2010-05-30");
  await first(page).getByLabel("Use household phone").check();
  await enter(page, 1, "Lee", "Lake", "1980-03-22");
  await page.locator("#hh-common [name=head]").selectOption("new-1");
  await click("Add another person");
  await expect(first(page, 2).getByLabel("Surname")).toHaveValue("Lake");
  await enter(page, 2, "Kai", "Lake", "1990-04-26");
  await first(page, 2).getByLabel("Use household address").uncheck();
  await first(page, 2).getByLabel("Individual phone").fill("2025550146");
  await click("Review registration");
  await expect(page.locator(".hh-content")).toContainText("Guarantor Lee Lake");
  await shot("household-preview");
  expect((await api("state")).patients).toHaveLength(4);
  await click("Change details");
  await expect(first(page, 2).getByLabel("Individual phone")).toHaveValue("2025550146");
  await click("Review registration");
  await click("Confirm registration");
  await modal.locator("[name=confirm]").check();
  await save("Create charts");
  const people = (await api("state")).patients;
  const lee = people.find((r) => r.first_name === "Lee");
  expect(lee.guarantor_id).toBeNull();
  expect(people.find((p) => p.first_name === "Sky")).toMatchObject({
    guarantor_id: lee.id,
    phone: "202-555-0167",
    address: "15 Demo Avenue",
    consent_text: "unknown",
  });
  expect(people.find((p) => p.first_name === "Kai")).toMatchObject({
    guarantor_id: lee.id,
    phone: "2025550146",
    address: "",
  });
  await click("View household");
  await expect(page.locator("#patient-select")).toHaveValue(String(lee.id));
  await expect(page.locator(".hh-content tbody tr")).toHaveCount(3);
});
test("hold a stale registration for an existing family and book the right new patient from a phone", async ({
  page,
  practice: p,
}) => {
  await p.click("Patients");
  await p.click("Households");
  await p.click("Add family members");
  await page.setViewportSize({ width: 375, height: 730 });
  await expect(page.locator("#hh-common [name=use_current]")).toBeChecked();
  await enter(page, 0, "Ari", "Rivera", "2000-07-11");
  await first(page).getByLabel("Use household phone").check();
  await p.shot("mobile-household");
  expect(
    await page.evaluate(() => document.documentElement.scrollWidth - innerWidth),
  ).toBeLessThanOrEqual(1);
  await p.click("Review registration");
  await expect(page.locator(".hh-content")).toContainText("202-555-0110");
  await p.click("Confirm registration");
  await p.modal.locator("[name=confirm]").check();
  await p.api("patients/1", { phone: "2025550134" }, "PUT");
  await p.button("Create charts", p.modal).click();
  await expect(p.modal.locator("#form-error")).toContainText("changed");
  await page.keyboard.press("Escape");
  await p.click("Change details");
  await expect(first(page).getByLabel("Given name")).toHaveValue("Ari");
  await p.click("Review registration");
  await expect(page.locator(".hh-content")).toContainText("2025550134");
  await p.click("Confirm registration");
  await p.modal.locator("[name=confirm]").check();
  await p.save("Create charts");
  await p.click("Schedule visit");
  const who = (await p.api("state")).patients.find((r) => r.name === "Ari Rivera");
  await expect(p.modal.locator("[name=patient_id]")).toHaveValue(String(who.id));
});
test("verify matching names before adding a separate patient chart", async ({
  page,
  practice: p,
}) => {
  await p.click("Patients");
  await p.click("Households");
  await p.click("Add family members");
  await enter(page, 0, "Jamie", "Chen", "1994-10-01");
  await p.click("Review registration");
  await expect(page.locator(".hh-content")).toContainText("Check for existing charts");
  await p.click("Confirm registration");
  const evidence = p.modal.locator("[name=check_0]");
  await expect(evidence).toHaveAttribute("required", "");
  await evidence.fill("Different people verified");
  await p.modal.locator("[name=confirm]").check();
  await p.save("Create charts");
  await expect(page.locator(".hh-content")).toContainText("Registration saved");
  expect((await p.api("state")).patients.filter((p) => p.name === "Jamie Chen")).toHaveLength(2);
});
