"use strict";
const test = require("node:test"),
  assert = require("node:assert/strict");
const m = require("../static/survey-model.js");
const questions = [
  { kind: "rating", required: true },
  { kind: "recommend", required: false },
  { kind: "multiple", options: ["X", "Y", "Z"], required: false },
  { kind: "yes_no", required: true },
];
test("survey denominators count answered questions including a zero, and count several choices once per question", () => {
  const r = m.analyze({ questions }, [
    { answers: [5, 0, [0, 1], 0] },
    { answers: [4, 9, [0, 2], 0] },
    { answers: [2, 7, null, 1] },
    { answers: [5, null, [1, 0, 2], 1] },
  ]);
  assert.equal(r.total, 4);
  assert.equal(r.recommendations, 3);
  assert.equal(r.nps, 0);
  assert.equal(r.satisfaction, 75);
  assert.deepEqual(r.rows[2].counts, [3, 2, 2]);
  assert.equal(r.rows[2].answered, 3);
  assert.deepEqual(r.rows[3].counts, [2, 2]);
  assert.equal(m.display(questions[3], 0), "No");
  assert.equal(m.display(questions[2], [2, 0]), "Z, X");
});
test("aggregate survey totals use counts without inventing missing recommendations", () => {
  const f = { questions: questions.slice(0, 2) };
  const t = {
    total: 12,
    questions: [
      { answered: 12, counts: [2, 1, 0, 5, 4] },
      { answered: 0, counts: Array(11).fill(0) },
    ],
  };
  const r = m.analyze(f, [], t);
  assert.equal(r.nps, null);
  assert.equal(r.satisfaction, 75);
  const s = m.analyze({ questions: [{ kind: "recommend" }] }, [
    { answers: [1] },
    { answers: [3] },
    { answers: [10] },
    { answers: [8] },
  ]);
  assert.equal(s.nps, -25);
  assert.equal(s.satisfaction, null);
});
test("questionnaire validates all required answers, escapes markup, and keeps zero and distinct numeric selections", () => {
  const f = {
    questions: [
      ...questions,
      { kind: "comment", prompt: "<script>text</script>", required: false },
    ],
  };
  const data = new FormData();
  assert.throws(() => m.extract(f, data), /answer question 1/);
  for (const [i, v] of [
    [0, 5],
    [1, 0],
    [2, 0],
    [2, 2],
    [3, 0],
    [4, " this "],
  ])
    data.append("ans_" + i, String(v));
  assert.deepEqual(m.extract(f, data), [5, 0, [0, 2], 0, "this"]);
  assert.equal(m.fields(f).includes("<script>"), false);
  assert.match(m.fields(f), /&lt;script&gt;/);
  assert.throws(() => m.extract({ questions: [questions[1]] }, new FormData()), /at least one/);
});
