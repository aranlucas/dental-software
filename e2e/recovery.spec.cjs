"use strict";
const { test, expect } = require("./practice.cjs");
const { mkdtempSync, rmSync, readFileSync } = require("node:fs");
const { tmpdir } = require("node:os");
const { join, resolve } = require("node:path");
const { spawn, spawnSync } = require("node:child_process");
const { once } = require("node:events");
const { createInterface } = require("node:readline");
const binary = resolve(
  process.env.CARGO_TARGET_DIR || "target",
  "debug",
  process.platform === "win32" ? "enamel.exe" : "enamel",
);
test("compare a downloaded backup, verify offline and reopen a separate practice with a fresh session", async ({
  page,
  practice,
  request,
}) => {
  const { click, api, shot } = practice;
  const dir = mkdtempSync(join(tmpdir(), "enamel-rehearsal-"));
  const path = join(dir, "copy.sqlite3"),
    destination = join(dir, "other.sqlite3");
  const env = { ...process.env, ENAMEL_DB: destination, ENAMEL_PORT: "0" };
  const run = (...args) => spawnSync(binary, args, { env, encoding: "utf8", timeout: 10000 });
  try {
    const token = await page.evaluate(() => window.enamelSessionToken);
    await api("ledger", {
      patient_id: 1,
      description: "Fictional visit",
      amount_cents: 7532,
      kind: "charge",
    });
    await click("Manage");
    await click("Backup & recovery");
    await click("Run recovery trial");
    const box = page.locator("#recovery-result");
    await expect(box).toContainText("Recovery trial passed");
    await expect(box).toContainText("$75.32");
    const download = page.waitForEvent("download");
    await page.getByRole("link", { name: "Download practice copy" }).click();
    await (await download).saveAs(path);
    const file = page.getByLabel("Backup file", { exact: true });
    const altered = readFileSync(path);
    altered[altered.length - 4] ^= 1;
    await file.setInputFiles({
      name: "different.sqlite3",
      buffer: altered,
      mimeType: "application/vnd.sqlite3",
    });
    await click("Compare saved file");
    await expect(box).toContainText("No matching download");
    await file.setInputFiles(path);
    await click("Compare saved file");
    await expect(box).toContainText("Saved file matches verified download");
    await shot("recovery-checked");
    const verify = run("--verify-backup", path);
    expect(verify.status, verify.stderr).toBe(0);
    const report = JSON.parse(verify.stdout);
    expect(report).toMatchObject({ sessions: 0, patients: 4, account_cents: 7532, ledger: 1 });
    const getReport = page.waitForEvent("download");
    await click("Save check report");
    const copy = join(dir, "report.json");
    await (await getReport).saveAs(copy);
    expect(JSON.parse(readFileSync(copy, "utf8"))).toMatchObject(report);
    const restore = run("--restore-backup", path);
    expect(restore.status, restore.stderr).toBe(0);
    expect(JSON.parse(restore.stdout).source_sha256).toBe(report.sha256);
    const collision = run("--restore-backup", path);
    expect(collision.status).toBe(1);
    expect(collision.stderr).toContain("already exists");
    const server = spawn(binary, [], { env, stdio: ["ignore", "pipe", "inherit"] });
    try {
      const line = (await once(createInterface({ input: server.stdout }), "line"))[0];
      const url = line.match(/http:\/\/127\.0\.0\.1:\d+/)[0];
      const old = await request.get(`${url}/api/state`, {
        headers: { authorization: "Bearer " + token },
      });
      expect(old.status()).toBe(401);
      const login = await request.post(`${url}/api/auth/login`, {
        headers: { origin: url },
        data: { username: "admin", password: "Fictional-only-passphrase" },
      });
      expect(login.ok()).toBeTruthy();
      const account = await request.get(`${url}/api/patients/1/account`, {
        headers: { authorization: `Bearer ${(await login.json()).token}` },
      });
      expect((await account.json()).balance_cents).toBe(7532);
      expect((await api("patients/1/account")).balance_cents).toBe(7532);
    } finally {
      if (server.exitCode === null && server.signalCode === null && server.kill())
        await once(server, "close");
    }
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
