"use strict";
const { test, expect } = require("./practice.cjs");
async function configure(p, page) {
  const { api, click, fill, save, modal } = p;
  await api("feedback/edition", {
    name: "Visit experience",
    mode: "visit",
    questions: [
      { kind: "rating", prompt: "How satisfied are you?", required: true },
      {
        kind: "multiple",
        prompt: "Favorite parts",
        options: ["Care team", "Easy booking", "Location"],
        required: true,
      },
      { kind: "comment", prompt: "Tell us more", required: false },
    ],
    status: "published",
    note: "Hidden note",
    request_id: "visit-invitation-setup",
    confirm: true,
  });
  await click("Manage");
  await click("Survey invitations");
  await page.evaluate(() => load());
  await click("Survey preference");
  await modal.getByLabel("Survey requests").selectOption("allowed");
  await fill("How the patient communicated this choice", "Fictional confirmation");
  await modal.locator("[name=confirm]").check();
  await save("Record preference");
  await click("Set up rule");
  await fill("Minutes after checkout", "0");
  await fill("Reason for rule", "Test after checkout");
  await modal.locator("[name=confirm]").check();
  await save("Enable invitations");
  const a = (await api("state")).appointments[0],
    day = a.start.slice(0, 10);
  await api("appointments/2/edit", {
    expected_appointment: a,
    procedure_ids: [3],
    time_locked: true,
  });
  await api("appointments/2/attendance", { action: "arrive", revision: 0 });
  await api("appointments/2/attendance", { action: "seat", revision: 1 });
  for (const action of ["complete", "take", "finish"]) {
    const visit = (await api("departures/day?day=" + day)).visits.find((r) => r.id === 2);
    const v = {
      day,
      patient_id: 1,
      appointment_id: 2,
      action,
      digest: visit.digest,
      confirm: true,
      request_id: "take-survey-after-" + action,
    };
    if (action === "finish") {
      v.dismiss = true;
      v.decisions = Object.fromEntries(visit.missing.map((key) => [key, "unneeded"]));
    }
    await api("departures/update", v);
  }
  await page.evaluate(() => load());
}
test("opt in before checkout, answer from a personal pass and review conversion in the register", async ({
  page,
  practice: p,
  practiceURL,
}) => {
  await configure(p, page);
  const { api, click, shot } = p;
  await expect(page.locator(".sv")).toContainText("In personal portal");
  await shot("survey-invitations");
  const { pass } = await api("portal/issue", { patient_id: 1, form_ids: [], show_balance: false });
  const g = await page.context().newPage();
  await g.setViewportSize({ width: 375, height: 775 });
  try {
    await g.goto(practiceURL + "/portal.html");
    await g.getByLabel("Patient pass", { exact: true }).fill(pass);
    await g.getByRole("button", { name: "Open my portal" }).click();
    const hit = (name) => g.getByRole("button", { name, exact: true }).click();
    await hit("Take survey");
    await expect(g.locator("#modal")).not.toContainText(/Fictional confirmation|Hidden note/);
    await g.getByRole("radio", { name: "5", exact: true }).check();
    await g.getByLabel(/I checked the visit/).check();
    await hit("Submit feedback");
    await expect(g.locator("#problem")).toContainText("Please answer question 2");
    await g.getByLabel("Care team", { exact: true }).check();
    await g.getByLabel("Location", { exact: true }).check();
    await g.getByLabel("Tell us more").fill("A good visit.");
    await hit("Submit feedback");
    await expect(g.locator("#status")).toContainText("feedback was recorded");
    await expect(g.getByRole("button", { name: "Take survey" })).toHaveCount(0);
    await hit("Stop survey requests");
    await hit("Stop requests");
    await expect(g.locator("#app")).toContainText("Survey requests are stopped");
    expect(await g.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(375);
  } finally {
    await g.close();
  }
  await page.evaluate(() => load());
  await expect(page.locator(".sv")).toContainText("Answered in portal");
  await expect(page.locator(".sv")).toContainText("Stop linked surveys");
  await expect(page.locator(".sv")).toContainText("100.0%");
  const s = await api("state");
  expect(s.visit_feedback[0].answers).toEqual([5, [0, 2], "A good visit."]);
  await click("Disable");
  await p.fill("Reason", "Done");
  await p.modal.locator("[name=confirm]").check();
  await p.save("Disable invitations");
  await expect(page.locator(".sv")).toContainText("Off");
});
