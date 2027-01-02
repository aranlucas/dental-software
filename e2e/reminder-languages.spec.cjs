"use strict";
const { test, expect } = require("./practice.cjs");
async function start(page, p, unmatched = false) {
  const date = await page.evaluate(() => dayOffset(localDate(), 3));
  for (const [patient_id, hour, language] of [
    [1, 10, "Spanish"],
    [4, 11, unmatched ? "German" : "English"],
  ]) {
    await p.api("patients/" + patient_id, { language }, "PUT");
    await p.api("appointments", {
      patient_id,
      start: `${date}T${hour}:00`,
      end: `${date}T${hour}:30`,
      provider: "Dr. Morgan",
      operatory: "Room 1",
      reason: "Staff only",
    });
  }
  await page.evaluate(() => load());
  await p.click("Inbox");
  await p.click("Reminders");
  await p.click("New rule");
  await p.fill("Rule name", "Appointments in English and Spanish");
  await p.fill("Hours relative to event", "-96");
  await p.fill("Eligible for (hours)", "48");
  await p.modal.getByLabel(/Match the patient/).check();
  await p.click("Add Spanish example");
  const editor = p.modal.locator("#rem-languages");
  await expect(
    editor.getByRole("textbox", { name: "Translated message", exact: true }),
  ).toHaveValue(/Hola, \{first\}/);
  return {
    editor,
    confirm: editor.getByLabel(/I reviewed the default/),
    queue: page.locator(".reminders"),
  };
}
test("review translated wording, preview local dates, print, and publish personal messages in the selected languages", async ({
  page,
  practice: p,
  practiceURL,
}) => {
  const { editor, confirm, queue } = await start(page, p);
  await confirm.check();
  await p.fill("Subject", "Appointment at {practice}");
  await expect(confirm).not.toBeChecked();
  await confirm.check();
  await editor
    .getByRole("textbox", { name: "Translated subject", exact: true })
    .fill("Su cita en {practice}");
  await expect(confirm).not.toBeChecked();
  await confirm.check();
  await p.shot("reminder-language-editor");
  await p.save("Save rule");
  await expect(queue).toContainText("2 ready");
  await expect(queue).toContainText("Hola, Alex.");
  await expect(queue).toContainText("a las 10:00");
  await expect(queue).toContainText("Hi Jamie,");
  await expect(queue).not.toContainText("Staff only");
  await p.shot("reminder-languages");
  await p.click("Select ready");
  await p.click("Preview print");
  const papers = page.locator("#work-paper article");
  await expect(papers).toHaveCount(2);
  await expect(papers.first()).toHaveAttribute("lang", "es");
  await expect(papers.first()).toContainText("Su cita en");
  await expect(papers.first()).not.toContainText("English");
  await expect(papers.last()).toHaveAttribute("lang", "en");
  await page.evaluate(() => {
    window.print = () => (window.printed = true);
  });
  await p.click("Print");
  await expect.poll(() => page.evaluate(() => window.printed)).toBe(true);
  await p.click("Close preview");
  await p.click("Prepare selected");
  await expect(p.modal).toContainText("Matches preference");
  await p.modal.getByLabel(/I checked/).check();
  await p.save("Prepare batch");
  await expect(queue).toContainText("2 ready");
  await p.click("Select ready");
  await p.click("Review outcome");
  await p.modal.getByRole("combobox", { name: "Outcome", exact: true }).selectOption("portal");
  await p.fill("Internal outcome note", "Private note for desk");
  await p.modal.getByLabel(/I verified/).check();
  await p.save("Apply outcome");
  const { pass } = await p.api("portal/issue", {
    patient_id: 1,
    show_balance: false,
    form_ids: [],
  });
  await page.goto(practiceURL + "/portal.html");
  await p.fill("Patient pass", pass);
  await p.click("Open my portal");
  await expect(page.locator("#app")).toContainText("Su cita en");
  await expect(page.locator("#app")).not.toContainText(
    /Private note for desk|Jamie Chen|Matches preference/,
  );
});
test("an unmatched language can be held or visibly use the default, and a changed preference stops printing", async ({
  page,
  practice: p,
}) => {
  const { confirm, queue } = await start(page, p, true);
  await confirm.check();
  await p.save("Save rule");
  await expect(queue).toContainText("1 ready");
  await expect(queue).toContainText("No wording for this patient's language");
  await p.click("Rules");
  await queue.locator(".rem-language-review summary").click();
  await expect(queue.locator(".rem-language-review")).toContainText("Hold when unmatched");
  await p.click("Revise");
  await expect(
    p.modal.getByRole("textbox", { name: "Translated subject", exact: true }),
  ).toHaveValue("Confirme su cita");
  await p.modal.locator('[name="lang_fallback"]').selectOption("default");
  await p.modal.getByLabel(/I reviewed the default/).check();
  await p.save("Save rule");
  await expect(queue).toContainText("2 ready");
  await expect(queue).toContainText("No match for German · Using default");
  await p.click("Select ready");
  await p.click("Preview print");
  await page.evaluate(() => {
    window.print = () => (window.printed = true);
  });
  await p.api("patients/4", { language: "Español" }, "PUT");
  await p.click("Print");
  await expect(page.locator("#notice")).toContainText("reminders changed");
  expect(await page.evaluate(() => !!window.printed)).toBe(false);
  await expect(page.locator("#work-paper")).toBeHidden();
});
test("phone editing rejects ambiguous labels and makes removing language matching an explicit revision", async ({
  page,
  practice: p,
}) => {
  const { editor, confirm, queue } = await start(page, p);
  await page.setViewportSize({ width: 375, height: 812 });
  await p.click("Add language");
  const french = editor.locator(".rem-language-copy").last();
  await french.getByRole("textbox", { name: "Code", exact: true }).fill("fr");
  await french.getByRole("textbox", { name: "Patient label" }).fill("Français");
  const staff = french.getByRole("textbox", { name: "Staff label" });
  await staff.fill("Spanish");
  await french.getByRole("textbox", { name: "Translated subject" }).fill("Votre visite");
  await french
    .getByRole("textbox", { name: "Translated message" })
    .fill("Bonjour {first}, le {date}.");
  await confirm.check();
  await p.click("Save rule");
  await expect(page.locator("#form-error")).toContainText("identify only one");
  await staff.fill("French");
  await expect(confirm).not.toBeChecked();
  await french.scrollIntoViewIfNeeded();
  expect(await p.modal.evaluate((n) => n.scrollWidth - n.clientWidth)).toBeLessThan(2);
  await p.shot("reminder-languages-phone");
  await confirm.check();
  await p.save("Save rule");
  await expect(queue).toContainText("2 ready");
  await p.click("Rules");
  await p.click("Revise");
  await expect(p.modal.locator(".rem-language-copy")).toHaveCount(2);
  await p.button("Remove language").last().click();
  await expect(p.modal.locator(".rem-language-copy")).toHaveCount(1);
  await p.modal.getByLabel(/Match the patient/).uncheck();
  await expect(p.modal.locator(".rem-language-copy").first()).toBeHidden();
  await p.modal.getByLabel(/Remove language matching/).check();
  await p.save("Save rule");
  await expect(queue).toContainText("Hi Alex,");
  await expect(queue).not.toContainText("Hola, Alex.");
  const rules = (await p.api("state")).reminder_rules;
  expect(rules[0].language_profile.alternatives).toHaveLength(2);
  expect(rules[1].language_profile).toBeNull();
});
