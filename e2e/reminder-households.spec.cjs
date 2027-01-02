"use strict";
const { test, expect } = require("./practice.cjs");
const shared = "family@fictional.example";
async function family(page, p) {
  const [today, date] = await page.evaluate(() => [localDate(), dayOffset(localDate(), 3)]);
  for (const [patient_id, h] of [
    [1, 11],
    [4, 10],
  ]) {
    await p.api(
      "patients/" + patient_id,
      {
        guarantor_id: patient_id === 1 ? null : 1,
        email: shared,
        language: patient_id === 1 ? "Spanish" : "es",
      },
      "PUT",
    );
    await p.api("appointments", {
      patient_id,
      start: `${date}T${h}:00`,
      end: `${date}T${h}:30`,
      provider: "Dr. Morgan",
      operatory: "Room 1",
      reason: "Internal reason",
    });
  }
  const contact = await p.api("people/contacts", {
    patient_id: 4,
    relative_id: 1,
    name: "Alex Rivera",
    email: shared,
    relationship: "Family",
    phone: "202-555-0110",
    permissions: ["scheduling"],
    attest: true,
    starts_on: today,
    source: "Fictional office form",
  });
  await page.evaluate(() => load());
  await p.click("Inbox");
  await p.click("Reminders");
  return { date, contact };
}
async function permission(page, p, date, pid) {
  await page.locator("#patient-select").selectOption(String(pid));
  await p.click("Reminder preferences");
  const box = p.modal.locator(".rh-settings");
  await box.locator("summary").click();
  await box.getByLabel(/Email · family/).check();
  const agree = box.getByLabel(/I confirmed permission/);
  await agree.check();
  await box.getByLabel("Household permission through").fill(date);
  await expect(agree).not.toBeChecked();
  await agree.check();
  await p.fill("Source of these choices", "Signed permission for this chart");
  await p.modal.getByLabel(/I verified this patient/).check();
  if (pid === 4) await p.shot("rh-settings");
  await p.save("Save preferences");
}
async function prepared(page, p, all = true) {
  const { contact, date } = await family(page, p);
  if (all) await permission(page, p, date, 1);
  await permission(page, p, date, 4);
  await p.click("New rule");
  await p.fill("Rule name", "Shared office date");
  await p.modal
    .getByRole("combobox", { name: "Delivery channel", exact: true })
    .selectOption("email");
  await p.fill("Hours relative to event", "-96");
  await p.fill("Eligible for (hours)", "48");
  await p.modal.getByLabel(/Match the patient/).check();
  await p.click("Add Spanish example");
  await p.modal
    .locator("#rem-languages")
    .getByRole("textbox", { name: "Translated subject", exact: true })
    .fill("Sus citas");
  await p.modal.getByLabel(/I reviewed the default/).check();
  await p.save("Save rule");
  const list = page.locator(".reminders");
  await expect(list).toContainText("2 ready");
  await p.click("Select ready");
  await p.click("Prepare selected");
  await p.modal.getByLabel(/I checked/).check();
  await p.save("Prepare batch");
  await expect(list).toContainText("Batch #");
  await p.click("Select ready");
  await p.click("Combine reminders");
  return { contact, paper: page.locator("#work-paper"), list };
}
test("verify same-day household consent, review in the chosen language and record outside contact once per chart", async ({
  page,
  practice: p,
}) => {
  const { paper, list } = await prepared(page, p);
  await expect(paper).toBeVisible();
  await expect(paper.locator("article section")).toHaveAttribute("lang", "es");
  await expect(paper).toContainText("Sus citas");
  await expect(paper.locator(".rem-letter")).toHaveText(/Hola, Jamie.+Hola, Alex/s);
  await expect(paper).not.toContainText("Internal reason");
  await p.shot("rh-review");
  const ready = page.waitForEvent("download");
  await p.click("Export message");
  const csv = await ready;
  expect(csv.suggestedFilename()).toContain("household-reminder");
  const content = await require("node:fs/promises").readFile(await csv.path(), "utf8");
  expect(content).toContain(shared);
  expect(content).toContain("Hola, Jamie.");
  expect(content).toContain("Hola, Alex.");
  expect(content).not.toContain("Internal reason");
  await page.setViewportSize({ width: 375, height: 836 });
  await p.shot("rh-phone");
  expect(await paper.evaluate((node) => node.scrollWidth - node.clientWidth)).toBeLessThanOrEqual(
    1,
  );
  await p.click("Record outside contact");
  await p.fill("Internal outcome note", "Fictional desk outcome");
  await p.modal.getByLabel(/I contacted this guarantor/).check();
  await p.save("Record contact");
  await page.setViewportSize({ width: 1280, height: 840 });
  await expect(list).toContainText("No reminders awaiting action");
  await p.click("History");
  await expect(list).toContainText("recorded");

  await list.locator(".rh-log summary").first().click();
  await expect(list.locator(".rh-log[open]")).toContainText("Fictional desk outcome");
  await list.getByLabel("Only Jamie Chen").check();
  await expect(list.locator(".rh-log")).toHaveCount(0);
  await expect(list).not.toContainText("Fictional desk outcome");
  const state = await p.api("state");
  expect(state.household_reminder_receipts).toHaveLength(1);
  expect(state.communications).toHaveLength(2);
  expect(JSON.stringify(state.communications)).not.toContain("Fictional desk outcome");
  expect(state.communications.find((m) => m.patient_id === 4).body).not.toContain("Alex");
  expect(state.communications.find((m) => m.patient_id === 1).body).not.toContain("Jamie");
  expect(state.appointments.every((v) => v.confirmation === "unconfirmed")).toBe(true);
});
test("recheck the linked scheduling contact when printing a combined reminder", async ({
  page,
  practice: p,
}) => {
  const { contact, paper } = await prepared(page, p);
  await expect(paper).toBeVisible();
  await page.evaluate(() => {
    window.print = () => (window.printed = true);
  });
  await p.api(`people/contacts/${contact.id}/revoke`, {
    revision: 1,
    patient_id: 4,
    reason: "No longer authorized",
  });
  await p.click("Print");
  await expect(paper).not.toBeVisible();
  await expect(page.locator("#notice")).toContainText(/linked scheduling permission/);
  expect(await page.evaluate(() => !!window.printed)).toBe(false);
  expect((await p.api("state")).communications).toEqual([]);
});
test("a shared address without the guarantor's explicit permission leaves individual drafts available", async ({
  page,
  practice: p,
}) => {
  const { paper, list } = await prepared(page, p, false);
  await expect(page.locator("#notice")).toContainText(/permission for every selected patient/);
  await expect(paper).toBeHidden();
  await expect(list).toContainText("2 selected");
  await p.click("Preview print");
  await expect(paper.locator("article")).toHaveCount(2);
  await p.click("Close preview");
});
