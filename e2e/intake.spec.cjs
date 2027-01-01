"use strict";
const { test, expect } = require("./practice.cjs");
test("a patient submits health history and contact changes, then staff reconcile individual fields", async ({
  page,
  practice,
  practiceURL,
  context,
}) => {
  const { click, fill, api, shot, save, modal, button } = practice;
  const state = await api("state");
  await click("Inbox");
  await click("Patient portal");
  await click("Create patient pass");
  await modal.getByLabel(/Share current contact/).check();
  await modal.getByLabel(/Collect health history/).check();
  await click("Issue one-time pass");
  const pass = await page.getByLabel("Patient pass", { exact: true }).inputValue();
  const portal = await context.newPage(),
    errors = [];
  portal.on("pageerror", (e) => errors.push(e.message));
  await portal.setViewportSize({ width: 390, height: 844 });
  await portal.goto(practiceURL + "/portal.html");
  const touch = (label) => button(label, portal).click();
  await portal.getByLabel("Patient pass").fill(pass);
  await touch("Open my portal");
  await touch("Review contact details");
  const sign = async () => {
    await portal.getByLabel("Full name of signer").fill("Alex Rivera");
    await portal.getByRole("checkbox").check();
  };
  await portal.getByLabel("Primary phone").fill("555-0160");
  await portal.getByLabel("Email", { exact: true }).fill("example-entry@example.test");
  await portal.getByLabel("Permission for text messages").selectOption("no");
  await sign();
  await touch("Submit contact review");
  await expect(portal.locator("#app")).toContainText("Contact review received.");
  await touch("Complete health history");
  await portal.getByLabel("Allergies").fill("Example allergy");
  await portal.getByLabel("Health conditions").fill("Example response");
  await portal.getByLabel("Medications").fill("Fictional medication 1\nFictional medication 2");
  await sign();
  await touch("Send health history");
  await expect(portal.locator("#app")).toContainText("Health history sent");
  expect(await portal.evaluate(() => document.body.scrollWidth)).toBeLessThanOrEqual(390);
  await touch("Finish & sign out");
  await portal.close();
  expect(errors).toEqual([]);
  const after = (await api("state")).patients[0];
  expect(after.phone).toBe(state.patients[0].phone);
  expect(after.consent_text).toBe("no");
  await click("Done");
  await click("Intake review");
  await click("Refresh");
  await click("Review contact");
  await modal.getByLabel("Apply Primary phone").check();
  await fill("Reason for any declined changes", "Need to verify email");
  await modal.getByLabel(/I reviewed the current contact/).check();
  await shot("contact-update");
  await save("Apply review");
  await click("Review health");
  for (const kind of ["Allergies", "Medications", "Health conditions"]) {
    const area = modal.locator(".ik-review").filter({ hasText: kind });
    await button("Use response", area).click();
  }
  await expect(modal.getByLabel("Reviewed medications")).toHaveValue(
    "Fictional medication 1\nFictional medication 2",
  );
  await fill("Reviewed allergies", "Verified example");
  await fill("Review summary", "Discussed at visit");
  await modal.getByRole("checkbox").check();
  await shot("health-intake");
  await save("Record health review");
  const result = await api("state");
  expect(result.patients[0].phone).toBe("555-0160");
  expect(result.patients[0].email).toBe(state.patients[0].email);
  expect(result.health_reviews[0].allergies).toBe("Verified example");
  expect(result.health_intakes[0].report.allergies).toBe("Example allergy");
  await click("Open health review");
  await expect(page.locator("#content")).toContainText("Verified example");
});
