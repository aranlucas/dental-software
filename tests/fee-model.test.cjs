"use strict";
const test = require("node:test"),
  assert = require("node:assert/strict");
const { parse } = require("../static/import-model.js"),
  { rows, match, units, compare, csv } = require("../static/fee-model.js");
const options = {
  from: "2024-02-01",
  providers: [{ name: "Demo", id: 9 }],
  clinics: [{ name: "Sample", id: 1 }],
};
const convert = (file, opts = options) => {
  const data = parse(file, 2000);
  return rows(data, data.headers.map(match), opts);
};
test("fee imports preserve explicit zeros and resolve local pricing scope by exact name or ID", () => {
  const data = convert(
    'Procedure Code,Price,Provider Name,Clinic ID,From,Through\nX1,"$1,250.25",DEMO,#1,2024-02-29,\nx1,0,,,,\nY9,,,,,',
    { ...options, skipBlank: true },
  );
  assert.equal(data.rows[0].cents, 125025);
  assert.equal(data.rows[0].provider_id, 9);
  assert.equal(data.rows[0].clinic_id, 1);
  assert.equal(data.rows[1].cents, 0);
  assert.deepEqual(data.omitted, [{ n: 4, code: "Y9" }]);
  assert.deepEqual(data.errors, []);
  assert.equal(units("-0.01", true), -1);
  assert.equal(units("1.05"), 105);
  for (const amount of ["1e5", "NaN", "4.745", "-0.00", "1.0.2", "1,25", "$", ""])
    assert.throws(() => units(amount));
});
test("fee sheet errors identify all ambiguous, invalid, overlapping or missing values before submission", () => {
  const data = convert(
    "Code,Fee,Provider,From\nDD,0.5,Demo,\nX,1.20,,2024-02-30\nY,,,2024-01-01\nz,12.35,,\nZ,4,,2026-01-01\n=1,1.20,,\nZ,3.3e2,,",
    { ...options, providers: [...options.providers, ...options.providers] },
  );
  assert.deepEqual(
    data.errors.map((e) => e.n),
    [2, 3, 4, 6, 7, 8],
  );
  assert.match(data.errors[3].message, /row 5/);
  assert.throws(() => convert("code,fee,amount\nA,1,2"), /only once/);
  assert.throws(() => convert("code,cents,fee\nA,1,2"), /one price/);
  assert.equal(convert("code,cents\nA,1.5").errors.length, 1);
  const full = "code,cents\n" + Array.from({ length: 2000 }, (_, i) => `A${i},${i}\n`).join("");
  assert.throws(() => parse(full), /500/);
  assert.equal(convert(full).rows.length, 2000);
  assert.throws(() => convert(full + "Z,400"), /2000/);
});
test("fee comparisons partition exact scopes and both tails of a leap-day price adjustment", () => {
  const a = { code: "X", effective_from: "2024-02-01", effective_through: "", cents: 100 };
  const b = [
    { ...a, effective_through: "2024-02-28" },
    { ...a, effective_from: "2024-02-29", effective_through: "2024-02-29", cents: 0 },
    { ...a, effective_from: "2024-03-01" },
    { ...a, provider_id: 2 },
  ];
  const full = compare([a], b);
  assert.deepEqual(
    full.map((x) => x.change),
    ["Unchanged", "Decreased", "Unchanged", "Added"],
  );
  assert.deepEqual(
    full.map((x) => x.diff),
    [0, -100, 0, null],
  );
  assert.equal(full[1].effective_through, "2024-02-29");
  assert.equal(compare([a], b, "2024-03-01")[0].next, 100);
  assert.equal(compare(b, [a], "2024-02-29")[1].change, "Removed");
  assert.deepEqual(compare([a], b, "2024-01-31"), []);
  assert.equal(csv([{ ...a, code: "-10" }])[1].at(-1), "v1:0");
});
