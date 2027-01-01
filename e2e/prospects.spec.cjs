"use strict";
const { test, expect } = require("./practice.cjs");
async function open(practice) {
  await practice.click("Inbox");
  await practice.click("Inquiries");
}
async function create(practice, existing = false) {
  const { click, fill, save, modal } = practice;
  await click("New inquiry");
  await fill("Full name", existing ? "Alex Rivera" : "Fictional Newcomer");
  await fill("Date of birth", existing ? "1990-04-12" : "1979-12-02");
  await fill("Phone", "202-555-0199");
  await fill("Email", "inquiry@example.test");
  await modal.locator("select[name=callback]").selectOption("phone");
  await modal.getByLabel(/This person requested/).check();
  await fill("What are they looking for?", "First visit");
  await fill("Preferred times", "Late mornings");
  await fill("Office note (optional)", "Private inquiry note");
  await modal.getByLabel(/I verified these contact/).check();
  await save("Save inquiry");
}
test("review a first call, coordinate a callback and atomically register a prospective chart and visit", async ({
  page,
  practice,
}) => {
  const { click, fill, save, shot, modal, api } = practice;
  await open(practice);
  await create(practice);
  await expect(page.locator(".inq-host")).toContainText("Fictional Newcomer");
  await click("Record attempt");
  await fill("Attempt note", "No reply to agreed call");
  await modal.getByLabel(/I reviewed this inquiry/).check();
  await save("Record attempt");
  await click("All inquiries");
  await expect(page.locator(".inq-host table")).toContainText("Attempted");
  await expect(page.locator(".inq-host table")).not.toContainText("Private inquiry note");
  await shot("inquiry-worklist");
  await click("Review");
  await click("Review registration");
  await expect(modal).toContainText("No matching name");
  await modal.locator("[name=choice]").selectOption("new");
  await modal.getByLabel(/Schedule a visit during/).check();
  const day = await page.evaluate(() => dayOffset(localDate(), 5));
  await fill("Visit start", `${day}T10:00`);
  await fill("Registration review note", "Verified details directly");
  await modal.getByLabel(/I checked the identity/).check();
  await save("Complete registration");
  const s = await api("state");
  const contact = s.patients.find((p) => p.name === "Fictional Newcomer");
  expect(contact.status).toBe("prospective");
  expect(contact.consent_text).toBe("unknown");
  expect(contact.notes).toBe("");
  expect(s.appointments.find((v) => v.patient_id === contact.id).start).toBe(`${day}T10:00`);
  await expect(page.locator(".inq-host")).toContainText("New chart");
  await click("Open visit");
  await expect(page.locator("#patient-select")).toHaveValue(String(contact.id));
  await expect(page.locator("#content")).toContainText("Fictional Newcomer");
});
test("revoke permission for outside contact and link a matching chart without changing contact details", async ({
  page,
  practice,
}) => {
  const { api, click, shot, save, fill, modal, button } = practice;
  const before = (await api("state")).patients[0];
  await open(practice);
  await page.setViewportSize({ width: 390, height: 840 });
  await create(practice, true);
  await click("Stop contact");
  await fill("Reason to stop", "Requested no more calls");
  await modal.getByLabel(/I reviewed this inquiry/).check();
  await save("Stop outbound contact");
  await expect(button("Record attempt")).toHaveCount(0);
  await click("Log conversation");
  await expect(modal.locator("[name=method] option")).toHaveCount(3);
  await button("Cancel", modal).click();
  await click("Review registration");
  await expect(modal).toContainText("1 possible match");
  const selection = modal.locator("select[name=choice]");
  await selection.selectOption("new");
  await expect(modal.getByLabel(/different person/)).toHaveAttribute("required", "");
  await selection.selectOption("1");
  await expect(modal.getByLabel(/different person/)).toBeHidden();
  expect(await modal.evaluate((e) => e.scrollWidth <= e.clientWidth)).toBe(true);
  await fill("Registration review note", "Confirmed existing identity");
  await modal.getByLabel(/I checked the identity/).check();
  await save("Complete registration");
  const s = await api("state");
  expect(s.patients[0]).toEqual(before);
  expect(s.patients.length).toBe(4);
  await expect(page.locator(".inq-host")).toContainText("Existing chart");
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
  await shot("inquiry-mobile");
  await click("Open chart");
  await expect(page.locator("#patient-select")).toHaveValue("1");
});
test("block chart creation when another desk registers a matching person during review", async ({
  page,
  practice,
}) => {
  const { api, click, modal, fill, button } = practice;
  await open(practice);
  await create(practice);
  await click("Review registration");
  await modal.locator("[name=choice]").selectOption("new");
  await fill("Registration review note", "Compared the available contacts");
  await modal.getByLabel(/I checked the identity/).check();
  await api("patients", { name: "Fictional Newcomer", dob: "1979-12-02" });
  await button("Complete registration", modal).click();
  await expect(modal.locator("#form-error")).toContainText("Review possible duplicates again");
  await button("Cancel", modal).click();
  await click("Review registration");
  await expect(modal).toContainText("1 possible match");
  expect((await api("state")).patients.length).toBe(5);
  await expect(page.locator(".inq-host")).toContainText("Fictional Newcomer");
});
