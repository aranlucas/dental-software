const day = require("../static/workday-model.js");
const test = require("node:test"),
  assert = require("node:assert/strict");
const owner = { id: 7, name: "Fictional Lead" };
const sample = [
  {
    title: "Tasks",
    code: "tasks",
    channel: "Team",
    items: [
      { id: 1, owner, due: "2027-01-05", time: "09:15" },
      { id: 2, owner, due: "2027-01-05", time: "09:16" },
      { id: 3, due: "2027-01-04" },
      { id: 8, due: "2027-01-06", priority: "urgent", following: true },
    ],
  },
  {
    title: "Exams",
    code: "exams",
    channel: "Clinical",
    items: [
      { id: 4, label: "Fictional scan", patient: "Rivera", pid: 13 },
      { id: 12, due: "2027-01-06" },
      { id: 5, due: "2027-01-05", priority: "priority" },
    ],
  },
];
test("daily work separates deadlines, local due times, and priority from who can see each item", () => {
  const items = day.rows(sample, 7, "2027-01-05T09:16");
  assert.deepEqual(
    items.map((t) => t.id),
    [5, 8, 3, 1, 2, 4, 12],
  );
  assert.deepEqual(day.count(items), {
    all: 7,
    mine: 3,
    assigned: 2,
    free: 5,
    priority: 2,
    late: 2,
    today: 2,
    upcoming: 2,
    undated: 1,
  });
  const ids = (query) => items.filter((s) => day.match(s, query)).map((s) => s.id);
  assert.deepEqual(ids({ scope: "mine", when: "attention" }), [8, 1, 2]);
  assert.deepEqual(ids({ scope: "free", source: "exams", search: " RIVE " }), [4]);
  assert.deepEqual(ids({ owner: "7", when: "late" }), [1]);
  assert.deepEqual(ids({ channel: "Team", when: "priority" }), [8]);
  assert.deepEqual(ids({ channel: "Clinical", patient: "13" }), [4]);
  assert.deepEqual(ids({ search: "lead", scope: "assigned" }), [1, 2]);
});
test("a task due today with no time stays due today until midnight", () => {
  const rows = [{ code: "x", items: [{ id: 1, due: "2027-01-05" }] }];
  assert.equal(day.rows(rows, 8, "2027-01-05T23:59")[0].bucket, "today");
  assert.equal(day.rows(rows, 8, "2027-01-06T00:00")[0].bucket, "late");
  assert.throws(() => day.rows(rows.concat(rows), 8, "2027-01-05T23:59"), /same item twice/);
});
