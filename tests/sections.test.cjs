"use strict";
const { test } = require("node:test"),
  assert = require("node:assert/strict");
const { organize, valid } = require("../static/section-model.js");
const { readFileSync } = require("node:fs"),
  vm = require("node:vm");
const sandbox = { window: {} };
vm.runInNewContext(readFileSync("static/finder-model.js", "utf8"), sandbox);
const { routeIndex, search } = sandbox.window.enamelSearchModel;
test("section groups only contain available destinations and preserve unclassified additions", () => {
  const routes = [
    { tab: "Chart", label: "Quick chart" },
    { tab: "Manage", label: "Offices" },
    { tab: "Manage", label: "New setup" },
    { tab: "Manage", label: "Time clock" },
  ];
  const groups = organize("Manage", routes);
  assert.deepEqual(
    groups.flatMap((g) => g.entries.map((x) => x.label)),
    ["Offices", "Time clock", "New setup"],
  );
  assert.equal(valid(routes, "Private setup"), "");
  assert.equal(valid(routes, "Time clock"), "Time clock");
  assert.deepEqual(organize("Account", routes), []);
});
test("workflow keywords find the visible section without listing a hidden one", () => {
  const list = [
    "Fee tools",
    "Procedure codes",
    "Backup & recovery",
    "Sign-in & sessions",
    "Chart buttons",
    "Claim files",
    "Electronic advice",
    "Report builder",
  ].map((label) => routeIndex({ tab: "Manage", label, key: label }));
  for (const [query, name] of [
    ["837d", "Claim files"],
    ["835", "Electronic advice"],
    ["categories", "Procedure codes"],
    ["favorites", "Chart buttons"],
    ["billed prices", "Fee tools"],
    ["restore", "Backup & recovery"],
    ["two factor", "Sign-in & sessions"],
    ["pivot", "Report builder"],
  ])
    assert.equal(search(list, query)[0].key, name);
  assert.deepEqual(Array.from(search(list, "permissions")), []);
});
