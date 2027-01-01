const { test, expect } = require("./practice.cjs");
async function start(page, practice) {
  const { click, fill, save, modal } = practice;
  const when = await page.evaluate(() => ({
    today: localDate(),
    before: dayOffset(localDate(), -42),
    next: dayOffset(localDate(), 28),
    end: dayOffset(localDate(), 360),
  }));
  await click("Chart");
  await click("Orthodontics");
  await click("Start case");
  await fill("Case title", "Rivera · Phase 1");
  await modal.getByRole("combobox", { name: "Stage" }).selectOption("active");
  await fill("Plan date", when.before);
  await fill("Treating provider", "Dr. Morgan");
  await fill("Appliance or system", "Demo aligners");
  await fill("Planned visits", "10");
  await fill("Expected end", when.end);
  await fill("Follow-up date", when.today);
  await fill("Goals and plan", "Fictional plan <visible>");
  await fill("Reason for this plan", "Transfer");
  await modal.getByRole("checkbox").check();
  await save("Sign initial plan");
  return when;
}
test("sign a visit card, correct the record, review its sources and schedule a follow-up", async ({
  page,
  practice,
}) => {
  const { click, fill, api, save, modal, shot } = practice;
  const when = await start(page, practice);
  await click("Practice cases");
  await page.getByRole("combobox", { name: "Follow-up" }).selectOption("due");
  await expect(page.locator("#ortho-results")).toContainText("Due today");
  await click("Open case");
  await click("Add visit");
  await modal.getByRole("combobox", { name: "Visit type" }).selectOption("aligners");
  await fill("Current tray", "3");
  await fill("Total trays", "12");
  await fill("Upper arch or wire", "Example upper");
  await fill("Visit notes", "Example fictional notes.");
  await fill("Next steps", "Review at the next visit");
  await fill("Follow-up date", when.next);
  await modal.getByRole("combobox", { name: "Appointment on visit date" }).selectOption("2");
  await modal.getByRole("combobox", { name: "Linked procedure" }).selectOption("3");
  await modal.getByRole("checkbox").check();
  await save("Sign card");
  await expect(page.locator(".ortho-top")).toContainText("In 28 days");
  await expect(page.locator(".ortho-card")).toContainText("Tray · 3 / 12");
  await shot("ortho-active");
  await click("Correct");
  await modal.getByRole("textbox", { name: "Visit notes", exact: true }).fill("New wording");
  await fill("Reason for correction", "Spelling");
  await modal.getByRole("checkbox").check();
  await save("Sign correction");
  await expect(page.locator(".ortho-card")).toContainText("New wording");
  await expect(page.locator(".ortho-card")).not.toContainText("Example fictional notes.");
  await click("Print case");
  const paper = page.locator("#work-paper");
  for (const s of [
    "New wording",
    "Example fictional notes.",
    "Replaced",
    "DEMO-EXAM",
    "Fictional plan <visible>",
  ])
    await expect(paper).toContainText(s);
  await click("Close preview");
  const [report] = await Promise.all([page.waitForEvent("download"), click("Export visits")]);
  expect(report.suggestedFilename()).toMatch(/enamel-ortho-case-\d+\.csv/);
  await click("Practice cases");
  await expect(page.locator("#ortho-results")).toContainText("No cases match");
  await page.getByRole("combobox", { name: "Follow-up" }).selectOption("");
  await click("Open case");
  await click("Schedule follow-up");
  await expect(modal.locator("[name=start]")).toHaveValue(`${when.next}T09:00`);
  await expect(modal.locator("[name=patient_id]")).toHaveValue("1");
  await expect(modal.locator("[name=reason]")).toHaveValue("Orthodontic follow-up");
  await click("Cancel");
  const snapshot = await api("state");
  expect(snapshot.ortho_visits).toHaveLength(2);
  expect(snapshot.ledger).toEqual([]);
});
test("voiding removes a visit from progress, preserve the closed case when starting another", async ({
  page,
  practice,
}) => {
  const { click, fill, save, modal, shot } = practice;
  await start(page, practice);
  await click("Add visit");
  await fill("Visit notes", "Example notes");
  await modal.getByRole("checkbox").check();
  await save("Sign card");
  await page.setViewportSize({ width: 390, height: 844 });
  await shot("ortho-mobile");
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth)).toBe(
    true,
  );
  await click("Void");
  await fill("Reason for voiding", "Test entry");
  await modal.getByRole("checkbox").check();
  await save("Void card");
  await expect(page.locator(".ortho-top")).toContainText("0 of 10");
  await expect(page.locator(".ortho-top")).toContainText("Due today");
  await click("Update plan");
  await modal.getByRole("combobox", { name: "Stage" }).selectOption("completed");
  await expect(modal.locator("[name=next_date]")).toBeDisabled();
  await fill("Reason for this plan", "Completed per record");
  await modal.getByRole("checkbox").check();
  await save("Sign plan update");
  await expect(page.locator(".ortho-top")).toContainText("Completed");
  await click("Start case");
  await fill("Case title", "Second case");
  await fill("Treating provider", "Dr. Example");
  await fill("Appliance or system", "Review");
  await fill("Goals and plan", "Consultation");
  await fill("Reason for this plan", "New consultation");
  await modal.getByRole("checkbox").check();
  await save("Sign initial plan");
  await expect(page.locator(".ortho-top")).toContainText("Second case");
  await page.getByRole("combobox", { name: "Patient cases" }).selectOption({ index: 1 });
  await expect(page.locator(".ortho-top")).toContainText("Completed");
  await expect(page.locator(".ortho-history")).toContainText("Voided");
});
