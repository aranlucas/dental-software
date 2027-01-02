"use strict";
const { test, expect } = require("./practice.cjs");
async function setup(p, page) {
  const add = (code) =>
    p.api("office/sites", {
      name: `Office ${code}`,
      code,
      active: true,
      phone: "555-0100",
      hours: "9–4",
      directions: "Front",
      address: "Example",
    });
  const east = await add("EAST"),
    west = await add("WEST");
  for (const [i, s] of [east, west].entries()) {
    await p.api("office/rooms", {
      room: `Room ${i + 1}`,
      site_id: s.id,
      effective: "2020-01-01",
      reason: "Sample",
    });
    await p.api("office/home", { patient_id: i ? 4 : 1, site_id: s.id, note: "Example" });
  }
  await page.evaluate(() => load());
  return { east, west };
}
async function choose(p, page, s, remember = false) {
  await page.getByRole("button", { name: /^Switch office,/ }).click();
  await p.modal.getByLabel("Working location").selectOption(s ? String(s.id) : "");
  if (remember) {
    await p.modal.getByLabel("Use this location at my next sign-in").check();
    await p.save("Use location");
  } else {
    await p.click("Use location");
    await expect(p.modal).toBeHidden();
  }
}
test("switch offices, keep a personal default across sign-ins, change a directory filter independently", async ({
  practice: p,
  page,
}) => {
  const { east, west } = await setup(p, page);
  await choose(p, page, east, true);
  await expect(page.locator("#office-filter")).toHaveValue(String(east.id));
  await expect(page.locator(".office-filter")).toContainText("2 active visits");
  await p.shot("office-choice");
  await p.click("Patients");
  const field = page.getByLabel("Home office filter");
  await expect(field).toHaveValue(String(east.id));
  const table = page.locator("#content .table-wrap");
  await expect(table).toContainText("Alex Rivera");
  await expect(table).not.toContainText("Jamie Chen");
  await field.selectOption("none");
  await expect(table).toContainText("Sam Taylor");
  await expect(table).not.toContainText("Alex Rivera");
  await p.click("Schedule");
  await expect(page.locator("#office-filter")).toHaveValue(String(east.id));
  await choose(p, page, west);
  await expect(page.locator("#office-filter")).toHaveValue(String(west.id));
  await p.click("Sign out");
  await p.fill("Username", "admin");
  await p.fill("Password", "Fictional-only-passphrase");
  await p.click("Sign in");
  await expect(page.locator("#office-filter")).toHaveValue(String(east.id));
  await page.setViewportSize({ width: 390, height: 810 });
  await choose(p, page, west);
  await p.shot("office-picker-phone");
  expect(
    await page.evaluate(() => document.documentElement.scrollWidth - innerWidth),
  ).toBeLessThanOrEqual(1);
  await p.api("state", undefined, "GET", 401);
  expect(
    await page.evaluate(async () => {
      await load();
      return state.my_office.site_id;
    }),
  ).toEqual(east.id);
  await expect(page.locator("#office-filter")).toHaveValue(String(west.id));
});
test("suggest a guarantor’s office, keep a deliberate override and record only the final choice", async ({
  practice: p,
  page,
}) => {
  const { east, west } = await setup(p, page);
  await choose(p, page, east);
  await p.click("Patients");
  await p.click("+ Add patient");
  const office = p.modal.getByLabel("Home office for new charts");
  await expect(office).toHaveValue(String(east.id));
  await p.modal.getByRole("combobox", { name: "Guarantor", exact: true }).selectOption("4");
  await expect(office).toHaveValue(String(west.id));
  await office.selectOption(String(east.id));
  await p.modal.getByRole("combobox", { name: "Guarantor", exact: true }).selectOption("");
  await p.modal.getByRole("combobox", { name: "Guarantor", exact: true }).selectOption("4");
  await expect(office).toHaveValue(String(east.id));
  await p.fill("Full name", "Reese Hollow");
  await p.fill("Date of birth", "2001-02-03");
  await p.save();
  const s = await p.api("state");
  expect(s.patients.at(-1).name).toEqual("Reese Hollow");
  expect(s.patient_sites.at(-1)).toMatchObject({
    patient_id: s.patients.at(-1).id,
    site_id: east.id,
  });
  await expect(page.locator("#content")).toContainText("Reese Hollow");
});
test("register a household under the selected office and verify the location before any write", async ({
  practice: p,
  page,
}) => {
  const { west } = await setup(p, page);
  await choose(p, page, west);
  await p.click("Patients");
  await p.click("Add household");
  await expect(page.getByLabel("Home office for new charts")).toHaveValue(String(west.id));
  for (const [i, name] of ["Quinn", "Blair"].entries()) {
    const card = page.locator("fieldset.hh-card").nth(i);
    await card.getByLabel("Given name").fill(name);
    await card.getByLabel("Surname").fill("Pines");
    await card.getByLabel("Date of birth").fill(`198${i}-09-20`);
  }
  await p.click("Review registration");
  await expect(page.locator(".hh-content")).toContainText(
    "Home office for all new charts · Office WEST",
  );
  expect((await p.api("state")).patient_sites).toHaveLength(2);
  await p.click("Confirm registration");
  await p.modal.locator("[name=confirm]").check();
  await p.save("Create charts");
  const s = await p.api("state");
  expect(s.patient_sites).toHaveLength(4);
  expect(s.patient_sites.slice(-2).map((r) => r.site_id)).toEqual([west.id, west.id]);
});
