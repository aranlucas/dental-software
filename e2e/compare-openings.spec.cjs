"use strict";
const { test, expect } = require("./practice.cjs");
async function setup(p, page) {
  const date = await page.evaluate(() => dayOffset(localDate(), 3));
  async function add(code, operatory, provider, start, end) {
    await p.api("operatories", { name: operatory, active: true });
    const office = await p.api("office/sites", {
      code,
      name: `Clinic ${code}`,
      active: true,
      address: `45 ${code} Street`,
    });
    await p.api("office/rooms", {
      site_id: office.id,
      room: operatory,
      effective: date,
      reason: "First assignment",
    });
    await p.api("schedules", {
      provider,
      operatory,
      start: date + "T" + start,
      end: date + "T" + end,
      kind: "working",
      status: "active",
      reason: "Staffed hours",
    });
    return office;
  }
  const east = await add("EAST", "North chair", "Dr. Lane", "09:00", "17:00");
  const west = await add("WEST", "South chair", "Dr. Park", "08:00", "12:00");
  await p.api("office/home", { patient_id: 1, site_id: east.id, note: "Preferred clinic" });
  const type = await p.api("office/types", {
    minutes: 30,
    reason: "Review treatment",
    name: "Short visit",
    provider: "",
    room: "",
    color: "teal",
    priority: "normal",
    active: true,
  });
  await page.evaluate(() => load());
  await p.click("Compare openings");
  const form = page.locator("#co-search");
  await form.getByLabel("From date").fill(date);
  await form.getByLabel("Through date").fill(date);
  await form.getByLabel("Visit type").selectOption(String(type.id));
  return { date, form, east, west, type };
}
test("compare the first opening at two offices, page by time, use the home office filter and book with the original visit type", async ({
  practice: p,
  page,
}) => {
  const { date, form, type } = await setup(p, page);
  await p.click("Find openings");
  const results = page.locator("#co-results"),
    cards = results.locator("article");
  await expect(cards).toHaveCount(2);
  await expect(cards.first()).toContainText("Clinic WEST");
  await expect(cards.last()).toContainText("Home office");
  await expect(results).toContainText("1–30 of 46 options");
  await cards.first().scrollIntoViewIfNeeded();
  await p.shot("openings-comparison");
  await p.click("More times");
  await expect(results).toContainText("31–46 of 46 options");
  await p.click("Home office only");
  await expect(cards).toHaveCount(0);
  await form.getByLabel("Earliest start").fill("09:45");
  await form.getByLabel("Finish by").fill("11:00");
  await p.click("Find openings");
  await expect(cards).toHaveCount(1);
  await expect(cards.first()).toContainText("Clinic EAST");
  await expect(cards.first()).toContainText("09:45–10:15");
  await p.button("Book opening", cards.first()).click();
  await expect(p.modal.locator(".co-selection")).toContainText("Clinic EAST");
  await expect(p.modal.locator("[name=visit_type_id]")).toHaveValue(String(type.id));
  await expect(p.modal.getByLabel("Reason", { exact: true })).toHaveValue("Review treatment");
  await p.click("Cancel");
  await p.button("Book opening", cards.first()).click();
  await expect(p.modal.locator("[name=visit_type_id]")).toHaveValue(String(type.id));
  await p.save();
  await expect(cards).toHaveCount(0);
  const state = await p.api("state");
  const visit = state.appointments.at(-1);
  expect(visit).toMatchObject({
    patient_id: 1,
    start: date + "T09:45",
    end: date + "T10:15",
    provider: "Dr. Lane",
    operatory: "North chair",
    visit_type_id: type.id,
  });
  expect(visit).not.toHaveProperty("expected_search_office");
  await p.click("Find openings");
  await expect(cards.first()).toContainText("10:15–10:45");
});
test("a change of office after searching leaves the appointment draft editable on a phone", async ({
  practice: p,
  page,
}) => {
  const { west } = await setup(p, page);
  await page.setViewportSize({ width: 390, height: 840 });
  await p.shot("compare-filter-mobile");
  expect(
    await page.evaluate(() => document.documentElement.scrollWidth - innerWidth),
  ).toBeLessThanOrEqual(1);
  await p.click("Find openings");
  const card = page.locator("#co-results article").first();
  await expect(card).toContainText("Clinic WEST");
  await card.scrollIntoViewIfNeeded();
  await p.shot("compare-results-mobile");
  await p.button("Book opening", card).click();
  await p.fill("Reason", "Local booking draft");
  await p.api("office/sites", {
    id: west.id,
    revision: west.revision,
    name: "Moved office",
    code: "WEST",
    active: true,
    address: "New address",
  });
  await p.click("Save changes");
  await expect(page.locator("#form-error")).toContainText("office changed");
  await expect(p.modal.getByLabel("Reason", { exact: true })).toHaveValue("Local booking draft");
  expect((await p.api("state")).appointments).toHaveLength(4);
});
test("ignore late openings for the previous patient and retain no selection when filters change", async ({
  practice: p,
  page,
}) => {
  await setup(p, page);
  let release;
  const wait = new Promise((done) => {
    release = done;
  });
  await page.route(
    "**/api/scheduling/compare",
    async (route) => {
      const r = await route.fetch();
      await wait;
      await route.fulfill({ response: r });
    },
    { times: 1 },
  );
  const started = page.waitForRequest((req) => req.url().endsWith("/api/scheduling/compare"));
  await p.click("Find openings");
  await started;
  const completed = page.waitForResponse((r) => r.url().endsWith("/api/scheduling/compare"));
  try {
    await page.locator("#patient-select").selectOption("4");
    await expect(page.locator(".co-wrap")).toContainText("Jamie Chen");
  } finally {
    release();
  }
  await completed;
  await expect(page.locator("#co-results article")).toHaveCount(0);
  await p.click("Find openings");
  await expect(page.locator("#co-results article")).toHaveCount(2);
  await page.locator("#co-search [name=provider]").selectOption("Dr. Lane");
  await expect(page.locator("#co-results article")).toHaveCount(0);
  await p.click("Find openings");
  await expect(page.locator("#co-results article")).toHaveCount(1);
  await p.button("Book opening", page.locator("#co-results article")).click();
  await expect(p.modal.locator("[name=patient_id]")).toHaveValue("4");
});
