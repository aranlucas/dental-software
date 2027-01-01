"use strict";
const { test, expect } = require("./practice.cjs");
async function setup(page, api) {
  const today = await page.evaluate(() => localDate());
  const lab = await api("laboratories", { name: "Demonstration laboratory", active: true });
  const service = await api("labwork/services", {
    laboratory_id: lab.id,
    name: "Example design",
    code: "E-01",
    status: "active",
    work_days: 1,
    travel_days: 1,
    weekdays: [1, 2, 3, 4, 5],
    closures: [],
    unit_cents: 7000,
  });
  const input = {
    patient_id: 1,
    laboratory_id: lab.id,
    appointment_id: 2,
    provider: "Dr. Example",
    description: "Lab tracking sample",
    document_ids: [],
    procedure_ids: [],
    dispatch: today,
    shipping: "Example courier",
    lines: [
      {
        service_id: service.id,
        revision: 1,
        quantity: 1,
        teeth: ["7"],
        arch: "Sites",
        unit_cents: 7000,
      },
    ],
  };
  const preview = await api("labwork/preview", input);
  await api("labwork/create", {
    input,
    digest: preview.digest,
    confirm: true,
    timing_reason: "Check the appointment",
    request_id: "fictional-tracking-test-001",
  });
  await page.evaluate(() => load());
  return today;
}
test("track hand-offs, approve a replacement receipt and reverse only the latest update", async ({
  page,
  practice,
}) => {
  const { click, save, fill, api, shot, modal, button } = practice;
  const today = await setup(page, api);
  const saveLog = async (name, message = "Verified sample") => {
    await fill(name === "Correct last update" ? "Correction reason" : "Tracking note", message);
    await modal.getByRole("checkbox").check();
    await save(name);
  };
  await click("Schedule");
  await click("Daily huddle");
  await expect(page.locator("#content")).toContainText("Lab pending");
  await click("Supplies");
  await click("Lab tracking");
  const list = page.locator("#lt-results");
  await expect(list).toContainText("Return conflict");
  await click("Open case");
  await click("Assign follow-up");
  await modal
    .getByRole("combobox", { name: "Follow-up owner" })
    .selectOption({ label: "Practice Admin" });
  await fill("Next follow-up", today);
  await saveLog("Assign follow-up");
  await expect(page.locator(".lt-box")).toContainText("Follow-up due");
  await click("Record dispatch");
  await fill("Tracking number", "TEST-A");
  await fill("Shipping cost ($)", "13");
  await saveLog("Record dispatch");
  await click("Log lab contact");
  await fill("Contact at laboratory", "Fictional lab manager");
  await fill("Promised return", today);
  await saveLog("Log lab contact");
  const receive = async (ref) => {
    await click("Record receipt");
    await fill("Packing slip or receipt reference", ref);
    await fill("Storage location", "Bin 13");
    await saveLog("Record receipt");
    await expect(button("Record delivery")).toHaveCount(0);
  };
  await receive("PACK-01");
  await click("Place on hold");
  await saveLog("Place on hold", "Follow up with partner");
  await click("Return to lab");
  await modal.getByRole("combobox", { name: "Return type" }).selectOption("remake");
  await fill("Tracking number", "TEST-B");
  await fill("Promised return", today);
  await saveLog("Return to lab");
  await receive("PACK-02");
  await click("Approve for delivery");
  await saveLog("Approve for delivery");
  await expect(page.locator(".lt-box")).toContainText("Ready to deliver");
  await shot("lab-reviewed");
  await click("Tracking list");
  await fill("Patient, case or tracking", "TEST-B");
  await expect(list).toContainText("2 / 2");
  await expect(list).toContainText("$13.00");
  await shot("lab-tracking");
  const downloaded = page.waitForEvent("download");
  await click("Export CSV");
  expect((await downloaded).suggestedFilename()).toMatch(/lab-tracking.*csv/);
  await click("Print report");
  await expect(page.locator("#work-paper")).toContainText("PACK-02");
  await click("Close preview");
  await click("Schedule");
  await click("Daily huddle");
  await expect(page.locator("#content")).toContainText("Lab ready");
  await click("Supplies");
  await click("Lab work");
  await click("Open case");
  await click("Record delivery");
  await saveLog("Record delivery");
  await click("Correct last update");
  await saveLog("Correct last update", "Entered delivery prematurely");
  await expect(button("Record delivery")).toBeVisible();
  await expect(page.locator("#content")).toContainText("Reversed");
  await page.setViewportSize({ width: 390, height: 844 });
  await click("Tracking list");
  await shot("lab-tracking-mobile");
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
  const state = await api("state");
  expect(state.lab_cases[0].quality).toBe("approved");
  expect(state.lab_cases[0].cycle).toBe(2);
  expect(state.lab_tracking.at(-1).operation).toBe("correct");
  expect(state.ledger).toHaveLength(0);
});
