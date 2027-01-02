"use strict";
const { test, expect } = require("./practice.cjs");
test("only offer a two-provider visit when both work at the booked office, even if the visiting provider covers another chair", async ({
  page,
  practice: p,
}) => {
  const when = await page.evaluate(() => dayOffset(localDate(), 5));
  const office = (code) => p.api("office/sites", { name: `Clinic ${code}`, code, active: true });
  const north = await office("North"),
    south = await office("South");
  async function chair(operatory, office, provider, start, end) {
    await p.api("operatories", { name: operatory, active: true });
    await p.api("office/rooms", {
      site_id: office.id,
      room: operatory,
      effective: when,
      reason: "Suite setup",
    });
    await p.api("schedules", {
      operatory,
      provider,
      start: `${when}T${start}`,
      end: `${when}T${end}`,
      kind: "working",
      status: "active",
      reason: "Office coverage",
    });
  }
  await chair("Hygiene North", north, "Cameron", "08:00", "12:00");
  await chair("South suite", south, "Dr. Smith", "08:00", "12:00");
  await page.evaluate(() => load());
  await p.click("Compare openings");
  const q = page.locator("#co-search"),
    out = page.locator("#co-results");
  await q.getByLabel("From date").fill(when);
  await q.getByLabel("Through date").fill(when);
  await q.getByLabel("Minutes", { exact: true }).fill("30");
  await q.getByLabel("Treating provider").selectOption("Cameron");
  await q.getByLabel("Second provider").selectOption("Dr. Smith");
  await expect(q.locator("#co-coverage")).toContainText("same office");
  await p.click("Find openings");
  await expect(out).toContainText("No matching openings");
  await chair("North surgery", north, "Dr. Smith", "09:30", "10:00");
  await p.click("Find openings");
  await expect(out).toContainText("1–1 of 1");
  await expect(out).toContainText("09:30–10:00");
  await expect(out).toContainText("Cameron + Dr. Smith");
  await p.button("Book opening", out).first().click();
  await expect(p.modal.locator('[name="secondary_provider"]')).toHaveValue("Dr. Smith");
  await p.modal.locator('[name="reason"]').fill("Fictional follow-up");
  await p.save();
  expect((await p.api("state")).appointments.at(-1)).toMatchObject({
    operatory: "Hygiene North",
    provider: "Cameron",
    secondary_provider: "Dr. Smith",
    start: `${when}T09:30`,
  });
});
