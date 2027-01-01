"use strict";
const { test, expect } = require("./practice.cjs");
async function seated(practice) {
  const { api } = practice;
  const s = await api("state");
  await api("appointments/2/edit", {
    expected_appointment: s.appointments[0],
    procedure_ids: [3],
    time_locked: true,
  });
  await api("appointments/2/attendance", { action: "arrive", revision: 0 });
  await api("appointments/2/attendance", { action: "seat", revision: 1 });
}
test("carry a visit from the chair to checkout, reconcile the account and assign a return visit", async ({
  page,
  practice,
}) => {
  const { api, click, modal, save, fill, shot, button } = practice;
  await seated(practice);
  await page.evaluate(() => load());
  await click("Daily huddle");
  await click("Check out");
  const active = page.locator(".dp-detail");
  await expect(active).toContainText("Alex Rivera");
  await click("Review completion");
  await expect(modal).toContainText("DEMO-EXAM");
  await expect(modal).toContainText("New charges · $85.00");
  await modal.getByRole("checkbox").check();
  await save("Complete visit");
  await expect(active).toContainText("Ready");
  await click("Start checkout");
  await modal.getByRole("checkbox").check();
  await save("Start checkout");
  await expect(active).toContainText("with Practice Admin");
  await shot("checkout-started");
  await click("Update contact");
  await fill("Phone", "555-0199");
  await modal.getByRole("checkbox").check();
  await save("Update contact");
  await expect(active).toContainText("Phone and email on file");
  await click("Record review");
  await modal.getByLabel("Payment outcome").selectOption("later");
  await modal.getByRole("checkbox").check();
  await save("Record review");
  await expect(active).toContainText("Reviewed by Practice Admin");
  await api("ledger", {
    kind: "payment",
    patient_id: 1,
    amount_cents: -1200,
    description: "Demo payment",
  });
  await click("Refresh");
  await expect(active).toContainText("Account activity changed");
  await expect(active).toContainText("$73.00");
  await click("Finish checkout");
  await modal.getByLabel("Return visit").selectOption("follow_up");
  await expect(modal.getByLabel("Follow up on")).toBeVisible();
  await modal.getByLabel("Assign follow-up").selectOption("1");
  await expect(modal.getByLabel("Record dismissal now")).toBeChecked();
  await modal.getByLabel(/I reviewed the visit/).check();
  await save("Finish checkout");
  await expect(active).toContainText("Checked out");
  await active.locator("summary").click();
  await expect(active).toContainText("Dismissal recorded");
  const st = await api("state");
  expect(st.ledger.map((x) => x.amount_cents)).toEqual([8500, -1200]);
  expect(st.tasks.at(-1)).toMatchObject({
    assignee: { id: 1 },
    patient_id: 1,
    title: "Visit #2 · Arrange a return visit",
  });
  expect(st.patients[0].phone).toBe("555-0199");
  await page.setViewportSize({ width: 390, height: 844 });
  await page.evaluate(() => scrollTo(0, 0));
  await expect(page.locator(".work-sections [aria-pressed=true]")).toBeInViewport({ ratio: 0.9 });
  await shot("checkout-mobile");
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
  await expect(button("Reopen")).toBeVisible();
});
test("require a fresh checkout when another desk takes the visit and keep selection on the correct patient", async ({
  page,
  practice,
}) => {
  const { api, click, modal, button } = practice;
  const s = await api("state");
  await api("appointments/5/edit", {
    expected_appointment: s.appointments[1],
    status: "completed",
    procedure_ids: [6],
  });
  await page.evaluate(() => load());
  await click("Finance");
  await click("Visit checkout");
  await click("Start checkout");
  await expect(modal).toContainText("Jamie Chen");
  await expect(page.locator("#patient-select")).toHaveValue("4");
  const day = s.appointments[1].start.slice(0, 10),
    report = await api("departures/day?day=" + day);
  const visit = report.visits.find((x) => x.id === 5);
  await api("departures/update", {
    patient_id: 4,
    appointment_id: 5,
    day,
    action: "take",
    digest: visit.digest,
    confirm: true,
    request_id: "other-desk-checkout-111",
  });
  await modal.getByRole("checkbox").check();
  await button("Start checkout", modal).click();
  await expect(modal.locator("#form-error")).toContainText("checkout changed");
  await page.keyboard.press("Escape");
  await click("Refresh");
  await click("Visit statement");
  await expect(modal).toContainText("Jamie Chen is included");
  await expect(modal.getByLabel("Activity date")).toHaveValue(day);
});
