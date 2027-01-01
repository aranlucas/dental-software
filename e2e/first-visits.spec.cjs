"use strict";
const { test, expect } = require("./practice.cjs");
async function entry(practice, page) {
  const { api, click } = practice;
  const day = await page.evaluate(() => localDate());
  const q = await api("prospects/new", {
    received_on: day,
    channel: "walk_in",
    assignee_id: 1,
    next_on: day,
    note: "Private caller note",
    details: {
      contact: { name: "Sharon Example", dob: "1982-08-11", callback: "none", permission: false },
      interest: "First appointment",
    },
    request_id: "patient-inquiry-pending-1",
    confirm: true,
  });
  const view = await api("prospects/review", { id: q.id, revision: q.revision });
  const r = await api("prospects/register", {
    id: q.id,
    revision: q.revision,
    digest: view.digest,
    new_status: "prospective",
    note: "Reviewed this chart",
    assign_source: false,
    confirm: true,
    request_id: "pending-followup-review",
  });
  await click("First visits");
  await click("Refresh");
  await page
    .locator(".first-visits table")
    .getByRole("button", { name: "Review", exact: true })
    .click();
  return r;
}
async function save(p, msg) {
  await p.fill("Private review note", msg);
  await p.modal.getByLabel(/I verified the patient/).check();
  await p.save("Save review");
}
test("assign a reception review and book a first visit, then respond to cancellation without rewriting the original", async ({
  page,
  practice,
}) => {
  const { api, modal, click, fill, button, shot } = practice;
  const reg = await entry(practice, page);
  const day = await page.evaluate(() => dayOffset(localDate(), 4));
  await click("Review follow-up");
  await modal.getByLabel(/Create a shared team task/).check();
  await save(practice, "Private verification");
  await expect(page.locator(".first-visits")).toContainText("Open task #");
  await click("Review follow-up");
  await expect(modal.getByLabel(/Create a shared team task/)).toHaveCount(0);
  await button("Cancel", modal).click();
  await click("Book first visit");
  await fill("Visit start", day + "T13:00");
  await save(practice, "Verified appointment");
  await expect(page.locator(".first-visits")).toContainText("Booked first visit");
  await shot("first-visit");
  const after = await api("state");
  const v = after.appointments.find((x) => x.patient_id === reg.patient_id);
  expect(after.tasks.filter((t) => t.patient_id === reg.patient_id)).toHaveLength(1);
  expect(JSON.stringify(after.tasks)).not.toContain("Private verification");
  await api(`appointments/${v.id}/edit`, { expected_appointment: v, status: "cancelled" });
  await click("All first visits");
  await click("Refresh");
  await expect(page.locator(".first-visits table")).toContainText("Cancelled");
  await click("Review");
  await click("Book first visit");
  await fill("Visit start", day + "T14:00");
  await save(practice, "Rebooked after cancellation");
  await click("Open inquiry");
  await expect(page.locator(".inq-host")).toContainText(day + " 14:00");
  await click("First visit review");
  await click("Open visit");
  await expect(page.locator("#patient-select")).toHaveValue(String(reg.patient_id));
  const finalState = await api("state");
  expect(finalState.appointments.find((t) => t.id === v.id).status).toBe("cancelled");
  expect(finalState.prospect_registrations[0]).toEqual(reg);
});
test("explicitly link a later booking and check a concurrent visit change before crediting the inquiry", async ({
  page,
  practice,
}) => {
  const { api, click, fill, modal, button } = practice;
  const r = await entry(practice, page);
  const day = await page.evaluate(() => dayOffset(localDate(), 5));
  const v = await api("appointments", {
    patient_id: r.patient_id,
    start: day + "T08:30",
    end: day + "T09:00",
    provider: "Dr. Morgan",
    operatory: "Room 1",
    reason: "Later booking",
  });
  await click("Link scheduled visit");
  await modal.getByLabel("Scheduled visit").selectOption(String(v.id));
  await api(`appointments/${v.id}/edit`, {
    expected_appointment: v,
    start: day + "T10:00",
    end: day + "T10:30",
  });
  await fill("Private review note", "Previously reviewed");
  await modal.getByLabel(/I verified the patient/).check();
  await button("Save review", modal).click();
  await expect(modal.locator("#form-error")).toContainText("changed");
  await button("Cancel", modal).click();
  await page.setViewportSize({ width: 380, height: 780 });
  await click("Link scheduled visit");
  await modal.getByLabel("Scheduled visit").selectOption(String(v.id));
  await save(practice, "Later visit confirmed");
  await expect(page.locator(".first-visits")).toContainText("10:00");
  await click("Correct visit link");
  await save(practice, "Different service");
  await click("Close follow-up");
  await modal.getByLabel("Outcome").selectOption("no_visit");
  await save(practice, "No appointment needed");
  await expect(page.locator(".first-visits")).toContainText("Follow-up closed");
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
  const state = await api("state");
  expect(state.appointments.find((t) => t.id === v.id).status).toBe("scheduled");
  expect(state.first_visit_reviews.map((t) => t.action)).toEqual(["link", "unlink", "close"]);
});
