const { test, expect } = require("./practice.cjs");
const { surgeryCase } = require("./surgery-fixture.cjs");
const prompt = "How did the patient leave?";
async function start(p, page) {
  const { time, base, at } = await surgeryCase(p, page, { started: true });
  await time(2, "recovery", "10:00");
  const r = await p.api("surgery/review", {
    ...base,
    revision: 3,
    action: "recovery_review",
    at: at("10:10"),
    assessment: {
      provider: "Dr. Demo",
      status: "handoff",
      observation: "Example",
      plan: "Return visit",
    },
    request_id: "recovery-review-01234",
  });
  await page.evaluate(() => load());
  return { r, at };
}
async function enter(p, at) {
  const { click, fill, modal } = p;
  await click("Record disposition");
  await fill("Departure time", at);
  await modal
    .getByRole("combobox", { name: "Disposition", exact: true })
    .selectOption("transferred");
  await fill("Responsible clinician", "Dr. Sample");
  await fill("Destination", "Example department");
  await fill("Condition at departure", "Fictional observation");
  await fill("Decision and basis", "Fictional discussion");
  await fill("Escort or transport", "Escort");
  await fill("Handoff and recipient", "Receiving team");
  await fill("Instructions and recipient", "Reviewed with patient");
  await fill("Follow-up plan", "Schedule a return visit");
  await modal.locator("[name=confirm]").check();
}
test("publish practice questions and preserve the selected review, clinician and answers after a correction", async ({
  practice,
  page,
}) => {
  const { click, modal, fill, save, api, shot } = practice;
  await click("Manage");
  await click("Surgical panels");
  await click("Set questions");
  await fill("One question per line", prompt + "\nAdditional notes <optional>");
  await modal.locator("[name=confirm]").check();
  await save("Publish questions");
  const { r, at } = await start(practice, page);
  await enter(practice, at("10:18"));
  await fill(prompt, "Example transport");
  await fill("Additional notes <optional>", "None recorded");
  await shot("operative-handoff");
  await save("Sign disposition");
  await expect(practice.button("Record disposition")).toHaveCount(0);
  const d = page.locator(".surgery-disposition");
  await expect(d).toContainText("Example transport");
  await expect(d).toContainText("Receiving team");
  await expect(d).toContainText(`#${r.id}`);
  await click("Correct disposition");
  await expect(modal.getByLabel(prompt)).toHaveValue("Example transport");
  await fill("Destination", "Revised department");
  await modal.locator("[name=reason]").fill("Checked destination");
  await modal.locator("[name=confirm]").check();
  await save("Sign correction");
  await expect(d).toContainText("Revised department");
  expect((await api("state")).surgery_cases[0].timing.departure.review_id).toBe(r.id);
  await click("Print surgical record");
  for (const word of [
    "Example department",
    "Revised department",
    "Checked destination",
    "Receiving team",
    "Example transport",
  ])
    await expect(page.locator("#work-paper")).toContainText(word);
});
test("a question list published during entry cannot silently change the signature", async ({
  practice,
  page,
}) => {
  const { api, click, modal } = practice;
  const { at } = await start(practice, page);
  await enter(practice, at("10:20"));
  await api("surgery/questions", {
    previous_id: null,
    questions: [prompt],
    confirm: true,
    request_id: "practice-questions-edit-001",
  });
  await click("Sign disposition");
  await expect(modal.locator("#form-error")).toContainText("Practice questions changed");
  await expect(modal.getByLabel("Destination")).toHaveValue("Example department");
  expect((await api("state")).surgery_events).toHaveLength(4);
});
