"use strict";
const { test, expect } = require("./practice.cjs");
const { spawnSync } = require("node:child_process");
const { readFileSync } = require("node:fs");
const { resolve } = require("node:path");
const binary = resolve(
  process.env.CARGO_TARGET_DIR || "target",
  "debug",
  process.platform === "win32" ? "enamel.exe" : "enamel",
);
async function open(p) {
  await p.click("Manage");
  await p.click("Backup & recovery");
}
async function set(p, mode = "either") {
  await p.click("Set reminders");
  await p.modal.getByRole("combobox", { name: "Qualifying copies" }).selectOption(mode);
  await p.modal.locator("[name=confirm]").check();
  await p.save("Save reminders");
}
async function saved(p, page, info) {
  const archive = info.outputPath("verified.sqlite3");
  const exporting = page.waitForEvent("download");
  await page.getByRole("link", { name: "Download practice copy" }).click();
  await (await exporting).saveAs(archive);
  await page.getByLabel("Backup file", { exact: true }).setInputFiles(archive);
  await p.click("Compare saved file");
  await p.click("Sign saved file check");
  await p.modal
    .getByRole("combobox", { name: "Where is the checked copy?" })
    .selectOption("external");
  await p.modal.locator("[name=confirm]").check();
  await p.save("Sign file check");
  return archive;
}
test("the reminder list responds to a matched backup, a new restore report, and retirement", async ({
  page,
  practice: p,
}, info) => {
  await open(p);
  await set(p);
  await p.click("Run recovery trial");
  await expect(page.locator("#recovery-result")).toContainText("Recovery trial passed");
  await expect(p.button("Sign saved file check")).toHaveCount(0);
  const dates = page.locator(".recovery-when");
  await expect(dates.filter({ hasText: "Due now" })).toHaveCount(2);
  await p.click("Inbox");
  await p.click("My work");
  const work = page.locator("#wd-result");
  await expect(work).toContainText("Check a saved practice backup");
  await expect(work).toContainText("Rehearse a practice restore");
  await work.locator('[data-work="recovery-home"]').first().click();
  const archive = await saved(p, page, info);
  await expect(dates.filter({ hasText: "Due now" })).toHaveCount(1);
  const log = page.locator("#recovery-log");
  await expect(log).toContainText("Separate device");
  const result = spawnSync(binary, ["--restore-backup", archive], {
    env: { ...process.env, ENAMEL_DB: info.outputPath("new.sqlite3") },
    encoding: "utf8",
    timeout: 15000,
  });
  expect(result.status, result.stderr).toBe(0);
  const json = JSON.parse(result.stdout);
  await p.click("Record rehearsal");
  const report = p.modal.getByLabel("Restore report JSON");
  await report.fill(JSON.stringify({ ...json, restored: { ...json.restored, ledger: 999 } }));
  for (const box of await p.modal.getByRole("checkbox").all()) await box.check();
  await p.button("Sign rehearsal", p.modal).click();
  await expect(page.locator("#form-error")).toContainText("counts or balances differ");
  await report.fill(result.stdout);
  await p.save("Sign rehearsal");
  await expect(dates.filter({ hasText: "Next check" })).toHaveCount(2);
  await log.scrollIntoViewIfNeeded();
  await p.shot("recovery-histories");
  await p.click("View check");
  await expect(p.modal).toContainText(json.restored.sha256);
  await p.modal.getByRole("button", { name: "Cancel" }).click();
  await p.click("Inbox");
  await p.click("My work");
  await expect(work).not.toContainText("Check a saved practice backup");
  await expect(work).not.toContainText("Rehearse a practice restore");
  await open(p);
  await p.click("Retire copy");
  await p.modal.locator("[name=reason]").selectOption("unavailable");
  await p.modal.locator("[name=confirm]").check();
  await p.save("Retire copy");
  await expect(dates.filter({ hasText: "Due now" })).toHaveCount(2);
  await expect(log).toContainText("Retired");
  await expect(log.getByRole("button", { name: "Record rehearsal" })).toHaveCount(0);
  await expect(log.getByRole("button", { name: "Retire copy" })).toHaveCount(0);
  const csv = page.waitForEvent("download");
  await p.click("Export check log");
  const path = info.outputPath("checks.csv");
  await (await csv).saveAs(path);
  expect(readFileSync(path, "utf8")).toContain(json.restored.sha256);
  expect(readFileSync(path, "utf8")).toContain("Unavailable or passphrase lost");
  expect(readFileSync(path, "utf8")).not.toContain(archive);
  expect(readFileSync(path, "utf8")).not.toContain("Alex Rivera");
});
test("encryption requirements and reminder changes on a phone keep signed checks", async ({
  page,
  practice: p,
}, info) => {
  await open(p);
  await set(p, "protected");
  await saved(p, page, info);
  await page.setViewportSize({ width: 390, height: 790 });
  const log = page.locator("#recovery-log");
  await expect(log).toContainText("Needs encryption");
  await expect(page.locator(".recovery-when").filter({ hasText: "Due now" })).toHaveCount(2);
  await log.scrollIntoViewIfNeeded();
  await p.shot("recovery-history-phone");
  expect(
    await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth + 1),
  ).toBeTruthy();
  await set(p, "off");
  await expect(page.locator(".recovery-when").filter({ hasText: "Off" })).toHaveCount(2);
  await log.getByText(/Reminder history/).click();
  await expect(log).toContainText("Protected copies only");
  await expect(log).toContainText("Reminders off");
  await expect(log).toContainText("Separate device");
});
test("a concurrent update can change reminder settings before a stale review is signed", async ({
  page,
  practice: p,
}) => {
  await open(p);
  await p.click("Set reminders");
  await p.api("recovery/record", {
    action: "policy",
    previous_id: null,
    mode: "either",
    copy_days: 8,
    drill_days: 60,
    separate: true,
    request_id: "demo-other-admin-changed-policy",
    confirm: true,
  });
  await p.modal.locator("[name=confirm]").check();
  await p.button("Save reminders", p.modal).click();
  await expect(page.locator("#form-error")).toContainText("backup reminders changed");
  expect((await p.api("state")).backup_plans).toHaveLength(1);
});
