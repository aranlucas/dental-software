"use strict";
const test = require("node:test"),
  assert = require("node:assert/strict"),
  M = require("../static/dictation-model.js");
const targets = M.soap.map((name) => ({ name, command: name, before: "Existing", limit: 50 }));
const empty = ["", "", "", ""];
test("separate explicit SOAP headings regardless of order, preserving exact text and repeated sections", () => {
  const text =
    "Objective: training <b>case</b>\r\nSecond line\r\nPlan: Contact\r\nSubjective: None entered\r\nPlan: Next step";
  assert.deepEqual(M.split(text), [
    "None entered",
    "training <b>case</b>\nSecond line",
    "",
    "Contact\nNext step",
  ]);
  assert.throws(() => M.split("Unlabeled observations\nObjective: Visit"));
  assert.throws(() => M.split("Plan: Sample\nAssessent: Typo"));
  assert.throws(() => M.split("Assessment:\nPlan:"));
  assert.deepEqual(M.split("assessment: Uncertain. Plan: literal text"), [
    "",
    "",
    "Uncertain. Plan: literal text",
    "",
  ]);
});
test("place explicit speech in the requested field and keep literal clinical phrases", () => {
  const say = (text, index = 0, lines = empty) => M.phrase(targets, lines, index, text);
  assert.equal(say("Section assessment.").index, 2);
  assert.equal(say("next section").index, 1);
  const a = say("Plan to return.");
  assert.deepEqual(a.lines, ["Plan to return.", "", "", ""]);
  assert.deepEqual(say("One more sentence.", 0, a.lines).lines, [
    "Plan to return. One more sentence.",
    "",
    "",
    "",
  ]);
  assert.equal(say("pause dictation").action, "pause");
  assert.equal(say("undo phrase.").action, "undo");
  assert.throws(() => say("switch to diagnosis"));
  assert.throws(() => say("previous section"));
  assert.deepEqual(empty, ["", "", "", ""]);
});
test("verify every target's combined length and input type before appending to any field", () => {
  const first = { name: "Prompt", before: "First", limit: 14, short: true };
  assert.deepEqual(M.validate([first], ["second"]), [{ index: 0, value: "First second" }]);
  assert.throws(() => M.validate([first], ["line\nbreak"]));
  assert.throws(() => M.validate([first], ["ééééé"]));
  assert.throws(() => M.validate(targets, ["ok", "x".repeat(44), "", ""]));
  assert.deepEqual(M.validate(targets, ["", "", "", ""]), []);
  assert.throws(() => M.validate(targets, ["bad"]));
  assert.throws(() => M.validate(targets, ["bad\0text", "", "", ""]));
  assert.equal(targets[0].before, "Existing");
});
