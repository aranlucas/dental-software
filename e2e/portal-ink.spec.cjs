"use strict";
const { test, expect } = require("./practice.cjs");
async function draft({ api }) {
  const t = await api("form-templates/create", {
    title: "Appointment preferences",
    kind: "intake",
    body: "Choose how the practice should contact you.\nFictional information only.",
    fields: [
      { type: "text", label: "Best time to call", key: "when", required: true },
      { type: "checkbox", label: "Weekends are okay", key: "weekends", required: false },
    ],
  });
  return await api("patient-forms/create", { patient_id: 1, template_id: t.id });
}
async function enter({ page, practice, practiceURL }, print = false) {
  const f = await draft(practice);
  const { pass } = await practice.api("portal/issue", {
    patient_id: 1,
    form_ids: [f.id],
    allow_form_print: print,
    show_balance: false,
  });
  await page.goto(practiceURL + "/portal.html");
  await practice.fill("Patient pass", pass);
  await practice.click("Open my portal");
  await practice.click("Review form");
  await practice.fill("Best time to call", "After 5 pm");
  await practice.fill("Your full name", "Alex Rivera");
  await page.getByRole("checkbox", { name: /I reviewed/ }).check();
  await practice.click("Sign & submit");
  await practice.click("View signed form");
  return f;
}
async function draw(page) {
  const pad = page.locator(".case-ink canvas");
  await pad.scrollIntoViewIfNeeded();
  const box = await pad.boundingBox();
  const move = (x, y) =>
    page.mouse.move(box.x + x * box.width, box.y + y * box.height, { steps: 6 });
  await move(0.1, 0.74);
  await page.mouse.down();
  for (const p of [
    [0.3, 0.17],
    [0.34, 0.8],
    [0.5, 0.35],
    [0.6, 0.76],
    [0.72, 0.4],
    [0.84, 0.68],
  ])
    await move(...p);
  await page.mouse.up();
}

test("staff can offer printing for selected forms and guardians must sign the final answers", async ({
  page,
  practice,
}) => {
  const { click, fill, modal, shot } = practice;
  await draft(practice);
  await page.evaluate(() => load());
  await click("Inbox");
  await click("Patient portal");
  await click("Create patient pass");
  const print = modal.getByRole("checkbox", { name: /Offer printing of forms/ });
  const assign = modal.getByRole("checkbox", { name: /Appointment preferences/ });
  await expect(print).toBeDisabled();
  await assign.check();
  await print.check();
  await assign.uncheck();
  await expect(print).not.toBeChecked();
  await assign.check();
  await print.check();
  await click("Issue one-time pass");
  const pass = await page.getByLabel("Patient pass", { exact: true }).inputValue();
  await click("Sign out & open kiosk");
  await page.setViewportSize({ width: 375, height: 812 });
  await fill("Patient pass", pass);
  await click("Open my portal");
  await click("Review form");
  await fill("Best time to call", "Before 8");
  await fill("Your full name", "Parker Example");
  await page.getByRole("combobox", { name: "Signing as" }).selectOption("guardian");
  await fill("Relationship to patient", "Parent");
  await page.getByRole("combobox", { name: "Signature method" }).selectOption("drawn");
  const acknowledge = page.getByRole("checkbox", { name: /I reviewed/ });
  await draw(page);
  await acknowledge.check();
  await click("Clear drawing");
  await expect(acknowledge).not.toBeChecked();
  await acknowledge.check();
  await draw(page);
  await expect(acknowledge).not.toBeChecked();
  await acknowledge.check();
  await fill("Best time to call", "5 pm <after work>");
  await expect(acknowledge).not.toBeChecked();
  await acknowledge.check();
  await click("Sign & submit");
  await expect(page.locator("#problem")).toContainText("Finish the signature");
  await draw(page);
  await acknowledge.check();
  await shot("guardian-signature");
  await click("Sign & submit");
  await expect(page.locator("#status")).toContainText("signed and filed");
  await expect(page.locator("body")).not.toContainText("Parker Example");
  await click("Refresh");
  await click("View signed form");
  const doc = page.locator(".signed-form-copy");
  await expect(doc).toContainText("5 pm <after work>");
  await expect(doc).toContainText("Parker Example · Guardian (Parent)");
  await expect(doc.getByRole("img", { name: "Recorded signature" })).toBeVisible();
  expect(
    await page.locator("#modal").evaluate((el) => el.scrollWidth - el.clientWidth),
  ).toBeLessThanOrEqual(1);
  await shot("guardian-receipt");
  await page.evaluate(() => {
    window.print = () => {
      window.printed = document.getElementById("hs-print-output").textContent;
    };
  });
  await click("Print signed form");
  await expect.poll(() => page.evaluate(() => window.printed)).toContain("Parker Example");
  expect(await page.evaluate(() => window.printed)).not.toContain("Finish & sign out");
  await expect(page.locator("#hs-print-output")).toHaveCount(0);
  await click("Done");
  await click("Finish & sign out");
  await expect(page.locator("#fields")).toBeEmpty();
  await expect(page.locator("body")).not.toContainText("5 pm <after work>");
});
test("a correction prevents printing an older signed copy even when the copy is still open", async ({
  page,
  practice,
  practiceURL,
}) => {
  const f = await enter({ page, practice, practiceURL }, true);
  await expect(page.locator(".signed-form-copy")).toContainText("Typed signature");
  await practice.api(`patient-forms/${f.id}/correct`, {
    revision: 2,
    reason: "Private staff note",
  });
  await page.evaluate(() => {
    window.print = () => {
      window.printed = true;
    };
  });
  await practice.click("Print signed form");
  await expect(page.locator("#status")).toContainText("form changed");
  await expect(page.locator("#fields")).toBeEmpty();
  await practice.click("Refresh");
  await expect(practice.button("View signed form")).toHaveCount(0);
  await expect(page.locator("body")).not.toContainText("Private staff note");
  expect(await page.evaluate(() => window.printed)).toBeUndefined();
});
test("the default pass has no print button and idle sign-out clears the open copy", async ({
  page,
  practice,
  practiceURL,
}) => {
  await page.clock.install();
  await enter({ page, practice, practiceURL });
  await expect(page.locator(".signed-form-copy")).toContainText("After 5 pm");
  await expect(practice.button("Print signed form")).toHaveCount(0);
  await page.clock.fastForward(6 * 60 * 1000);
  await expect(page.locator("#fields")).toBeEmpty();
  await expect(page.locator("body")).not.toContainText("After 5 pm");
  await expect(practice.button("Open my portal")).toBeVisible();
});
