"use strict";
const { test, expect } = require("./practice.cjs"),
  { readFile } = require("node:fs/promises");
async function receive(p, request, practiceURL) {
  const { api } = p;
  const a = (await api("state")).appointments[0],
    day = a.start.slice(0, 10);
  await api("appointments/2/edit", {
    expected_appointment: a,
    procedure_ids: [3],
    time_locked: true,
  });
  await api("appointments/2/attendance", { action: "arrive", revision: 0 });
  await api("appointments/2/attendance", { action: "seat", revision: 1 });
  const q = (await api("departures/day?day=" + day)).visits.find((r) => r.id === 2);
  await api("departures/update", {
    day,
    appointment_id: 2,
    patient_id: 1,
    digest: q.digest,
    action: "complete",
    confirm: true,
    request_id: "survey-visit-review-setup",
  });
  const form = await api("feedback/edition", {
    name: "Follow-up check",
    mode: "visit",
    questions: [
      { prompt: "Rate the visit", kind: "rating", required: true },
      { prompt: "Comments", kind: "comment", required: false },
    ],
    note: "Private",
    status: "published",
    request_id: "review-visit-survey-form",
    confirm: true,
  });
  const { pass } = await api("feedback/issue", {
    edition_id: form.id,
    appointment_id: 2,
    patient_id: 1,
    start: a.start,
    name: "Alex Rivera",
    confirm: true,
  });
  const start = await request.post(practiceURL + "/api/survey/enter", {
    data: { pass },
    headers: { origin: practiceURL },
  });
  expect(start.ok()).toBeTruthy();
  const { token } = await start.json();
  const submitted = await request.post(practiceURL + "/api/survey/action", {
    data: {
      action: "submit",
      answers: [4, "Private: would like a call"],
      followup: true,
      confirm: true,
    },
    headers: { origin: practiceURL, authorization: "Bearer " + token },
  });
  expect(submitted.ok()).toBeTruthy();
}
test("assign a requested survey, post only the reviewed reply and choose fields for individual export", async ({
  page,
  practice: p,
  practiceURL,
  request,
}) => {
  const { click, modal, fill, save, api, shot } = p;
  await receive(p, request, practiceURL);
  await page.evaluate(() => load());
  await click("Inbox");
  await click("Feedback review");
  const expand = () => page.getByText("Review feedback", { exact: true }).click();
  await expand();
  await click("Assign review");
  await fill("Private review note", "Check with director");
  await modal.locator("[name=confirm]").check();
  await save("Record review");
  await expand();
  await expect(page.locator(".fr")).toContainText("Check with director");
  await shot("survey-review");
  await click("Portal follow-up");
  await fill("Subject for the patient", "Following up");
  await fill("Message for the patient", "Please choose your preferred time.");
  await fill("Type the patient's name to verify", "Alex Rivera");
  await fill("Private review note", "Reviewed and responded");
  await modal.locator("[name=publish]").check();
  await modal.locator("[name=confirm]").check();
  await save("Post to portal");
  const s = await api("state");
  expect(s.communications.at(-1).body).toEqual("Please choose your preferred time.");
  expect(JSON.stringify(s.communications)).not.toMatch(/director|Private|responded/);
  await expand();
  await click("Close review");
  await fill("Private review note", "Completed");
  await modal.locator("[name=confirm]").check();
  await save("Record review");
  await page.getByLabel("Review status").selectOption("closed");
  await click("Filter reviews");
  await expand();
  await expect(page.locator(".fr")).toContainText("Resolved");
  await click("Survey results");
  for (const full of [false, true]) {
    await click("Export visit responses");
    if (full) {
      await modal.getByLabel("Include patient names").check();
      await modal.getByLabel("Include written comments").check();
    }
    await fill("Reason for extracting individual responses", "Internal review");
    await modal.locator("[name=confirm]").check();
    const [file] = await Promise.all([page.waitForEvent("download"), save("Export responses")]);
    const csv = await readFile(await file.path(), "utf8");
    expect(csv).toContain("Rate the visit");
    expect(csv.includes("Rivera")).toBe(full);
    expect(csv.includes("would like a call")).toBe(full);
    expect(csv).not.toMatch(/director|responded|preferred time/);
  }
});
