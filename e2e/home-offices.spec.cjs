"use strict";
const { test, expect } = require("./practice.cjs");
async function setup(p, page) {
  const add = (code) =>
    p.api("office/sites", {
      name: `Sample ${code}`,
      code,
      active: true,
      hours: "Mon–Fri",
      phone: "555-0100",
      address: "Fictional",
      directions: "Entry",
    });
  const east = await add("EAST"),
    west = await add("WEST");
  for (const [i, s] of [east, west].entries()) {
    await p.api("office/rooms", {
      room: `Room ${i + 1}`,
      site_id: s.id,
      effective: "2020-01-01",
      reason: "Sample setup",
    });
  }
  await page.evaluate(() => load());
  await p.click("Manage");
  await p.click("Offices");
  await p.click("Move patients");
  return { east, west };
}
async function selectOne(page, name) {
  await page.locator("#home-offices").getByLabel(name, { exact: true }).check();
}
async function accept(p) {
  await p.fill("Reason for move", "Patient preference");
  const keep = p.modal.getByLabel(/I reviewed visits/);
  if (await keep.count()) await keep.check();
  await p.modal.getByLabel("I verified each chart and the new home office.").check();
  await p.save("Move selected charts");
}
test("keep a selected patient across a filter, review the other office and retain the original visit", async ({
  practice: p,
  page,
}) => {
  const { east } = await setup(p, page);
  await selectOne(page, "Alex Rivera");
  await p.fill("Name, ID or birth date", "Jamie");
  await p.click("Apply filters");
  await expect(page.locator("#home-offices")).toContainText("1 outside this page");
  await selectOne(page, "Jamie Chen");
  await expect(page.locator("#ho-total")).toContainText("2 patients");
  await p.shot("homes-move");
  const before = await p.api("state");
  await p.click("Review move");
  await expect(p.modal).toContainText("Jamie Chen");
  await expect(p.modal).toContainText("Alex Rivera");
  await expect(p.modal).toContainText("Sample WEST");
  await expect(p.modal).not.toContainText("penicillin");
  await p.fill("Reason for move", "Patient preference");
  await p.modal.getByLabel("I verified each chart and the new home office.").check();
  await p.click("Move selected charts");
  await expect(p.modal).toBeVisible();
  expect((await p.api("state")).patient_sites).toEqual([]);
  await p.shot("homes-review");
  await accept(p);
  const s = await p.api("state");
  expect(s.patient_sites.map((x) => x.site_id)).toEqual([east.id, east.id]);
  expect(s.appointments).toEqual(before.appointments);
  expect(s.ledger).toEqual(before.ledger);
  await p.click("Review receipt");
  await expect(page.locator("#work-paper")).toContainText("Patient preference");
  await expect(page.locator("#work-paper")).toContainText("2 visits kept in place");
  await expect(page.locator("#work-paper")).not.toContainText("Alex Rivera");
  await p.click("Close preview");
  await p.click("Back to offices");
  await p.click("Patients");
  await p.click("Home office");
  await expect(page.locator("#content")).toContainText("Sample EAST");
  await expect(page.locator("#content")).toContainText("Patient preference");
});
test("a second desk reassigning a chart blocks all changes and retains the reason on a phone", async ({
  page,
  practice: p,
}) => {
  const { west } = await setup(p, page);
  await page.setViewportSize({ width: 390, height: 820 });
  await p.click("Select this page");
  await expect(page.locator("#ho-total")).toContainText("4 patients");
  await p.shot("homes-phone");
  expect(
    await page.evaluate(() => document.documentElement.scrollWidth - innerWidth),
  ).toBeLessThanOrEqual(1);
  await p.click("Review move");
  expect(await p.modal.evaluate((el) => el.scrollWidth - el.clientWidth)).toBeLessThanOrEqual(1);
  await p.api("office/home", { patient_id: 7, site_id: west.id, note: "From other desk" });
  await p.fill("Reason for move", "Requested at appointment");
  await p.modal.getByLabel(/I reviewed visits/).check();
  await p.modal.getByLabel("I verified each chart and the new home office.").check();
  await p.click("Move selected charts");
  await expect(page.locator("#form-error")).toContainText("assigned elsewhere");
  await expect(p.modal.getByLabel("Reason for move")).toHaveValue("Requested at appointment");
  const s = await p.api("state");
  expect(s.home_office_changes).toEqual([]);
  expect(s.patient_sites).toHaveLength(1);
});
test("unassign only one chart and require a second explicit decision", async ({
  page,
  practice: p,
}) => {
  const { east } = await setup(p, page);
  await p.api("office/home", { patient_id: 1, site_id: east.id, note: "Initial" });
  await page.evaluate(() => load());
  await page.getByLabel("Current home office").selectOption(String(east.id));
  await page.getByLabel("New home office").selectOption("");
  await selectOne(page, "Alex Rivera");
  await p.click("Review move");
  await p.modal.getByLabel("Remove the selected home office assignments.").check();
  await accept(p);
  expect((await p.api("state")).patient_sites.at(-1).site_id).toBeNull();
});
