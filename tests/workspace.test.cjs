"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const { readFileSync } = require("node:fs");
const { join } = require("node:path");
const { Script } = require("node:vm");
const read = (file) => readFileSync(join(__dirname, "..", "static", file), "utf8");
for (const page of ["index.html", "portal.html"]) {
  test(`${page} loads distinct, parseable scripts and local stylesheets`, () => {
    const html = read(page);
    const scripts = Array.from(html.matchAll(/<script\s+src="\/([\w.-]+\.js)"/g), (m) => m[1]);
    assert.ok(scripts.length);
    assert.equal(new Set(scripts).size, scripts.length);
    const contents = scripts.map((file) => {
      const source = read(file);
      new Script(source, { filename: file });
      return source;
    });
    // In a classic script page the same lexical declaration cannot be made
    // in two separate scripts. Check before starting the browser suite.
    new Script(contents.join("\n;\n"), { filename: page });
    for (const [, file] of html.matchAll(/<link rel="stylesheet" href="\/([\w.-]+\.css)"/g)) {
      assert.ok(read(file).trim().length, `Empty style ${file}`);
    }
  });
}
test("workspace button handlers are unique across all loaded modules", () => {
  const handlers = new Map();
  for (const [, file] of read("index.html").matchAll(/<script\s+src="\/([\w.-]+\.js)"/g)) {
    for (const [, key] of read(file).matchAll(
      /\b(?:action|careAction)\(\s*["']([a-z][a-z0-9_-]+)["']\s*,/g,
    )) {
      assert.equal(
        handlers.has(key),
        false,
        `${key} is registered in ${handlers.get(key)} and ${file}`,
      );
      handlers.set(key, file);
    }
  }
  assert.equal(handlers.get("ov-print"), "overlays.js");
  assert.equal(handlers.get("pn-open"), "progress.js");
});
