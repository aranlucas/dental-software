"use strict";
const { test: base, expect } = require("@playwright/test");
const { mkdtempSync, rmSync } = require("node:fs");
const { tmpdir } = require("node:os");
const { join, resolve } = require("node:path");
const { spawn } = require("node:child_process");
const { once } = require("node:events");
const { createInterface } = require("node:readline");
// The global setup has already built the current binary. Start an
// isolated database per workflow so order and retries cannot share patient data.
async function startPractice(args, use) {
  const dir = mkdtempSync(join(tmpdir(), "enamel-visit-"));
  const binary = resolve(
    process.env.CARGO_TARGET_DIR || "target",
    "debug",
    process.platform === "win32" ? "enamel.exe" : "enamel",
  );
  const server = spawn(binary, args, {
    env: { ...process.env, ENAMEL_DB: join(dir, "demo.sqlite3"), ENAMEL_PORT: "0" },
    stdio: ["ignore", "pipe", "inherit"],
  });
  try {
    const lines = createInterface({ input: server.stdout });
    const [line] = await Promise.race([
      once(lines, "line"),
      once(server, "exit").then(() => {
        throw Error("Test server exited before startup");
      }),
    ]);
    const url = line.match(/http:\/\/127\.0\.0\.1:\d+/)?.[0];
    if (!url) throw Error(`Unexpected startup text ${line}`);
    await use(url);
  } finally {
    if (server.exitCode === null && server.signalCode === null && server.kill())
      await once(server, "close");
    rmSync(dir, { recursive: true, force: true });
  }
}
const test = base.extend({
  // oxlint-disable-next-line no-empty-pattern
  practiceURL: async ({}, use) => startPractice(["--demo"], use),
  // oxlint-disable-next-line no-empty-pattern
  emptyPracticeURL: async ({}, use) => startPractice([], use),
  practice: async ({ page, request, practiceURL }, use, testInfo) => {
    const errors = [];
    page.on("pageerror", (e) => errors.push(e.message));
    const button = (name, where = page) => where.getByRole("button", { name, exact: true });
    const fill = (label, value) => page.getByLabel(label, { exact: true }).fill(value);
    const click = async (name) => button(name).click();
    const modal = page.locator("#dialog");
    const save = async (name = "Save changes") => {
      await Promise.all([
        page.waitForResponse((r) => r.url().endsWith("/api/state"), { timeout: 5000 }),
        button(name, modal)
          .click()
          .then(() => expect(modal).not.toBeVisible({ timeout: 4000 })),
      ]);
      await expect(page.locator("#notice")).toBeEmpty();
    };
    await page.goto(practiceURL);
    expect(errors, "The practice did not finish loading its scripts").toEqual([]);
    await fill("Username", "admin");
    await fill("Display name", "Practice Admin");
    await fill("Password", "Fictional-only-passphrase");
    await click("Create administrator");
    await expect(page.getByRole("heading", { name: "Schedule", level: 1 })).toBeVisible();
    const token = await page.evaluate(() => window.enamelSessionToken);
    const api = async (path, data, method = data ? "POST" : "GET", status = undefined) => {
      const result = await request.fetch(practiceURL + "/api/" + path, {
        data,
        method,
        headers: { origin: practiceURL, authorization: "Bearer " + token },
      });
      const body = await result.json();
      if (status !== undefined) expect(result.status(), JSON.stringify(body)).toBe(status);
      else expect(result.ok(), JSON.stringify(body)).toBeTruthy();
      return body;
    };
    const shot = async (name) => {
      if (process.env.ENAMEL_EVIDENCE)
        await page.screenshot({
          path: join(process.env.ENAMEL_EVIDENCE, `${name}.png`),
          animations: "disabled",
        });
    };
    await use({ button, click, fill, save, modal, api, shot });
    if (testInfo.status === "passed") expect(errors).toEqual([]);
  },
});
module.exports = { test, expect };
