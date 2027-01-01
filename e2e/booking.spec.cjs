"use strict";
const { test, expect } = require("./practice.cjs");
async function issue(practice, page) {
  const { click, modal } = practice;
  await click("Review invitation");
  await modal.getByLabel(/I verified the patient/).check();
  await click("Issue booking pass");
  await expect(page.getByLabel("Patient pass", { exact: true })).toBeVisible();
  const pass = await page.getByLabel("Patient pass", { exact: true }).inputValue();
  await click("Done");
  return pass;
}
async function enter(other, url, pass) {
  await other.goto(url + "/portal.html");
  await other.getByLabel("Patient pass", { exact: true }).fill(pass);
  await other.getByRole("button", { name: "Open my portal" }).click();
  await expect(other.locator(".booking-offer")).toBeVisible();
}
test("offer selected recall times across multiple days and let a patient choose one approved slot", async ({
  page,
  context,
  practice,
  practiceURL,
}) => {
  const { click, api, modal, shot } = practice;
  const due = await page.evaluate(() => dayOffset(localDate(), 5));
  await api("recalls", { patient_id: 1, kind: "Staff only", procedure_ids: [3], due_date: due });
  await page.evaluate(() => load());
  await click("Recall center");
  await click("Offer times");
  await expect(modal.locator('[name="from"]')).toHaveValue(due);
  await click("Find available times");
  await expect(modal).not.toBeVisible();
  const days = page.locator(".booking-day");
  await expect(days).toHaveCount(7);
  await days.nth(0).getByRole("checkbox").first().check();
  await days.nth(1).getByRole("checkbox").nth(1).check();
  await expect(page.locator("#booking-count")).toHaveText("2 times selected");
  await shot("booking-staff");
  const pass = await issue(practice, page);
  const other = await context.newPage();
  try {
    await other.setViewportSize({ width: 390, height: 830 });
    await enter(other, practiceURL, pass);
    await expect(other.locator("body")).not.toContainText("Staff only");
    await expect(other.locator(".booking-group")).toHaveCount(2);
    await expect(other.getByRole("button", { name: "Cancel this appointment" })).toHaveCount(0);
    expect(await other.evaluate(() => innerWidth >= document.documentElement.scrollWidth)).toBe(
      true,
    );
    if (process.env.ENAMEL_EVIDENCE)
      await other.screenshot({
        path: require("node:path").join(process.env.ENAMEL_EVIDENCE, "booking-patient.png"),
      });
    await other.locator(".booking-group button").last().click();
    await other.getByRole("button", { name: "Confirm booking" }).click();
    await expect(other.locator("#status")).toContainText(
      "Your appointment is booked and confirmed.",
    );
    await expect(other.locator(".booking-offer")).toHaveCount(0);
  } finally {
    await other.close();
  }
  const s = await api("state");
  expect(s.recalls[0].appointment_id).toBe(s.appointments[4].id);
  expect(s.appointments[4].procedure_ids).toEqual([3]);
  expect(s.appointments[4].confirmation).toBe("confirmed");
  expect(s.ledger).toEqual([]);
});
test("limit changes to a specific appointment and notify the team when the patient cancels", async ({
  page,
  context,
  practice,
  practiceURL,
}) => {
  const { click, api, modal } = practice;
  const day = await page.evaluate(() => dayOffset(localDate(), 5));
  await api("appointments", {
    patient_id: 1,
    start: day + "T10:00",
    end: day + "T10:30",
    reason: "Visit",
  });
  await page.evaluate(() => load());
  await click("Patient booking");
  await page
    .getByRole("row")
    .filter({ hasText: day })
    .getByRole("button", { name: "Offer cancellation" })
    .click();
  await click("Preview cancellation");
  await expect(modal).not.toBeVisible();
  const other = await context.newPage();
  try {
    await enter(other, practiceURL, await issue(practice, page));
    await other.getByRole("button", { name: "Cancel this appointment" }).click();
    await other.getByRole("button", { name: "Yes, cancel appointment" }).click();
    await expect(other.locator("#status")).toContainText("Your appointment was cancelled.");
  } finally {
    await other.close();
  }
  const s = await api("state");
  expect(s.appointments[4].status).toBe("cancelled");
  expect(s.appointments[0].status).toBe("scheduled");
  expect(s.tasks.at(-1).patient_id).toBe(1);
  expect(s.tasks.at(-1).title).toContain("Appointment cancelled");
});
test("offer a reschedule without releasing cancellation and retain linked procedures", async ({
  page,
  context,
  practice,
  practiceURL,
}) => {
  const { click, api, modal } = practice;
  const day = await page.evaluate(() => dayOffset(localDate(), 9));
  const old = await api("appointments", {
    patient_id: 1,
    start: day + "T13:15",
    end: day + "T14:00",
    reason: "Internal visit label",
    procedure_ids: [3],
  });
  await page.evaluate(() => load());
  await click("Patient booking");
  await page
    .getByRole("row")
    .filter({ hasText: day })
    .getByRole("button", { name: "Offer a move" })
    .click();
  await expect(modal.getByLabel("Visit minutes")).toHaveValue("45");
  await click("Find available times");
  await expect(modal).not.toBeVisible();
  await page.locator(".booking-day").first().getByRole("checkbox").first().check();
  const other = await context.newPage();
  try {
    await enter(other, practiceURL, await issue(practice, page));
    await expect(other.getByRole("button", { name: "Cancel this appointment" })).toHaveCount(0);
    await expect(other.locator("body")).not.toContainText("Internal visit label");
    await other.locator(".booking-group button").click();
    await other.getByRole("button", { name: "Confirm move" }).click();
    await expect(other.locator("#status")).toContainText(
      "Your appointment was moved and confirmed.",
    );
  } finally {
    await other.close();
  }
  const s = await api("state");
  const visit = s.appointments.at(-1);
  expect(s.appointments).toHaveLength(5);
  expect(visit.id).toBe(old.id);
  expect(visit.start).not.toBe(old.start);
  expect(visit.procedure_ids).toEqual([3]);
  expect(visit.confirmation).toBe("confirmed");
  expect(s.ledger).toEqual([]);
});
