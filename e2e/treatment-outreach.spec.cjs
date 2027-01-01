"use strict";
const { test, expect } = require("./practice.cjs");
test("record an attempted call, return to its single team task and stop treatment outreach", async ({
  page,
  practice,
}) => {
  const { api, click, button, modal, save, shot } = practice;
  await click("Inbox");
  await click("Treatment outreach");
  const card = page.locator('[data-tc-id="1"]');
  await expect(card).toContainText("Alex Rivera");
  await card.locator("summary").first().click();
  await expect(card).toContainText("202-555-0110");
  await button("Record outcome", card).click();
  const methods = modal.getByLabel("Contact used"),
    outcome = modal.getByRole("combobox", { name: "Outcome", exact: true });
  await methods.selectOption({ label: "Alex Rivera · Email · demo0@example.com" });
  await expect(outcome.locator("option[value='left_message']")).toBeDisabled();
  await methods.selectOption({ label: "Alex Rivera · Phone · 202-555-0110" });
  await outcome.selectOption("left_message");
  await expect(modal.getByLabel("Review again on")).toBeVisible();
  await modal.getByLabel("Administrative note for staff").fill("Fictional attempt");
  await modal.getByRole("checkbox").check();
  await save("Save outcome");
  await expect(card).toContainText("Waiting");
  await expect(card).toContainText("1 attempt");
  await expect(card).not.toContainText("202-555");
  await click("Team tasks");
  await click("Review attempts");
  await expect(page.locator("#tc-results")).not.toContainText("Jamie Chen");
  await card.locator("summary").filter({ hasText: "Review history" }).click();
  await expect(card).toContainText("Fictional attempt");
  await shot("outreach-callback");
  await button("Stop outreach", card).click();
  await modal.getByLabel("Administrative note for staff").fill("Patient requested a stop");
  await modal.getByRole("checkbox").check();
  await save("Confirm change");
  await expect(card).toContainText("Stopped");
  const s = await api("state");
  expect(s.tasks.filter((t) => t.treatment_outreach).map((t) => t.status)).toEqual(["done"]);
  expect(s.communications).toHaveLength(1);
  expect(s.ledger).toHaveLength(0);
  await click("Treatment finder");
  const treatment = page.locator('[data-ub-chart="1"]');
  await expect(treatment).toContainText("Check contact");
  await expect(treatment.getByRole("checkbox")).toBeDisabled();
});
test("a scheduling contact can be withdrawn between review and save", async ({
  page,
  practice,
}) => {
  const { api, click, button, modal, shot } = practice;
  const today = await page.evaluate(() => localDate());
  const person = await api("people/contacts", {
    patient_id: 1,
    relative_id: 4,
    name: "Jamie Chen",
    relationship: "Spouse",
    phone: "555-0114",
    permissions: ["scheduling"],
    starts_on: today,
    attest: true,
    source: "Fictional intake",
  });
  await click("Inbox");
  await click("Treatment outreach");
  await page.setViewportSize({ width: 390, height: 840 });
  const card = page.locator('[data-tc-id="1"]');
  await card.locator("summary").first().click();
  await expect(card).toContainText("scheduling only");
  await expect(card).toContainText("555-0114");
  await card.scrollIntoViewIfNeeded();
  await shot("outreach-named");
  expect(
    await page.locator("#tc-board").evaluate((el) => el.scrollWidth <= el.clientWidth + 1),
  ).toBe(true);
  await button("Record outcome", card).click();
  await modal.getByLabel("Contact used").selectOption({ label: "Jamie Chen · Phone · 555-0114" });
  await modal.getByRole("combobox", { name: "Outcome", exact: true }).selectOption("connected");
  await modal.getByLabel("Administrative note for staff").fill("Fictional review");
  await modal.getByRole("checkbox").check();
  await api(`people/contacts/${person.id}/revoke`, {
    patient_id: 1,
    revision: 1,
    reason: "Change of contact",
  });
  await button("Save outcome", modal).click();
  await expect(page.locator("#form-error")).toContainText(
    "contact preferences or schedule changed",
  );
  expect((await api("state")).communications).toHaveLength(0);
});
