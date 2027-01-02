"use strict";
const test = require("node:test"),
  assert = require("node:assert/strict");
const vm = require("node:vm"),
  { readFileSync } = require("node:fs");
const sandbox = { window: {} };
vm.runInNewContext(readFileSync("static/finder-model.js", "utf8"), sandbox);
const { patientIndex, routeIndex, search } = sandbox.window.enamelSearchModel;
const p = patientIndex({
    id: 3,
    name: "Fictional García",
    preferred_name: "Fifi",
    dob: "1989-05-12",
    phone: "(202) 555-0144",
    email: "mock@example.test",
  }),
  other = patientIndex({ id: 33, name: "Anna Fictional", phone: "202.555.0144" }),
  chart = routeIndex({ tab: "Chart", label: "Quick chart", key: "Chart/Quick chart" });
const index = [p, other, chart],
  find = (q) => Array.from(search(index, q), (i) => i.key);
test("patient search is accent-insensitive, order-independent and exact for #record", () => {
  assert.deepEqual(find("garcia fiction"), ["#3"]);
  assert.deepEqual(find("Fifi"), ["#3"]);
  assert.deepEqual(find("mock@example.test"), ["#3"]);
  assert.deepEqual(find("#3"), ["#3"]);
  assert.deepEqual(find("#3x"), []);
});
test("patient phone and DOB search handles separators while preserving shared contacts", () => {
  assert.deepEqual(find("2025550144").sort(), ["#3", "#33"]);
  assert.deepEqual(find("202-555-0144").sort(), ["#3", "#33"]);
  assert.deepEqual(find("05/12/1989"), ["#3"]);
  assert.deepEqual(find("1989-05-12"), ["#3"]);
});
test("workflow search uses available routes only, supports synonyms and bounds result count", () => {
  assert.deepEqual(find("tooth surfaces"), ["Chart/Quick chart"]);
  assert.deepEqual(find("Account"), []);
  assert.deepEqual(find(""), []);
  assert.equal(search(index, "fictional", 1).length, 1);
  assert.equal(index[0], p);
});
test("directory matches the same chart identities by alternate phone, street, or exact number across the full list", () => {
  const { matches } = sandbox.window.enamelSearchModel;
  const patients = [
    p,
    other,
    patientIndex({
      id: 11,
      name: "Pat Demo",
      address: "22 Demo Road",
      region: "West",
      work_phone: "+1 (202) 555-1984",
    }),
  ];
  const selected = (value) => patients.filter(matches(value)).map((r) => r.key);
  assert.deepEqual(selected(""), ["#3", "#33", "#11"]);
  assert.deepEqual(selected("#3"), ["#3"]);
  assert.deepEqual(selected("#"), []);
  assert.deepEqual(selected("2025550144"), ["#3", "#33"]);
  assert.deepEqual(selected("0144 555"), ["#3", "#33"]);
  assert.deepEqual(selected("05/12/1989"), ["#3"]);
  assert.deepEqual(selected("WEST demo road"), ["#11"]);
  assert.deepEqual(selected("202-555-1984"), ["#11"]);
});
