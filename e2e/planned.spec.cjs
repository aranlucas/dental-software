"use strict";
const { test, expect } = require("./practice.cjs");
async function plan(practice, page) {
  const { api } = practice;
  const first = await page.evaluate(() => dayOffset(localDate(), 4));
  const p = await api("procedures", {
    patient_id: 1,
    code: "DEMO-CHECK",
    description: "Another step",
    fee_cents: 1500,
  });
  const entry = (id, after_days, reason) => ({
    procedure_ids: [id],
    after_days,
    provider: "Dr. Morgan",
    operatory: "Room 1",
    duration_minutes: 30,
    reason,
    priority: "normal",
  });
  const plan = {
    name: "Care plan A",
    patient_id: 1,
    first_target: first,
    entries: [entry(3, 0, "Initial visit"), entry(p.id, 3, "Next visit")],
  };
  const { digest } = await api("sequences/preview", plan);
  const saved = await api("sequences/create", {
    plan,
    digest,
    confirm: true,
    request_id: "plan-tracker-enamel-01",
  });
  await api("appointment-queue", {
    patient_id: 4,
    reason: "Review dates",
    priority: "asap",
    provider: "Dr. Morgan",
    operatory: "Room 2",
    procedure_ids: [],
    duration_minutes: 40,
  });
  await page.evaluate(() => load());
  return { first, saved };
}
test("filter pending visits by sequence, code and target day, then follow a booking back after cancellation", async ({
  page,
  practice,
}) => {
  const { api, click, button, shot } = practice;
  const { first, saved } = await plan(practice, page);
  await click("Planned visits");
  const result = page.locator("#pvisit-results"),
    visits = result.locator("tbody tr"),
    status = page.getByRole("combobox", { name: "Visit status", exact: true });
  await expect(visits).toHaveCount(3);
  await status.selectOption("next");
  await expect(visits).toHaveCount(2);
  await status.selectOption("blocked");
  await expect(visits).toHaveCount(1);
  await expect(result).toContainText("DEMO-CHECK");
  await click("Reset filters");
  await page.getByLabel("First procedure code").fill("DEMO-E");
  await expect(visits).toHaveCount(1);
  await expect(visits).toContainText("Initial visit");
  await click("Reset filters");
  await page.getByLabel("Date filter").selectOption("target");
  await page.getByLabel("Through", { exact: true }).fill(first);
  await expect(visits).toHaveCount(1);
  await click("Reset filters");
  const q = saved.entries[0].queue_id;
  const booked = await api(`appointment-queue/${q}/book`, {
    revision: 1,
    start: first + "T14:00",
    provider: "Dr. Morgan",
    operatory: "Room 1",
  });
  await click("Refresh");
  await expect(visits).toHaveCount(2);
  await expect(visits.first()).toContainText("Next visit");
  await expect(visits.first()).toContainText("First to book");
  const a = booked.appointment;
  await api(`appointments/${a.id}/edit`, {
    status: "cancelled",
    expected_appointment: (await api("state")).appointments.find((v) => v.id === a.id),
  });
  await click("Refresh");
  await expect(visits).toHaveCount(3);
  await shot("planned-tracker");
  await status.selectOption("unscheduled");
  await expect(visits).toHaveCount(1);
  await expect(visits).toContainText("Initial visit");
  await expect(visits).toContainText("Queue changed since handoff");
  await button("Add task", visits.first()).click();
  await expect(practice.modal.locator("select[name=patient_id]")).toHaveValue("1");
  await page.keyboard.press("Escape");
  await page.setViewportSize({ width: 390, height: 844 });
  expect(await result.evaluate((e) => e.scrollWidth <= e.clientWidth + 1)).toBe(true);
  await visits.first().scrollIntoViewIfNeeded();
  await shot("planned-tracker-small");
});
test("search and print a subset of planned visits and open a provider availability search", async ({
  page,
  practice,
}) => {
  const { click, button, modal } = practice;
  const { first } = await plan(practice, page);
  await click("Planned visits");
  await page.getByLabel("Search planned visits").fill("Care plan A");
  await click("Print list");
  await expect(page.locator("#work-paper")).not.toContainText("Jamie Chen");
  await expect(page.locator("#work-paper")).toContainText("Next visit");
  await click("Close preview");
  await button("Find times", page.locator("#pvisit-results tbody tr").first()).click();
  await expect(modal.getByLabel("From date")).toHaveValue(first);
});
test("use the target day's room and home filters, and keep clinical codes out of reception exports", async ({
  page,
  practice,
}) => {
  const { click, api, fill } = practice;
  const { first } = await plan(practice, page);
  const { id } = await api("office/sites", {
    name: "East Office",
    active: true,
    code: "EAST",
    address: "123 Demo Way",
  });
  await api("office/home", { patient_id: 4, site_id: id });
  await api("office/rooms", { room: "Room 1", site_id: id, effective: first, reason: "New room" });
  await api("staff", {
    username: "front",
    display_name: "Demo desk",
    role: "receptionist",
    password: "Fictional-only-Desk-001",
  });
  await click("Sign out");
  await fill("Username", "front");
  await fill("Password", "Fictional-only-Desk-001");
  await click("Sign in");
  await click("Planned visits");
  const box = page.locator("#pvisit-work"),
    rows = box.locator("tbody tr");
  await expect(rows).toHaveCount(3);
  await expect(box).not.toContainText("DEMO-CHECK");
  await expect(box.getByLabel("First procedure code")).toHaveCount(0);
  await expect(box.getByRole("button", { name: "Visit sequences" })).toHaveCount(0);
  await box.getByLabel("Patient home office").selectOption(String(id));
  await expect(rows).toHaveCount(1);
  await expect(rows.first()).toContainText("Jamie Chen");
  await click("Reset filters");
  await box.getByLabel("Schedule location").selectOption(String(id));
  await expect(rows).toHaveCount(2);
  await expect(rows.first()).toContainText("East Office");
  const [file] = await Promise.all([page.waitForEvent("download"), click("Export CSV")]);
  const csv = await require("node:fs/promises").readFile(await file.path(), "utf8");
  expect(csv).toContain("Alex Rivera");
  expect(csv).not.toMatch(/Jamie Chen|DEMO-CHECK|Service codes|DEMO-EXAM/);
  await click("Reset filters");
  await expect(rows).toHaveCount(3);
});
