"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const { matches, totals, group } = require("../static/income-model.js");
const one = {
  patient: "Alex",
  receipt_id: 5,
  provider: "A",
  receipt_provider: "B",
  site_id: 1,
  site: "Office",
  payer: "patient",
  advance: true,
  transferred: true,
  amount_cents: 5001,
  code: "A",
  category: "procedure",
};
const two = { ...one, provider: "B", amount_cents: 1200, advance: false };
const reversal = { ...one, amount_cents: -2500 };
const third = {
  provider: "",
  receipt_id: 7,
  payer: "insurance",
  amount_cents: 2000,
  category: "other",
};
const all = [one, two, reversal, third];
test("income sums signed releases once, counts distinct receipts and reports overlapping advance and transfer subsets", () => {
  assert.deepEqual(totals(all), {
    applied: 8201,
    reversed: 2500,
    patients: 3701,
    insurance: 2000,
    advance: 2501,
    transfers: 3701,
    net: 5701,
    unassigned: 2000,
    other: 2000,
    receipts: 2,
    count: 4,
  });
});
test("income groups roll up at the charge location and preserve the unassigned bucket", () => {
  const locations = group(all, "office");
  assert.deepEqual(
    locations.map((r) => [r.label, r.net, r.receipts]),
    [
      ["Office", 3701, 1],
      ["Unassigned", 2000, 1],
    ],
  );
  assert.deepEqual(
    group(all, "provider").map((r) => [r.label, r.net]),
    [
      ["A", 2501],
      ["Unassigned", 2000],
      ["B", 1200],
    ],
  );
});
test("income filtering distinguishes receipt and service providers and finds cross-chart money", () => {
  assert.equal(matches(one, { provider: "+A", flag: "diff", site: "1", term: "#5" }), true);
  assert.equal(matches(two, { flag: "diff" }), false);
  assert.equal(matches(one, { provider: "+B" }), false);
  assert.equal(matches(third, { provider: "-", site: "none" }), true);
  assert.equal(matches(reversal, { flag: "reverse" }), true);
  assert.equal(
    matches({ ...one, source: "Taylor" }, { term: "ayl", flag: "family", payer: "patient" }),
    true,
  );
});
test("provider and office detail filters select exactly the group being inspected", () => {
  for (const dimension of ["provider", "office", "procedure", "method", "movement"]) {
    for (const r of group(all, dimension)) {
      const selected = all.filter((row) => matches(row, { drill: { dimension, key: r.key } }));
      assert.equal(totals(selected).net, r.net);
      assert.equal(totals(selected).count, r.count);
    }
  }
  assert.equal(
    all.filter((row) => matches(row, { drill: { dimension: "provider", key: "A" } })).length,
    2,
  );
});
