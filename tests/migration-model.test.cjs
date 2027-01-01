"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const { parse, fields, rows, match } = require("../static/import-model.js");
test("quoted practice exports retain Unicode, leading zeros, embedded quotes, commas and newlines", () => {
  const data = parse(
    '\uFEFFChart No,Full name,Date of birth,Zip Code,Other\r\n"009","Mary ""May"", Rose",1978-02-03,01234,"line 1\nline 2"\r\n\r\n004,Ute Ç,,,',
  );
  assert.deepEqual(data.lines[0], [
    "009",
    'Mary "May", Rose',
    "1978-02-03",
    "01234",
    "line 1\nline 2",
  ]);
  assert.deepEqual(rows(data, data.headers.map(match))[1], {
    external_id: "004",
    name: "Ute Ç",
    dob: "",
    postal_code: "",
  });
  assert.deepEqual(rows(data, data.headers.map(match))[0].postal_code, "01234");
});
test("tab files keep literal text and ignore all unmapped columns", () => {
  const data = parse(
    "PatNum\tFName\tLName\tconsent_text\tid\t__proto__\n0009\tVicki\tZee\tyes\t2\tok",
  );
  assert.deepEqual(rows(data, data.headers.map(match)), [
    { external_id: "0009", first_name: "Vicki", last_name: "Zee" },
  ]);
  for (const key of Object.keys(fields)) assert.equal(match(key), key);
  assert.equal(match("constructor"), "");
});
test("require unique, bounded columns and reject malformed quoted fields, incomplete mappings and long files", () => {
  for (const bad of [
    "",
    "a,b\n1",
    "ID,id\none,two",
    "a,,c\n1,2,3",
    'a,b\n1,"incomplete',
    'a,b\none,"no"extra',
    'a,b\nfoo",bar',
    "a,\u0000\n1,2",
    "a,b\n" + "a,b\n".repeat(501),
    "a,b\n" + "a".repeat(10001) + ",2",
  ])
    assert.throws(() => parse(bad));
  const data = parse("a,b\nA,B\n");
  for (const keys of [
    ["name", "name"],
    ["external_id", "first_name"],
    ["name", ""],
    ["name", "external_id", "cash"],
  ])
    assert.throws(() => rows(data, keys));
});
test("restore literal spreadsheet prefixes only from explicitly guarded transfer fields", () => {
  const row = parse(
    `name,phone,__enamel_literals_v1\n"'=Sample","'+15550111","v1:0|1"\n"'Actual",0,v1:`,
  );
  assert.deepEqual(row, {
    headers: ["name", "phone"],
    lines: [
      ["=Sample", "+15550111"],
      ["'Actual", "0"],
    ],
  });
  assert.throws(() => parse("name,__enamel_literals_v1\nChris,v1:0"), /literal/);
  assert.throws(() => parse("name,__enamel_literals_v1\n'=Code,v1:3"), /literal/);
  assert.throws(() => parse("name,__enamel_literals_v1\n'=Code,v1:0|0"), /literal/);
  assert.throws(() => parse("name,__enamel_literals_v1\n'=Code,unmarked"), /marker/);
});
