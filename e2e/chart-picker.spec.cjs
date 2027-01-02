"use strict";
const { test, expect } = require("./practice.cjs");
async function importRoster({ api }, page) {
  const rows = Array.from({ length: 250 }, (_, i) => ({
    external_id: String(i + 100),
    name: `Fictional Sample ${i}`,
    dob: `${1970 + (i % 35)}-${String(1 + (i % 12)).padStart(2, "0")}-${String((i % 27) + 1).padStart(2, "0")}`,
    phone: `202555${String(i).padStart(4, "0")}`,
  }));
  rows[248].guarantor_id = rows[249].external_id;
  rows[249].preferred_name = "Amélie";
  const input = { source: "Sample roster", rows };
  const { digest } = await api("migration/scan", input);
  const plan = {
    ...input,
    digest,
    decisions: rows.map(() => ({ action: "create", reason: "Verified fictional chart" })),
  };
  const preview = await api("migration/preview", plan);
  await api("migration/apply", {
    plan,
    request_id: "high-volume-picker-0001",
    confirm: true,
    digest: preview.digest,
  });
  const data = await api("state");
  expect(data.patients).toHaveLength(254);
  await page.evaluate(() => load());
  const last = data.patients.find((p) => p.name === rows[249].name);
  expect(data.patients.find((p) => p.name === rows[248].name).guarantor_id).toEqual(last.id);
  return { last, today: data.appointments[0].start.slice(0, 10) };
}
async function assignment(modal) {
  for (const [key, value] of [
    ["provider", "Dr. Morgan"],
    ["operatory", "Room 2"],
  ]) {
    const input = modal.locator(`[name=${key}]`);
    if (await input.evaluate((x) => x.tagName === "INPUT")) await input.fill(value);
    else await input.selectOption({ label: value });
  }
}
test("book the requested chart from an imported roster and drop prior procedures as soon as the search changes", async ({
  page,
  practice: p,
}) => {
  const { last, today } = await importRoster(p, page);
  await p.click("+ Appointment");
  const root = p.modal.locator(".chart-picker"),
    q = root.getByRole("searchbox"),
    pick = root.locator("select");
  await expect(pick).toHaveValue("1");
  expect(await pick.locator("option").count()).toBeLessThanOrEqual(40);
  await p.modal.locator('#appointment-procedures input[value="3"]').check();
  await q.fill("Fictional");
  await expect(root).toContainText("first 40 matches");
  await expect(pick).toHaveValue("");
  await expect(p.modal.locator("#appointment-procedures input")).toHaveCount(0);
  await assignment(p.modal);
  await p.fill("Start", today + "T15:00");
  await p.fill("End", today + "T15:40");
  await p.fill("Reason", "Fictional chart test");
  await p.button("Save changes", p.modal).click();
  await expect(p.modal).toBeVisible();
  expect((await p.api("state")).appointments).toHaveLength(4);
  await q.fill("amelie");
  await q.press("Enter");
  await expect(pick).toBeFocused();
  await expect(pick).toHaveValue("");
  await expect(pick.locator("option")).toHaveCount(1);
  await expect(pick).toContainText(last.dob);
  await pick.selectOption(String(last.id));
  await p.shot("chart-picker");
  await p.save();
  const after = await p.api("state");
  expect(after.appointments).toHaveLength(5);
  expect(after.appointments.at(-1)).toMatchObject({
    patient_id: last.id,
    reason: "Fictional chart test",
    procedure_ids: [],
  });
  await expect(page.locator("#patient-select")).toHaveValue("1");
});
test("find direct guarantors and assign a team task by phone on a narrow screen", async ({
  page,
  practice: p,
}) => {
  const { last } = await importRoster(p, page);
  await p.click("Patients");
  await p.click("+ Add patient");
  await page.setViewportSize({ width: 390, height: 844 });
  const root = p.modal.locator(".chart-picker"),
    q = root.getByRole("searchbox"),
    pick = root.locator("select");
  await expect(pick).toHaveValue("");
  await q.fill("Sample 248");
  await expect(root).toContainText("No matching records");
  await q.fill(`#${last.id}`);
  await pick.selectOption(String(last.id));
  await p.shot("chart-picker-phone");
  expect(await p.modal.evaluate((x) => x.scrollWidth <= x.clientWidth + 1)).toBe(true);
  await p.fill("Full name", "Fictional dependent");
  await p.fill("Date of birth", "2014-04-12");
  await p.save();
  const data = await p.api("state");
  expect(data.patients.at(-1).guarantor_id).toEqual(last.id);
  await page.setViewportSize({ width: 1280, height: 800 });
  await p.click("Inbox");
  await p.click("New task");
  await p.fill("Task", "Check fictional visit");
  await q.fill("202-555-0249");
  await expect(pick).toContainText("Fictional Sample 249");
  await pick.selectOption(String(last.id));
  await q.fill("Sample");
  await expect(pick).toHaveValue("");
  expect(await pick.evaluate((el) => el.checkValidity())).toBe(false);
  await q.fill("amelie");
  await pick.selectOption(String(last.id));
  await p.save("Save task");
  expect((await p.api("state")).tasks.at(-1)).toMatchObject({
    title: "Check fictional visit",
    patient_id: last.id,
  });
});
test("rebuild visit and recall procedure choices and keep a dependent out of personal payment requests", async ({
  page,
  practice: p,
}) => {
  const { last } = await importRoster(p, page);
  const root = p.modal.locator(".chart-picker"),
    search = root.getByRole("searchbox"),
    pick = root.locator("select");
  await p.click("+ Plan visit");
  await p.modal.locator('#queue-procedures input[value="3"]').check();
  await search.fill("Amelie");
  await pick.selectOption(String(last.id));
  await expect(p.modal.locator("#queue-procedures input")).toHaveCount(0);
  await assignment(p.modal);
  await p.fill("Visit reason", "Imported follow-up");
  await p.save();
  const after = await p.api("state");
  expect(after.appointment_queue.at(-1)).toMatchObject({
    patient_id: last.id,
    reason: "Imported follow-up",
    procedure_ids: [],
  });
  await p.click("Manage");
  await p.click("+ Recall");
  await search.fill("#" + last.id);
  await pick.selectOption(String(last.id));
  await p.save();
  expect((await p.api("state")).recalls.at(-1).patient_id).toBe(last.id);
  await p.click("Finance");
  await p.click("Payment requests");
  await p.click("New payment request");
  await search.fill("Sample 248");
  await expect(root).toContainText("No matching records");
  await search.fill("Fictional 249");
  await expect(pick.locator("option")).toHaveCount(1);
  await pick.selectOption(String(last.id));
  await expect(pick).toHaveValue(String(last.id));
});
test("limit linked contacts, clear old phone and household choices, and review the selected member again", async ({
  page,
  practice: p,
}) => {
  const { last } = await importRoster(p, page);
  const root = p.modal.locator(".chart-picker"),
    q = root.getByRole("searchbox"),
    pick = root.locator("select");
  await p.click("Patients");
  await p.click("Family & contacts");
  await p.click("Add contact");
  await q.fill("#1");
  await expect(root).toContainText("No matching records");
  await q.fill("#" + last.id);
  await pick.selectOption(String(last.id));
  await expect(p.modal.locator("[name=name]")).toHaveValue(last.name);
  await expect(p.modal.locator("[name=phone]")).toHaveValue(last.phone);
  await q.fill("Other");
  await expect(p.modal.locator("[name=phone]")).toHaveValue("");
  await expect(p.modal.locator("[name=name]")).toHaveValue("");
  await page.locator("#cancel").click();
  const { prepare } = require("./membership.cjs");
  await prepare(p, page);
  await p.click("New membership offer");
  await q.fill("ameLie");
  await pick.selectOption(String(last.id));
  await expect(p.modal.locator("#mbo-members")).toContainText("Fictional Sample 248");
  await p.click("Review offer");
  await expect(p.modal.locator("#mbo-preview")).toContainText("Fictional Sample 249");
  await q.fill("#4");
  await expect(p.modal.locator("#mbo-members")).toBeEmpty();
  await expect(p.modal.locator("#mbo-preview")).toBeEmpty();
  await pick.selectOption("4");
  await expect(p.modal.locator("#mbo-members")).toContainText("Jamie Chen");
  await expect(p.modal.locator("#mbo-members")).not.toContainText("Fictional Sample 248");
  await page.locator("#cancel").click();
  await p.click("Inbox");
  await p.click("Task lists");
  await p.click("Routines");
  await p.click("New routine");
  await q.fill("Amelie");
  await pick.selectOption(String(last.id));
  await expect(pick).toHaveValue(String(last.id));
});
test("reject stale identifying details when the open task form survives a roster refresh", async ({
  page,
  practice: p,
}) => {
  const { last } = await importRoster(p, page);
  await p.click("Inbox");
  await p.click("New task");
  await p.fill("Task", "Confirm changed identity");
  const root = p.modal.locator(".chart-picker"),
    q = root.getByRole("searchbox"),
    pick = root.locator("select");
  await q.fill("#" + last.id);
  await pick.selectOption(String(last.id));
  await p.api("patients/" + last.id, { dob: "1990-11-05" }, "PUT");
  await page.evaluate(() => load());
  await p.button("Save task", p.modal).click();
  await expect(root).toContainText("Choose an available record");
  expect((await p.api("state")).tasks).toHaveLength(1);
  await q.fill("amelie");
  await expect(pick).toContainText("1990-11-05");
  await pick.selectOption(String(last.id));
  await p.save("Save task");
  expect((await p.api("state")).tasks.at(-1).patient_id).toBe(last.id);
});
