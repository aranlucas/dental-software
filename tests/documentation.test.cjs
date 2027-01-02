"use strict";
const { test } = require("node:test");
const assert = require("node:assert/strict");
const m = require("../static/documentation-model.js");
const fields = {
  patient: "Rivera",
  patient_id: 1,
  provider: "Example",
  day: "2026-08-10",
  visit_id: 22,
  site: { name: "West", id: 1 },
};
const note = {
  ...fields,
  id: 30,
  kind: "note_drafts",
  status: "unsigned",
  linked: 2,
  owner: { name: "Review clinician", id: 7 },
};
const d = {
  care: [
    { ...fields, id: 22, kind: "visit", status: "unsigned", notes: [0] },
    { ...fields, id: 23, kind: "service", code: "DEMO-1", status: "unsigned", notes: [0] },
    { ...fields, id: 24, kind: "service", code: "DEMO-2", status: "excluded", notes: [] },
    {
      ...fields,
      id: 27,
      kind: "service",
      patient_id: 2,
      patient: "Chen",
      status: "missing",
      notes: [],
      site: null,
      provider: "",
      visit_id: null,
    },
  ],
  notes: [note, { ...note, id: 31, linked: 0, status: "incomplete" }],
};
test("documentation counts distinguish work units from individual notes covering several records", () => {
  const q = m.defaults();
  const r = m.derive(d, q);
  assert.equal(r.total, 4);
  assert.equal(r.open, 3);
  assert.equal(r.patients, 2);
  assert.deepEqual(
    r.selected.map((x) => x.id),
    [27, 22, 23],
  );
  assert.equal(r.summary.find((g) => g.name === "Example").counts.unsigned, 2);
  assert.equal(m.derive(d, { ...q, scope: "notes" }).open, 2);
  assert.equal(m.derive(d, { ...q, scope: "unlinked" }).selected[0].id, 31);
  assert.equal(m.derive(d, { ...q, status: "excluded" }).selected[0].id, 24);
});
test("summary drill-downs retain the full matrix and filters apply to the denominator", () => {
  const out = m.derive(d, { ...m.defaults(), by: "site", focus: "none", status: "missing" });
  assert.equal(out.summary.length, 2);
  assert.equal(out.selected.length, 1);
  assert.equal(out.selected[0].id, 27);
  assert.equal(m.derive(d, { ...m.defaults(), owner: "7" }).total, 2);
  assert.equal(m.derive(d, { ...m.defaults(), site: "1", search: "demo-1" }).total, 1);
  assert.equal(m.derive(d, { ...m.defaults(), search: "rivera", scope: "visit" }).total, 1);
});
test("only explicitly linked work on one visit can count as a grouped draft", () => {
  assert.equal(m.groupCount(d.care, true), 2);
  assert.equal(m.groupCount(d.care, false), 4);
  assert.equal(m.groupCount([...d.care, { ...d.care[3], id: 51 }], true), 3);
});
