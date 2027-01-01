"use strict";
const { test, expect } = require("./practice.cjs");
const fs = require("node:fs/promises");
test("report visit handoffs, drill down, print an aggregate and export only permitted data", async ({
  page,
  practice,
}) => {
  const { api, click, button, fill, shot } = practice;
  const s = await api("state");
  const day = s.appointments[0].start.slice(0, 10);
  for (const a of s.appointments.slice(0, 2))
    await api(`appointments/${a.id}/edit`, {
      expected_appointment: a,
      procedure_ids: [a.id + 1],
      status: "completed",
    });
  const now = Date.now(),
    ago = (n) => new Date(now - n * 60000).toISOString();
  await api("appointments/2/attendance", {
    action: "correct",
    revision: 0,
    reason: "Fictional prior times",
    times: { arrived_at: ago(53), seated_at: ago(29), dismissed_at: ago(2) },
  });
  await api("patients/1", { email: "" }, "PUT");
  async function post(action, more = {}) {
    const r = await api(`departures/day?day=${day}`),
      card = r.visits.find((a) => a.id === 2);
    return api("departures/update", {
      action,
      day,
      digest: card.digest,
      appointment_id: 2,
      patient_id: 1,
      request_id: `example-checkout-${action}-0001`,
      confirm: true,
      ...more,
    });
  }
  await post("take");
  await api("patients/1", { email: "new@example.test" }, "PUT");
  await post("finish", { decisions: { visit: "follow_up" }, due_date: day, dismiss: false });
  await post("review", { payment_outcome: "later" });
  await page.evaluate(() => load());
  await click("Reports");
  await click("Checkout report");
  const view = page.locator(".fl-page");
  await expect(view).toContainText("50%");
  await expect(view).toContainText("24 min");
  await expect(view).toContainText("Email · Resolved at checkout");
  await expect(view).toContainText("Collect later");
  await shot("checkout-report");
  await view.getByLabel("Group by").selectOption("room");
  await expect(button("Export visits")).toBeDisabled();
  await click("Apply filters");
  await click("Room 1");
  await expect(view).not.toContainText("Jamie Chen");
  await expect(view).toContainText("1 of 1 visits");
  await click("Print summary");
  const print = page.locator("#work-paper");
  await expect(print).toContainText("Room 1");
  await expect(print).not.toContainText("Alex Rivera");
  await expect(print).not.toContainText("Jamie Chen");
  await page.emulateMedia({ media: "print" });
  const tableWidths = await print
    .locator(".fl-paper th")
    .evaluateAll((cells) => cells.map((c) => c.getBoundingClientRect().width));
  expect(tableWidths.length).toBeGreaterThan(8);
  expect(Math.min(...tableWidths)).toBeGreaterThan(48);
  const pdf = await page.pdf({
    format: "Letter",
    margin: { top: "12mm", bottom: "12mm", left: "12mm", right: "12mm" },
  });
  if (process.env.ENAMEL_EVIDENCE)
    await fs.writeFile(
      require("node:path").join(process.env.ENAMEL_EVIDENCE, "checkout-report.pdf"),
      pdf,
    );
  expect(pdf.toString("latin1").match(/\/Type\s*\/Page\b/g)).toHaveLength(1);
  await page.emulateMedia({ media: "screen" });
  await click("Close preview");
  async function csv() {
    const [file] = await Promise.all([page.waitForEvent("download"), click("Export visits")]);
    return fs.readFile(await file.path(), "utf8");
  }
  const all = await csv();
  expect(all).toContain("Collect later");
  expect(all).not.toContain("Jamie Chen");
  expect(all).toContain("Alex Rivera");
  expect(all).not.toContain("new@example");
  await click("View visit");
  await expect(page.locator(".dp-detail")).toContainText("Alex Rivera");
  await api("staff", {
    username: "front",
    display_name: "Demo desk",
    role: "receptionist",
    password: "Fictional-password-Desk-123",
  });
  await click("Sign out");
  await fill("Username", "front");
  await fill("Password", "Fictional-password-Desk-123");
  await click("Sign in");
  await click("Reports");
  await click("Checkout report");
  await expect(view).toContainText("Jamie Chen");
  await expect(view).not.toContainText("Collect later");
  await expect(view.getByLabel("Account outcome")).toHaveCount(0);
  const desk = await csv();
  expect(desk).toContain("Jamie Chen");
  expect(desk).not.toContain("Collect later");
  expect(desk).not.toContain("Recorded account outcome");
});
