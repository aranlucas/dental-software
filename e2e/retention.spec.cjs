"use strict";
const { test, expect } = require("./practice.cjs");
test("work multiple recalls once, schedule a callback and verify the hold in outreach", async ({
  page,
  practice,
}) => {
  const { api, click, modal, fill, save, shot } = practice;
  const { day } = await api("retention/queue");
  const person = await api("patients", {
    name: "Avery Return",
    mobile_phone: "202-555-0172",
    email: "example@example.test",
    primary_provider: "Morgan",
  });
  for (const kind of ["Exam", "Hygiene"])
    await api("recalls", { patient_id: person.id, kind, due_date: day });
  await page.evaluate(() => load());
  await click("Inbox");
  await click("Return list");
  const root = page.locator("#rt-page");
  await expect(root.locator(".rt-line")).toHaveCount(1);
  await click("Outreach settings");
  await fill("Attempts before review", "4");
  await save("Save settings");
  await expect(root).toContainText("0 of 4");
  await click("Review Avery Return");
  await expect(root).toContainText("202-555-0172");
  await expect(root).toContainText("Exam · " + day);
  await expect(root).toContainText("Hygiene · " + day);
  await expect(root.getByRole("button", { name: "Log text" })).toHaveCount(0);
  await shot("returns-review");
  await click("Log call");
  await modal.getByLabel("Contact outcome").selectOption("callback");
  const next = await modal.getByLabel("Return date").inputValue();
  await fill("Contact summary", "Asked us to call back");
  await fill("Internal note", "Afternoons work best");
  await modal.getByRole("checkbox").check();
  await save("Record attempt");
  await expect(root).toContainText("No patients match");
  await root.getByLabel("Review status").selectOption("waiting");
  await expect(root).toContainText(`Returns ${next}`);
  await page.setViewportSize({ width: 390, height: 844 });
  await click("Review Avery Return");
  await expect(root).toContainText("Afternoons work best");
  await expect(root).toContainText("1 of 4");
  await expect
    .poll(() => page.evaluate(() => document.documentElement.scrollWidth <= innerWidth))
    .toBe(true);
  await shot("returns-mobile");
  await click("Outreach");
  await expect(page.locator("#content")).not.toContainText("Avery Return");
  const s = await api("state");
  expect(s.tasks.filter((t) => t.patient_id === person.id && t.due_date === next)).toHaveLength(1);
});
test("review separate postal pages, keep preview read-only and log the approved mailing", async ({
  page,
  practice,
}) => {
  const { api, click, modal, fill, save } = practice;
  const { day } = await api("retention/queue");
  for (const [name, num] of [
    ["Jordan Example", 19],
    ["Leslie Demo", 37],
  ]) {
    const p = await api("patients", {
      name,
      address: num + " Sample Drive",
      city: "Demo City",
      postal_code: "99999",
    });
    await api("recalls", { patient_id: p.id, kind: "Checkup", due_date: day });
  }
  await page.evaluate(() => load());
  await click("Inbox");
  await click("Return list");
  await click("Select ready on page");
  await click("Prepare letters");
  await modal.getByRole("textbox", { name: "Letter text" }).fill("Please phone us to set a time.");
  await modal.getByRole("checkbox").check();
  await click("Preview letters");
  const sheets = page.locator("#work-paper .rt-letter");
  await expect(sheets).toHaveCount(2);
  await expect(sheets.first()).toContainText("Jordan Example");
  await expect(sheets.first()).not.toContainText("37 Sample Drive");
  await expect(sheets.last()).toContainText("37 Sample Drive");
  expect((await api("state")).return_events).toHaveLength(0);
  await click("Record mailing");
  await fill("Internal note", "Fictional mailing run");
  await modal.getByRole("checkbox").check();
  await save("Record letters");
  await expect(page.locator("#work-paper")).toBeHidden();
  await expect(page.locator("#rt-page")).toContainText("No patients match");
  expect((await api("state")).return_events).toHaveLength(2);
});
