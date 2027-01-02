"use strict";
const { test, expect } = require("./practice.cjs");
async function fixture({ api }) {
  const t = await api("form-templates/create", {
    kind: "intake",
    title: "Before your exam",
    body: "Fictional example",
    fields: [
      { key: "call", type: "checkbox", label: "May we call?", required: false },
      {
        key: "when",
        type: "text",
        label: "Preferred time",
        required: true,
        show_if: { field: "call", values: [true] },
      },
    ],
  });
  const office = await api("office/sites", { name: "West", code: "WEST", active: true });
  const s = await api("state");
  await api("office/rooms", {
    room: "Room 1",
    site_id: office.id,
    effective: s.appointments[0].start.slice(0, 10),
    reason: "Schedule setup",
  });
  await api("appointments/2/edit", {
    expected_appointment: s.appointments[0],
    procedure_ids: [3],
    time_locked: true,
  });
  return t;
}
async function visit(page, p) {
  const template = await fixture(p);
  const config = {
    name: "Visit questions",
    audience: "all",
    frequency: "visit",
    interval: 0,
    on_update: true,
    template_ids: [template.id],
    criteria: { providers: ["Dr. Morgan"], codes: ["DEMO-EXAM"] },
  };
  await p.api("packets/create", config);
  await page.evaluate(() => load());
  await p.click("Forms");
  await p.click("Forms due");
  return page.locator("#content .panel").filter({ hasText: "Alex Rivera" });
}
async function remove({ api }) {
  const s = await api("state");
  await api("appointments/2/edit", {
    expected_appointment: s.appointments[0],
    procedure_ids: [],
    time_locked: true,
  });
}
test("limit a packet to age, office, provider and any of several codes, inspect matches and retain the rules across revisions", async ({
  page,
  practice: p,
}) => {
  const { modal, click, save, fill, shot } = p;
  await fixture(p);
  await page.evaluate(() => load());
  await click("Forms");
  await click("Packets");
  await click("Create packet");
  await fill("Packet name", "Exam paperwork");
  await modal.getByLabel(/Before your exam/).check();
  await modal.locator(".fp-criteria summary").click();
  await fill("Minimum age", "0");
  await fill("Maximum age", "110");
  await fill("Procedure codes (commas or spaces)", "demo-alt, demo-exam");
  await modal.getByLabel("West", { exact: true }).check();
  await modal.getByLabel("Dr. Morgan", { exact: true }).check();
  await modal.locator(".fp-criteria").scrollIntoViewIfNeeded();
  await shot("packet-criteria");
  await save("Save packet");
  await click("Details");
  await expect(page.locator("#work-paper")).toContainText("Procedure · DEMO-ALT, DEMO-EXAM");
  await click("Close preview");
  await click("Forms due");
  const matches = page.locator(".fp-matched");
  await expect(matches).toHaveCount(1);
  await expect(matches).toContainText(/Age \d+ · West · Dr\. Morgan · DEMO-EXAM \(#3\)/);
  await expect(page.locator("#content")).not.toContainText("Jamie Chen · Exam paperwork");
  await click("Prepare packet");
  await expect(modal.locator(".fp-matched")).toContainText("DEMO-EXAM (#3)");
  await modal.getByRole("checkbox").check();
  await save("Create drafts");
  await expect(page.locator("#content .badge")).toContainText("Ready");
  await click("Packets");
  await click("Revise");
  await expect(modal.getByLabel("Minimum age")).toHaveValue("0");
  await expect(modal.getByLabel("West")).toBeChecked();
  await expect(modal.getByLabel(/Procedure codes/)).toHaveValue("DEMO-ALT, DEMO-EXAM");
  await page.setViewportSize({ width: 390, height: 844 });
  await modal.locator(".fp-criteria").scrollIntoViewIfNeeded();
  expect(await modal.evaluate((el) => el.scrollWidth <= el.clientWidth + 1)).toBe(true);
  await shot("packet-criteria-phone");
  await fill("Maximum age", "1");
  await save("Save new version");
  await click("Forms due");
  await expect(page.locator("#content")).toContainText("No matching packets");
  expect((await p.api("state")).patient_forms).toHaveLength(1);
});
test("print conditional directions and refuse a packet after the previously matched procedure moves", async ({
  page,
  practice: p,
}) => {
  const panel = await visit(page, p);
  await p.button("Print packet", panel).click();
  await expect(page.locator("#work-paper")).toContainText(
    "Answer only if you answered “May we call?” with Yes.",
  );
  await page.evaluate(() => {
    window.didPrint = false;
    window.print = () => {
      window.didPrint = true;
    };
  });
  await remove(p);
  await p.click("Print");
  await expect(page.locator("#notice")).toContainText("appointment or forms changed");
  expect(await page.evaluate(() => window.didPrint)).toBe(false);
});
test("prepare and share both recheck a scheduled match and never issue a pass on mismatch", async ({
  page,
  practice: p,
}) => {
  const panel = await visit(page, p);
  await p.button("Prepare packet", panel).click();
  await p.modal.getByRole("checkbox").check();
  await p.save("Create drafts");
  const share = p.button("Share ready forms", panel);
  await expect(share).toBeVisible();
  await remove(p);
  await share.click();
  await expect(page.locator("#notice")).toContainText("Refresh forms due.");
  await expect(p.modal).not.toBeVisible();
  await p.click("Refresh");
  await expect(page.locator("#content")).toContainText("No matching packets.");
  const s = await p.api("state");
  expect(s.form_dispatches).toHaveLength(1);
  expect(s.patient_forms).toHaveLength(1);
});
