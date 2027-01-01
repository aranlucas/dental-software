"use strict";
const { test, expect } = require("./practice.cjs");
test("preview visit details for selected family members, print a dated statement and withdraw it", async ({
  page,
  practice,
}) => {
  const { click, api, modal, save, shot, button, fill } = practice;
  const m = await api("patients", { name: "Morgan Rivera", guarantor_id: 1 });
  const [past, next] = await page.evaluate(() => [
    dayOffset(localDate(), -3),
    dayOffset(localDate(), 7),
  ]);
  await api("ledger", {
    patient_id: 1,
    kind: "charge",
    amount_cents: 1500,
    description: "Internal billing discussion",
    service_date: past,
  });
  await api("procedures/3/complete", {});
  await api("ledger", {
    patient_id: 1,
    kind: "payment",
    amount_cents: -5000,
    description: "Private payment reference",
  });
  await api("ledger", {
    patient_id: m.id,
    kind: "adjustment",
    amount_cents: -200,
    description: "Family credit from another person",
  });
  await api("appointments", {
    patient_id: m.id,
    provider: "Dr. Morgan",
    operatory: "Room 1",
    start: `${next}T09:00`,
    end: `${next}T10:00`,
    reason: "Private reason",
  });
  await page.evaluate(() => load());
  await click("Finance");
  await click("Visit statement");
  const out = modal.locator("#wo-result");
  await expect(modal.getByLabel("Morgan Rivera")).not.toBeChecked();
  await click("Preview walkout");
  await expect(out).toContainText("Alex Rivera");
  await expect(out).toContainText("$35.00");
  for (const excluded of ["Morgan Rivera", "Previous balance", "Next appointment", "$15.00"])
    await expect(out).not.toContainText(excluded);
  await modal.getByLabel("Morgan Rivera").check();
  await expect(out).toBeEmpty();
  await modal.getByLabel("Include previous and closing balances").check();
  await modal.getByLabel("Show each next appointment").check();
  await fill(
    "Patient message (optional)",
    "Thank you for visiting.\nCall our office with any questions.",
  );
  await click("Preview walkout");
  await expect(out).toContainText("Morgan Rivera");
  await expect(out).toContainText("Selected accounts combined");
  await expect(out).toContainText("$48.00");
  await expect(out).toContainText("Next appointment");
  await expect(out).toContainText(`${next} 09:00`);
  await modal.getByLabel(/verified permission/).check();
  await save("Save walkout");
  const s = await api("state");
  expect(s.walkouts).toHaveLength(1);
  expect(s.statements).toHaveLength(0);
  const record = s.walkouts[0];
  await click(`Print walkout #${record.id}`);
  const copy = page.locator("#work-paper .wo-page");
  await expect(copy).toContainText("Family visit statement");
  await expect(copy).toContainText("Alex Rivera");
  await expect(copy).toContainText("Morgan Rivera");
  await expect(copy).toContainText("DEMO-EXAM");
  await expect(copy).toContainText("Closing balance");
  await expect(copy).toContainText("$48.00");
  await expect(copy).toContainText("Call our office");
  for (const text of [
    "Internal billing",
    "Private payment",
    "Private reason",
    "Family credit from another person",
    "Jamie Chen",
  ])
    await expect(copy).not.toContainText(text);
  await shot("walkout-family");
  const file = await page.pdf({
    format: "Letter",
    margin: { left: "15mm", right: "15mm", top: "14mm", bottom: "14mm" },
  });
  expect(file.toString("latin1").match(/\/Type\s*\/Page\b/g)?.length).toBe(1);
  if (process.env.ENAMEL_EVIDENCE)
    await require("node:fs/promises").writeFile(
      require("node:path").join(process.env.ENAMEL_EVIDENCE, "walkout-family.pdf"),
      file,
    );
  await click("Close preview");
  await click("Withdraw");
  await fill("Withdrawal reason", "Patient requested a separate receipt");
  await modal.getByRole("checkbox").check();
  await save("Withdraw walkout");
  await expect(button(`Print walkout #${record.id}`)).toHaveCount(0);
  const after = await api("state");
  expect(after.walkouts[0].status).toBe("withdrawn");
  expect(after.ledger).toEqual(s.ledger);
});
test("return a stale walkout for review after another desk enters a payment", async ({
  page,
  practice,
}) => {
  const { click, api, modal, save } = practice;
  await api("procedures/3/complete", {});
  await page.evaluate(() => load());
  await click("Account");
  await click("Walkouts");
  await click("New walkout");
  await click("Preview walkout");
  await modal.getByLabel(/verified permission/).check();
  await api("ledger", {
    patient_id: 1,
    kind: "payment",
    amount_cents: -4500,
    description: "New payment",
  });
  await click("Save walkout");
  await expect(page.locator("#form-error")).toContainText("changed");
  await click("Preview walkout");
  await expect(modal).toContainText("$40.00");
  await expect(modal.getByLabel(/verified permission/)).not.toBeChecked();
  await modal.getByLabel(/verified permission/).check();
  await save("Save walkout");
  const s = await api("state");
  expect(s.walkouts).toHaveLength(1);
  expect(s.walkouts[0].snapshot.amounts.balance).toBeNull();
  expect(s.walkouts[0].snapshot.amounts.patient_payments).toBe(4500);
  await click("Inbox");
  await click("Patient portal");
  await click("Create patient pass");
  await modal.getByLabel("Visit statement (optional)").selectOption(String(s.walkouts[0].id));
  await click("Issue one-time pass");
  const pass = await page.getByLabel("Patient pass", { exact: true }).inputValue();
  await click("Sign out & open kiosk");
  await practice.fill("Patient pass", pass);
  await click("Open my portal");
  const copy = page
    .locator("section")
    .filter({ has: page.getByRole("heading", { name: "Visit statement" }) });
  await expect(copy).toContainText("DEMO-EXAM");
  await expect(copy).toContainText("$45.00");
  await expect(copy).not.toContainText("New payment");
  await expect(copy).not.toContainText("Closing balance");
  await expect(page.getByText("Current balance", { exact: true })).toHaveCount(0);
  await practice.shot("walkout-portal");
});
