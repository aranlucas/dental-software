"use strict";
const { test, expect } = require("./practice.cjs"),
  { fakeSpeech, speak } = require("./speech.cjs");
async function openExam({ click, modal, fill, save }) {
  await click("Chart");
  await click("Exams & health");
  await click("Review health history");
  await fill("Allergies and reactions", "Fictional history");
  await fill("Current medications", "Unknown");
  await fill("Medical conditions", "Unknown");
  await save("Save review");
  await click("New exam");
  await modal.getByLabel("Subjective · patient concerns").fill("Already entered.");
  await modal.getByLabel(/I reviewed this examination/).check();
  await click("Dictate or paste text");
}
test("separate a labeled transcript, verify existing text, clear attestation and sign the exam independently", async ({
  page,
  practice: p,
}) => {
  await openExam(p);
  const panel = page.locator("#dictation"),
    insert = p.button("Insert reviewed text", panel),
    review = panel.getByLabel(/I checked each/);
  await panel.locator(".dict-split summary").click();
  await panel.getByLabel("Section text").fill("No label\nSubjective: Demo");
  await p.click("Separate by heading");
  await expect(panel.getByRole("alert")).toContainText("full section heading");
  await expect(insert).toBeDisabled();
  await panel
    .getByLabel("Section text")
    .fill(
      "Objective: Test <script>alert(1)</script>\nSubjective: Additional question\nAssessment: Review only\nPlan: Return",
    );
  await p.click("Separate by heading");
  await expect(panel.locator(".dict-before")).toHaveText("Already entered.");
  await expect(panel.locator(".dict-after")).toHaveCount(4);
  await expect(panel.locator("script")).toHaveCount(0);
  expect((await p.api("state")).examinations).toHaveLength(0);
  await review.check();
  await p.button("Plan", panel).click();
  await expect(review).not.toBeChecked();
  await panel.getByLabel("Text to add").fill("Discuss options");
  await p.shot("dictation-review");
  await review.check();
  await insert.click();
  await expect(panel).toHaveCount(0);
  await expect(p.modal.getByLabel(/I reviewed this examination/)).not.toBeChecked();
  await expect(p.modal.getByLabel("Subjective · patient concerns")).toHaveValue(
    "Already entered.\nAdditional question",
  );
  await expect(p.modal.getByLabel("Plan", { exact: true })).toHaveValue("Discuss options");
  await p.modal.getByLabel(/I reviewed this examination/).check();
  await p.save("Sign exam");
  const exam = (await p.api("state")).examinations[0];
  expect(exam).toMatchObject({
    assessment: "Review only",
    plan: "Discuss options",
    objective: "Test <script>alert(1)</script>",
  });
});
test("stage final dictation for a free text prompt and note body, leaving choice prompts and signatures untouched", async ({
  page,
  practice: p,
}) => {
  await fakeSpeech(page);
  await p.click("Chart");
  await p.click("Progress notes");
  await p.click("Note templates");
  await p.click("New note template");
  await p.fill("Template title", "Review form");
  await p.fill("Prompt label", "Patient concerns");
  await p.click("Add prompt");
  const last = p.modal.locator(".pn-pattern").last();
  await last.getByLabel("Prompt label").fill("Return requested");
  await last.getByLabel("Response style").selectOption("yes_no");
  await p.modal.getByLabel(/I reviewed these defaults/).check();
  await p.save("Publish template");
  await p.click("Progress notes");
  await p.click("New progress note");
  await p.modal.getByLabel("Note template").selectOption({ label: "Review form · v1" });
  await p.modal.getByLabel("Linked visit").selectOption("2");
  await p.click("Dictate or paste text");
  const panel = page.locator("#dictation");
  await expect(panel.locator("[name=destination] option")).toHaveCount(2);
  await p.click("Start listening");
  await expect(panel.locator("[data-mic-status]")).toContainText("Listening");
  expect(await page.evaluate(() => simulatedSpeech.settings.quality)).toBe("dictation");
  await speak(
    page,
    "Fictional initial review.",
    "Wrong phrase.",
    "Undo phrase.",
    "Next section.",
    "Check in later.",
    "Pause dictation.",
  );
  await expect(panel.getByLabel("Text to add")).toHaveValue("Check in later.");
  await expect(panel.locator(".dict-after")).toHaveCount(2);
  await expect(panel).not.toContainText("Wrong phrase");
  await panel.getByLabel(/I checked each/).check();
  await p.click("Insert reviewed text");
  await expect(p.modal.getByLabel("Patient concerns")).toHaveValue("Check in later.");
  await expect(p.modal.getByLabel("Note text")).toHaveValue("Fictional initial review.");
  await expect(p.modal.getByLabel("Return requested")).toHaveValue("");
  await p.save("Save draft");
  const draft = (await p.api("state")).note_drafts.at(-1);
  expect(draft.content.body).toEqual("Fictional initial review.");
  expect(draft.content.answers[0]).toEqual("Check in later.");
  expect(JSON.stringify(draft)).not.toContain("Wrong phrase");
});
test("discard abandoned transcript on a changed patient, preserve the original form after cancellation, and bound phone layout", async ({
  page,
  practice: p,
}) => {
  await fakeSpeech(page);
  await openExam(p);
  await page.setViewportSize({ width: 390, height: 844 });
  const panel = page.locator("#dictation");
  await panel.getByLabel("Text to add").fill("Temporary phrase ".repeat(6));
  await p.shot("dictation-phone");
  expect(await panel.evaluate((x) => x.scrollWidth <= x.clientWidth + 1)).toBe(true);
  await p.click("Discard additions");
  await expect(panel).toHaveCount(0);
  await expect(p.modal.getByLabel("Subjective · patient concerns")).toHaveValue("Already entered.");
  await p.click("Dictate or paste text");
  await p.click("Start listening");
  await speak(page, "Private sample.");
  await page.evaluate(() => workspace.go("Patients", "Overview", 4));
  await expect(panel).toHaveCount(0);
  await speak(page, "Discarded later.");
  expect(await page.evaluate(() => simulatedSpeech.stopped)).toBe(1);
  await expect(page.locator("body")).not.toContainText("Private sample.");
  await expect(page.locator("body")).not.toContainText("Discarded later.");
  expect((await p.api("state")).examinations).toHaveLength(0);
});
test("block an oversized combined draft without losing the existing note and reject a destination changed during review", async ({
  page,
  practice: p,
}) => {
  await p.click("Chart");
  await p.click("Progress notes");
  await p.click("New progress note");
  const note = p.modal.getByLabel("Note text");
  await note.fill("Original");
  await p.click("Dictate or paste text");
  const panel = page.locator("#dictation"),
    add = panel.getByLabel("Text to add");
  await add.fill("é".repeat(10000));
  await expect(panel.getByRole("alert")).toContainText("20000-byte limit");
  await expect(p.button("Insert reviewed text", panel)).toBeDisabled();
  await add.fill("Second");
  await panel.getByLabel(/I checked each/).check();
  await note.evaluate((el) => {
    el.value = "Edited separately";
  });
  await p.click("Insert reviewed text");
  await expect(panel).toHaveCount(0);
  await expect(note).toHaveValue("Edited separately");
  await expect(p.modal).toContainText("The chart or form changed");
});
