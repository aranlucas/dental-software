"use strict";
const { test, expect } = require("./practice.cjs");
test("publish a letter, review personalized text and keep the prepared copy after withdrawal", async ({
  page,
  practice,
}) => {
  const { api, click, modal, save, shot, button } = practice;
  await api("patients/1", { preferred_name: "<A> {phone}" }, "PUT");
  await api("office/profile", {
    name: "West Demo",
    last_id: null,
    phone: "555-0152",
    address: "31 Test St",
    show_letterhead: true,
    footer: "Practice footer",
  });
  await page.evaluate(() => load());
  await click("Manage");
  await click("Letter templates");
  await click("New template");
  await modal.getByLabel("Template name").fill("Coming visit");
  await modal.getByLabel("Letter subject").fill("Visit for {name}");
  await modal.getByLabel("Letter body").fill("Dear {greeting},\nAppointment at ");
  await modal.getByLabel("Personalize with").selectOption("appointment_time");
  await click("Insert field");
  await expect(modal.getByLabel("Letter body")).toHaveValue(
    "Dear {greeting},\nAppointment at {appointment_time}",
  );
  await modal.getByLabel("Purpose").selectOption("appointment");
  await modal.getByRole("checkbox").check();
  await save("Publish template");
  await click("Patients");
  await click("Letters");
  await click("Write letter");
  await modal
    .getByRole("combobox", { name: "Template", exact: true })
    .selectOption({ label: "Coming visit · v1" });
  await click("Preview letters");
  const review = modal.locator("#corr-preview");
  await expect(review).toContainText("Dear <A> {phone}");
  await expect(review).toContainText("Appointment at 09:00");
  await expect(review).toContainText("Practice footer");
  await modal.getByLabel("Letter subject").fill("Revised visit");
  await expect(review).toBeEmpty();
  await click("Preview letters");
  await expect(review).toContainText("Personalized wording");
  await review.getByLabel(/I reviewed the recipients/).check();
  await shot("letter-personal");
  await save("Save prepared copies");
  await click("Print letter");
  const paper = page.locator("#work-paper");
  await expect(paper.getByText("West Demo", { exact: true })).toHaveCount(1);
  await expect(paper).toContainText("Revised visit");
  await expect(paper).not.toContainText("penicillin");
  await expect(paper.locator(".corr-copy a")).toHaveCount(0);
  await click("Close preview");
  await api("appointments/2/edit", {
    status: "cancelled",
    expected_appointment: (await api("state")).appointments[0],
  });
  await click("Print letter");
  await expect(page.locator("#notice")).toContainText("No upcoming scheduled appointment");
  await click("Withdraw copy");
  await modal.getByLabel("Withdrawal reason").fill("Schedule changed");
  await modal.getByRole("checkbox").check();
  await save("Withdraw letters");
  await expect(page.locator("#content")).toContainText("Withdrawn");
  await expect(button("Print letter")).toHaveCount(0);
  expect((await api("state")).communications).toHaveLength(0);
});
test("merge a patient list, exclude missing addresses and log delivery only for reviewed recipients", async ({
  page,
  practice,
}) => {
  const { api, click, modal, save, shot } = practice;
  for (const id of [1, 4])
    await api(
      "patients/" + id,
      { address: `${id} Example Way`, city: "Testville", region: "OR", postal_code: "97000" },
      "PUT",
    );
  await page.evaluate(() => load());
  await click("Patients");
  await click("Patient lists");
  await click("Show matches");
  const root = page.locator("#pl-page");
  await root.getByRole("button", { name: "Select page" }).click();
  await click("Prepare letters");
  await modal.getByLabel("Letter subject").fill("Welcome {name}");
  await modal.getByLabel("Letter body").fill("Hello {greeting},\nWelcome to the practice.");
  await click("Preview letters");
  await expect(modal).toContainText("2 ready · 2 excluded");
  await click("Select all ready letters");
  await modal.getByLabel(/I reviewed the recipients/).check();
  await save("Save prepared copies");
  const board = page.locator("#corr-board");
  await expect(board).toContainText("Welcome Jamie Chen");
  await expect(board).not.toContainText("Robin Patel");
  await click("Select prepared");
  await click("Print selected");
  const sheets = page.locator("#work-paper .corr-sheet");
  await expect(sheets).toHaveCount(2);
  await expect(sheets.first()).toContainText("Example Way");
  await shot("letter-batch");
  await click("Close preview");
  await board.getByLabel("Select Jamie Chen #4").uncheck();
  await click("Record selected deliveries");
  await expect(modal).not.toContainText("Jamie Chen");
  await modal.getByLabel("Delivery note").fill("Fictional mail log");
  await modal.getByRole("checkbox").check();
  await save("Record delivery");
  const s = await api("state");
  expect(s.communications.map((x) => x.patient_id)).toEqual([1]);
  expect(s.patient_letters).toHaveLength(2);
  await page.setViewportSize({ width: 390, height: 840 });
  await board.getByLabel("Select Jamie Chen #4").scrollIntoViewIfNeeded();
  await shot("letter-small");
  expect(await board.evaluate((el) => el.scrollWidth <= el.clientWidth + 1)).toBe(true);
});
