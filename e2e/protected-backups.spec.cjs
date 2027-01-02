"use strict";
const { test, expect } = require("./practice.cjs");
const { join, resolve } = require("node:path");
const { createHash } = require("node:crypto");
const { readFileSync, existsSync, copyFileSync, writeFileSync } = require("node:fs");
const { spawnSync } = require("node:child_process");
const binary = resolve(
  process.env.CARGO_TARGET_DIR || "target",
  "debug",
  process.platform === "win32" ? "enamel.exe" : "enamel",
);
const sample = "Demo orange sailboat vineyard 74";
const open = async ({ click }) => {
  await click("Manage");
  await click("Backup & recovery");
};
const dialog = (page) => page.getByRole("dialog", { name: "Protect a backup" });
async function enter(page, first = sample, second = first) {
  const panel = dialog(page);
  await panel.getByLabel("Backup passphrase", { exact: true }).fill(first);
  await panel.getByLabel("Repeat passphrase", { exact: true }).fill(second);
  await panel.getByRole("checkbox").check();
}
test("an administrator can download, match and independently recover a protected copy", async ({
  practice: p,
  page,
}, info) => {
  test.setTimeout(180000);
  await p.api("ledger", {
    patient_id: 1,
    description: "Demo payment reversal check",
    amount_cents: 9835,
    kind: "charge",
  });
  await open(p);
  await p.click("Protect a backup");
  const panel = dialog(page);
  await enter(page, "short");
  await p.click("Create protected copy");
  await expect(panel.getByRole("status")).toContainText("at least 16 characters");
  await enter(page, sample, "different");
  await p.click("Create protected copy");
  await expect(panel.getByRole("status")).toContainText("do not match");
  await enter(page);
  await panel.getByLabel("Repeat passphrase").fill(sample + " second");
  await expect(panel.getByRole("checkbox")).not.toBeChecked();
  await enter(page);
  const downloading = page.waitForEvent("download", { timeout: 100000 });
  await p.click("Create protected copy");
  const file = await downloading;
  expect(file.suggestedFilename()).toBe("enamel-backup.sqlite3.age");
  const archive = info.outputPath(file.suggestedFilename());
  const destination = info.outputPath("fresh.sqlite3");
  await file.saveAs(archive);
  await expect(panel).toHaveCount(0);
  const body = readFileSync(archive);
  expect(body.subarray(0, 22).toString()).toBe("age-encryption.org/v1\n");
  for (const term of [sample, "SQLite format 3", "Demo payment reversal check"])
    expect(body.includes(term)).toBeFalsy();
  const result = page.locator("#recovery-result");
  await expect(result).toContainText("Protected download prepared");
  await page.getByLabel("Backup file", { exact: true }).setInputFiles(archive);
  await p.click("Compare saved file");
  await expect(result).toContainText("Saved file matches verified download");
  await expect(result).toContainText("age · encrypted SQLite");
  await expect(result).toContainText("$98.35");
  await p.shot("protected-match");
  const [report] = await p.api("recovery/history");
  expect(report).toMatchObject({
    sha256: createHash("sha256").update(body).digest("hex"),
    bytes: body.length,
    staff: 1,
    patients: 4,
    account_cents: 9835,
    sessions: 0,
    protection: "age",
    trial: false,
  });
  expect(JSON.stringify(report)).not.toContain(sample);
  if (process.env.ENAMEL_EVIDENCE) {
    copyFileSync(archive, join(process.env.ENAMEL_EVIDENCE, "checked-backup.age"));
    writeFileSync(
      join(process.env.ENAMEL_EVIDENCE, "checked-backup-report.json"),
      JSON.stringify(report),
    );
  }
  const run = (operation, file, pass) =>
    spawnSync(binary, [operation, file, ...(pass === undefined ? [] : ["--passphrase-stdin"])], {
      env: { ...process.env, ENAMEL_DB: destination },
      encoding: "utf8",
      timeout: 50000,
      input: pass === undefined ? "" : pass + "\r\n",
    });
  const refused = run("--restore-backup", archive, "incorrect example passphrase");
  expect(refused.status, refused.stderr).toBe(1);
  expect(refused.stderr).toContain("Cannot verify this protected backup");
  expect(refused.stderr).not.toContain("incorrect example passphrase");
  expect(existsSync(destination)).toBeFalsy();
  const checked = run("--verify-backup", archive, sample);
  expect(checked.status, checked.stderr).toBe(0);
  expect(checked.stdout + checked.stderr).not.toContain(sample);
  expect(report).toMatchObject(JSON.parse(checked.stdout));
  const recovered = run("--restore-backup", archive, sample);
  expect(recovered.status, recovered.stderr).toBe(0);
  expect(JSON.parse(recovered.stdout)).toMatchObject({
    verified: true,
    source_sha256: report.sha256,
    restored: { sessions: 0, account_cents: 9835, ledger: 1 },
  });
  const unprotected = run("--verify-backup", destination);
  expect(unprotected.status, unprotected.stderr).toBe(0);
  expect(JSON.parse(unprotected.stdout)).toMatchObject({
    patients: 4,
    sessions: 0,
    ledger: 1,
    account_cents: 9835,
  });
  const collision = run("--restore-backup", archive, sample);
  expect(collision.status, collision.stderr).toBe(1);
  expect(readFileSync(archive).equals(body)).toBeTruthy();
});
test("phone backup dialog forgets passphrases on escape, failure and sign-out", async ({
  page,
  practice: p,
}) => {
  await open(p);
  await page.setViewportSize({ width: 375, height: 760 });
  await p.shot("protected-phone");
  await p.click("Protect a backup");
  const panel = dialog(page);
  await p.shot("protected-prompt");
  expect(await panel.evaluate((e) => e.scrollWidth <= e.clientWidth + 1)).toBeTruthy();
  await enter(page);
  await page.keyboard.press("Escape");
  await expect(panel).toHaveCount(0);
  await p.click("Protect a backup");
  await expect(panel.getByLabel("Backup passphrase")).toHaveValue("");
  await enter(page);
  await page.route("**/api/recovery/protected", (route) =>
    route.fulfill({ status: 409, json: { error: "Backup unavailable. Please try again." } }),
  );
  await p.click("Create protected copy");
  await expect(panel.getByRole("status")).toContainText("Backup unavailable");
  await expect(panel.getByLabel("Backup passphrase")).toHaveValue("");
  await expect(panel.getByLabel("Repeat passphrase")).toHaveValue("");
  await expect(panel.getByRole("checkbox")).not.toBeChecked();
  await enter(page);
  await page.evaluate(() => window.dispatchEvent(new Event("enamel-logout")));
  await expect(panel).toHaveCount(0);
  expect(await page.evaluate(() => JSON.stringify([localStorage, sessionStorage]))).not.toContain(
    sample,
  );
});
test("require an encrypted file and reject an interrupted download or a plain response", async ({
  page,
  practice: p,
}) => {
  await open(p);
  const downloads = [];
  page.on("download", (file) => downloads.push(file.suggestedFilename()));
  await page.route("**/api/recovery/protected", (route) =>
    route.fulfill({ status: 200, body: "SQLite format 3\0demo" }),
  );
  await p.click("Protect a backup");
  await enter(page);
  await p.click("Create protected copy");
  await expect(dialog(page).getByRole("status")).toContainText("Missing encrypted backup");
  await page.unroute("**/api/recovery/protected");
  let finish;
  const ready = new Promise((resolve) => {
    finish = resolve;
  });
  const request = page.waitForRequest("**/api/recovery/protected");
  await page.route("**/api/recovery/protected", async (route) => {
    await ready;
    await route.fulfill({ status: 200, body: "age-encryption.org/v1\nDemo data" });
  });
  await enter(page);
  await p.click("Create protected copy");
  await request;
  await expect(dialog(page).getByLabel("Backup passphrase")).toHaveValue("");
  await p.button("Cancel", dialog(page)).click();
  finish();
  await expect(dialog(page)).toHaveCount(0);
  await p.click("Refresh checks");
  await expect(page.getByText("No checks since this workspace started.")).toBeVisible();
  expect(downloads).toEqual([]);
});
