"use strict";
const test = require("node:test"),
  assert = require("node:assert/strict");
const model = require("../static/catalog-model.js"),
  { parse } = require("../static/import-model.js");
const mapped = (text, clear = false) => {
  const data = parse(text);
  return model.convert(data, data.headers.map(model.match), clear);
};
test("catalog column mapping preserves omitted fields and distinguishes optional clear from missing", () => {
  const data =
    "Proc Code,Proc Description,Category,Hygiene,Active,Timing,Extra\nfx-1,Check,,yes,true,xx//,dropped\nfx-2,,Examples,no,inactive,,";
  const result = mapped(data);
  assert.deepEqual(result.errors, []);
  assert.deepEqual(result.rows[0], {
    code: "FX-1",
    description: "Check",
    is_hygiene: true,
    active: true,
    time_pattern: "XX//",
  });
  assert.deepEqual(result.rows[1], {
    code: "FX-2",
    category: "Examples",
    is_hygiene: false,
    active: false,
  });
  assert.equal(mapped(data, true).rows[1].time_pattern, "");
  assert.equal(mapped(data, true).rows[0].category, "");
  assert.equal(mapped(data, true).rows[0].medical_code, undefined);
  assert.deepEqual(model.csv([{ code: "-007", description: "=FOO", active: false }])[1].slice(-2), [
    false,
    "v1:0|1",
  ]);
});
test("catalog validation covers duplicate codes, duplicate mappings and invalid active or timing fields", () => {
  const d = mapped(
    "Code,Timing,Status\nA,X/,true\na,X/,false\nB,bad,active\nc,x,unknown\nD!,X,Y\n",
  );
  assert.deepEqual(
    d.errors.map((x) => x.line),
    [3, 4, 5, 6],
  );
  assert.throws(() => mapped("Code,Name,Description\n1,one,one"), /only once/);
  assert.throws(() => mapped("Name,Category\nA,B"), /procedure code/);
});
test("catalog filters include medical references and exact price scopes retain zero", () => {
  const item = {
    code: "S1",
    description: "First exam",
    category: "Visits",
    medical_code: "F7",
    active: true,
  };
  const f = { q: "f7 EXAM", category: "Visits", active: "true", type: "false" };
  assert.equal(model.matches(item, f), true);
  assert.equal(model.matches(item, { ...f, type: "true" }), false);
  const fee = {
    code: "S1",
    effective_from: "2024-01-01",
    effective_through: "2024-02-01",
    cents: 0,
  };
  const v = { fees: [fee, { ...fee, provider_id: 1, cents: 500 }] };
  assert.equal(model.priceMap(v, "2024-02-01", 0, 0).get("S1"), 0);
  assert.equal(model.priceMap(v, "2024-02-01", 1, 0).get("S1"), 500);
  assert.equal(model.priceMap(v, "2024-02-02", 1, 0).size, 0);
  assert.equal(model.priceMap(v, "2024-01-01", 1, 4).size, 0);
});
