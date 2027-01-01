"use strict";
const { test, expect } = require("./practice.cjs");
const { createHmac } = require("node:crypto");
// A second implementation checks interoperability using only this test's
// temporary, randomly enrolled fictional account.
function authenticatorCode(base32) {
  const bits = [...base32]
    .map((c) => "ABCDEFGHIJKLMNOPQRSTUVWXYZ234567".indexOf(c).toString(2).padStart(5, "0"))
    .join("");
  const secret = Buffer.from(bits.match(/[01]{8}/g).map((s) => parseInt(s, 2)));
  const at = Buffer.alloc(8);
  at.writeBigUInt64BE(BigInt(Math.floor(Date.now() / 30000)));
  const mac = createHmac("sha1", secret).update(at).digest();
  const code = (mac.readUInt32BE(mac.at(-1) & 15) & 0x7fffffff) % 1000000;
  return String(code).padStart(6, "0");
}
test("enroll an authenticator, verify sign-in and use a recovery code only once", async ({
  page,
  practice,
}) => {
  const { click, fill, shot } = practice;
  const pw = "Fictional-only-passphrase";
  await click("My sign-in and sessions");
  await click("Set up authenticator");
  const dialog = page.locator("#factor-dialog");
  await fill("Your current password", pw);
  await click("Show setup key");
  const qr = dialog.locator("img");
  await expect(qr).toBeVisible();
  await expect.poll(() => qr.evaluate((img) => img.naturalWidth)).toBeGreaterThan(100);
  await expect(dialog.locator('input[type="password"]')).toBeHidden();
  const key = await dialog.locator("code").innerText();
  expect(key).toMatch(/^[A-Z2-7]{32}$/);
  await fill("Six-digit code", authenticatorCode(key));
  await dialog.getByRole("checkbox").check();
  await click("Enable two-factor sign-in");
  await expect(dialog.locator("#factor-codes code")).toHaveCount(8);
  const codes = await dialog.locator("#factor-codes code").allInnerTexts();
  await click("I saved my codes");
  await expect(dialog).toBeEmpty();
  await expect(page.locator(".factor-row")).toContainText("8 of 8");
  await shot("authenticator");
  await click("Sign out");
  const signIn = async () => {
    await fill("Username", "admin");
    await fill("Password", pw);
    await click("Sign in");
    await expect(page.getByRole("heading", { name: "Verify your sign-in" })).toBeVisible();
    expect(await page.evaluate(() => window.enamelSessionToken)).toBe("");
    await expect(page.locator("#content")).toBeEmpty();
  };
  await signIn();
  await click("Use a different account");
  await expect(page.locator("#auth-form input[name=password]")).toHaveValue("");
  await signIn();
  await shot("authenticator-signin");
  const code = page.locator("#auth-form input[name=factor_code]");
  await code.fill(codes[0]);
  await click("Verify code");
  await click("Continue to practice");
  await click("My sign-in and sessions");
  await expect(page.locator(".factor-row")).toContainText("7 of 8");
  await click("Sign out");
  await signIn();
  await code.fill(codes[0]);
  await click("Verify code");
  await expect(page.locator("#auth-error")).toContainText("Verification failed");
  await expect(code).toHaveValue("");
  await code.fill(codes[1]);
  await click("Verify code");
  await click("Continue to practice");
  await click("My sign-in and sessions");
  await click("Turn off");
  await fill("Your current password", pw);
  await fill("Your authenticator or recovery code", codes[2]);
  await practice.modal.getByRole("checkbox").check();
  await practice.save("Turn off two-factor sign-in");
  await expect(page.locator(".factor-row")).toContainText("Off");
});
