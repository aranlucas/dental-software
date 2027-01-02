"use strict";
const { test, expect } = require("./practice.cjs");
async function candidates(p, page) {
  const twin = await p.api("patients", {
    name: "Alex Rivera",
    dob: "1990-04-12",
    phone: "2025550110",
    email: "Demo@invalid.example",
    notes: "Private note",
    medical_alerts: "Private flag",
  });
  const relative = await p.api("patients", {
    name: "Jay Rivera",
    dob: "2010-04-01",
    guarantor_id: 1,
    phone: "202-555-0110",
  });
  await page.evaluate(() => load());
  await p.click("Patients");
  await p.click("Duplicate review");
  return { twin, relative };
}
test("review two charts, preserve the original records and recall the decision after a profile change", async ({
  page,
  practice: p,
}) => {
  const { twin } = await candidates(p, page);
  const queue = page.locator("#du-results");
  await expect(queue.locator("tbody tr")).toHaveCount(3);
  await queue.getByRole("button", { name: "Compare" }).first().click();
  const results = page.locator("#du-comparison");
  await expect(results).toContainText("Same birthdate");
  await expect(results).not.toContainText("Private note");
  await p.shot("compare-patients");
  await p.click("Record decision");
  await p.modal.locator("[name=outcome]").selectOption("same");
  await p.modal.locator("[name=preferred]").selectOption("1");
  await p.fill("Verification note", "Witnessed demo identity check");
  await p.modal.locator("[name=confirm]").check();
  await p.save("Save decision");
  await expect(results).toContainText("Same person");
  await expect(results).toContainText("Witnessed demo identity check");
  await p.click("Back to queue");
  await expect(queue.locator("tbody tr")).toHaveCount(2);
  const s = await p.api("state");
  expect(s.patients.find((r) => r.id === twin.id).status).toBe("active");
  await p.api("patients/" + twin.id, { name: "Alex Changed", phone: "2025550190" }, "PUT");
  await p.click("Reset");
  await expect(queue).toContainText("Profile changed");
  await queue.getByRole("button", { name: "Compare" }).first().click();
  await expect(results.locator(".du-links")).not.toContainText("Same name");
  await expect(results.locator(".du-links")).toContainText("Same birthdate");
  await expect(results).toContainText("Witnessed demo identity check");
});
test("a shared family phone is handled separately and a stale decision keeps the verification note on screen", async ({
  page,
  practice: p,
}) => {
  const { relative } = await candidates(p, page);
  await page.setViewportSize({ width: 390, height: 780 });
  await page.locator("#du-filters [name=evidence]").selectOption("conflict");
  await p.click("Apply filters");
  const rows = page.locator("#du-results tbody tr");
  await expect(rows).toHaveCount(2);
  await rows.first().getByRole("button", { name: "Compare" }).click();
  await expect(page.locator("#du-comparison")).toContainText("Same family");
  await p.shot("mobile-compare-patients");
  expect(
    await page.evaluate(() => document.documentElement.scrollWidth - innerWidth),
  ).toBeLessThanOrEqual(1);
  await p.click("Record decision");
  const modal = p.modal;
  await expect(modal.locator("[name=outcome] option[value=same]")).toHaveCount(0);
  await modal.locator("[name=outcome]").selectOption("different");
  const note = modal.locator("[name=reason]");
  await note.fill("Separate family members");
  await modal.locator("[name=confirm]").check();
  await p.api("patients/" + relative.id, { dob: "2011-04-04" }, "PUT");
  await p.button("Save decision", modal).click();
  await expect(modal.locator("#form-error")).toContainText("changed");
  await expect(note).toHaveValue("Separate family members");
  await page.keyboard.press("Escape");
  await p.click("Back to queue");
  await expect(rows).toHaveCount(2);
});
test("review any two charts and recall a dated follow-up from the queue", async ({
  page,
  practice: p,
}) => {
  await p.click("Patients");
  await p.click("Duplicate review");
  await p.click("Choose two charts");
  await p.modal.locator("[name=right]").selectOption("4");
  await p.button("Compare charts", p.modal).click();
  await expect(p.modal).not.toBeVisible();
  await p.click("Record decision");
  await p.modal.locator("[name=outcome]").selectOption("later");
  await p.fill("Verification note", "Check the original registration");
  await p.modal.locator("[name=confirm]").check();
  await p.save("Save decision");
  await expect(page.locator("#du-comparison")).toContainText("Check later");
  await p.click("Back to queue");
  await page.locator("#du-filters [name=filter]").selectOption("due");
  await p.click("Apply filters");
  await expect(page.locator("#du-results tbody")).toContainText("Jamie Chen");
  await expect(page.locator("#du-results tbody")).toContainText("Due ·");
});
