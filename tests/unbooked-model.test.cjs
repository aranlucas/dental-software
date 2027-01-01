"use strict";
const { test } = require("node:test"),
  assert = require("node:assert/strict"),
  { select } = require("../static/unbooked-model.js");
const services = [
    {
      id: 1,
      code: "D1200",
      description: "Demo test A",
      status: "accepted",
      fee_cents: 22000,
      date: "2031-05-01",
      provider: "Jamie",
      case: { phase: 2 },
    },
    {
      id: 2,
      code: "D1361",
      description: "Demo test B",
      status: "planned",
      fee_cents: 5311,
      date: "2031-04-30",
      provider: "Robin",
      links: [{ source: "recalls", id: 12 }],
    },
  ],
  example = {
    name: "Amy Demo",
    patient_id: 1,
    contact: { phone: "555" },
    last: "2031-03-31",
    next: "2031-06-30",
    home: { id: 9 },
    provider: "Casey",
    services,
    coverage: [
      { carrier: "A", from: "2031-01-01", through: "2031-12-31", available: 33000 },
      { carrier: "B", from: "2031-02-01", through: "2032-01-31", available: 17000 },
    ],
  };
const own = {
  ...example,
  name: "Zack",
  patient_id: 4,
  last_contact: "2031-04-01",
  coverage: [],
  held: true,
  contact: {},
  next: null,
};
test("service filters and the fee floor use matching procedures only", () => {
  const both = select([example], {
    primary: "Casey",
    codeStart: "D1200",
    codeEnd: "D1361",
    fees: "273.11",
    seenStart: "2031-03-31",
    from: "2031-04-30",
  });
  assert.equal(both.total, 27311);
  assert.equal(both.count, 2);
  assert.equal(both.accepted, 22000);
  for (const q of [
    { through: "2031-04-30" },
    { search: "test b" },
    { provider: "Robin" },
    { queue: "linked" },
    { status: "planned" },
  ]) {
    assert.equal(select([example], q).total, 5311);
    assert.equal(select([example], { ...q, fees: "53.12" }).total, 0);
  }
  assert.equal(select([example], { phase: "2", office: "9" }).count, 1);
  assert.equal(select([example], { codeStart: "d1200", codeEnd: "D1200" }).total, 22000);
});
test("benefit filters must select one enrollment, with no summing between plans", () => {
  assert.equal(select([example], { balance: "331", scope: "any" }).count, 0);
  assert.equal(select([example], { carrier: "B", scope: "any", balance: "170.01" }).count, 0);
  assert.equal(select([example], { carrier: "B", month: "1", scope: "any" }).count, 0);
  const r = select([example], {
    carrier: "B",
    month: "2",
    scope: "any",
    insurance: "multiple",
    endsFrom: "2032-01-31",
    endsThrough: "2032-01-31",
    balance: "170",
  });
  assert.equal(r.list[0].matched.carrier, "B");
  assert.equal(r.list[0].amount, 27311);
  assert.equal(r.list.length, 1);
  const pending = { ...example, coverage: [{ ...example.coverage[0], review: true }] };
  assert.equal(select([pending], { balance: "0.01" }).count, 0);
  assert.equal(select([pending], { evidence: "review" }).checking, 1);
});
test("patient filters support no active enrollment, contact dates, open tasks, upcoming visits and route availability", () => {
  const all = [example, own];
  for (const q of [{ visit: "none" }, { contact: "held" }, { insurance: "none" }]) {
    const view = select(all, q);
    assert.equal(view.list.length, 1);
    assert.equal(view.list[0].patient_id, 4);
    assert.equal(view.ready, 0);
  }
  assert.equal(select(all, { channel: "phone", contactUntil: "2031-03-31" }).list.length, 1);
  assert.equal(select(all, { contact: "task" }).list.length, 0);
  assert.equal(select([{ ...example, task: { id: 2 } }], { contact: "task" }).ready, 0);
  assert.equal(select(all, { sort: "ending" }).list[0].patient_id, 1);
  assert.equal(select(all, { search: "#4" }).list[0].patient_id, 4);
});
test("invalid dates, money or reversed ranges fail before any action", () => {
  for (const q of [
    { fees: "3.001" },
    { balance: "-1" },
    { balance: "Infinity" },
    { from: "2032-11-30", through: "2032-11-29" },
    { codeStart: "D8", codeEnd: "D1" },
  ])
    assert.throws(() => select([example], q));
});
