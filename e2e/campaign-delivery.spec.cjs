"use strict";
const { test, expect } = require("./practice.cjs");
const { readFile } = require("node:fs/promises");
async function grant(api, pid, channels) {
  if (channels.includes("email"))
    await api("patients/" + pid, { email: `patient${pid}@example.test` }, "PUT");
  const s = await api("campaigns/settings", { patient_id: pid });
  await api("campaigns/preference", {
    patient_id: pid,
    digest: s.digest,
    channels,
    request_id: "campaign-preference-" + pid,
    source: "written",
    note: "Private confirmation",
    confirm: true,
  });
}
async function draft(p) {
  await p.fill("Campaign name", "Fictional open day");
  await p.fill("Subject", "Opening hours");
  await p.fill("Portal or email message", "Hello {greeting}. Here are our updated hours.");
  await p.modal.getByLabel("Second choice").selectOption("email");
  await p.fill("Private draft note", "Reviewed March calendar");
  await p.modal.locator("[name=confirm]").check();
  await p.save("Save draft");
}
async function release(p, label) {
  await p.click(label);
  await p.fill("Internal reason", "Demo handoff");
  await p.modal.locator("[name=confirm]").check();
  await p.save("Confirm action");
}
test("select patients, approve messages, post to the portal, reconcile an outside worksheet with no live delivery", async ({
  page,
  practice: p,
}) => {
  const { api, click, modal, save, shot, fill } = p;
  await grant(api, 1, ["portal"]);
  await grant(api, 4, ["email"]);
  await click("Patients");
  await click("Patient lists");
  await click("Show matches");
  await page.getByLabel("Select Alex Rivera chart 1").check();
  await page.getByLabel("Select Jamie Chen chart 4").check();
  await page.getByLabel("Select Sam Taylor chart 7").check();
  await click("Draft campaign");
  await draft(p);
  await click("Review audience");
  await expect(page.locator("#camp-audience")).toContainText("No campaign permission");
  await expect(page.locator("#camp-audience")).not.toContainText("Robin Patel");
  await page.locator(".camp-message summary").first().click();
  await expect(page.locator("#camp-audience")).toContainText("Hello Alex Rivera.");
  await click("Select eligible");
  await shot("campaign-audience");
  await click("Approve selected");
  await modal.locator("[name=confirm]").check();
  await save("Approve audience");
  await click("Select portal");
  await release(p, "Post to portal");
  await expect(page.locator("#camp-deliver")).toContainText("Posted to portal");
  await click("Select outside");
  await release(p, "Prepare worksheet");
  await click("Download worksheet");
  await modal.locator("[name=confirm]").check();
  const [f] = await Promise.all([
    page.waitForEvent("download"),
    p.button("Download CSV", modal).click(),
  ]);
  await expect(modal).not.toBeVisible();
  const payload = await readFile(await f.path(), "utf8");
  expect(payload).toContain("patient4@example.test");
  expect(payload).not.toMatch(/Rivera|Taylor|Private confirmation|Demo handoff|March calendar/);
  const ref = payload.match(/C-[A-Z0-9_-]{18}/)[0];
  await click("Import results");
  const upload = (data) =>
    modal.getByLabel("Results file").setInputFiles({
      name: "results.csv",
      mimeType: "text/csv",
      buffer: Buffer.from("Reference,Result\n" + data),
    });
  await upload(`${ref},delivered\n${ref},failed`);
  await click("Check results");
  await expect(modal).toContainText("Check row 3");
  await upload(`${ref},delivered`);
  await click("Check results");
  await expect(modal.locator("#cd-preview")).toContainText("Jamie Chen");
  await fill("Batch source", "Outside record");
  await modal.locator("[name=confirm]").check();
  await save("Record batch");
  await expect(page.locator("#camp-deliver")).toContainText("Reported delivered");
  await shot("campaign-delivery");
  const s = await api("state");
  expect(s.communications).toHaveLength(1);
  expect(s.communications[0].patient_id).toBe(1);
  expect(s.communications[0].body).toContain("stop these messages");
  await click("Campaign list");
  await expect(page.locator(".camp-campaigns")).toContainText("2 of 2 posted or delivered");
  await page.setViewportSize({ width: 375, height: 795 });
  await shot("campaign-list-phone");
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(375);

  await page.setViewportSize({ width: 1280, height: 832 });
  const today = await page.evaluate(() => localDate());
  await api("appointments", {
    patient_id: 1,
    start: today + "T14:00",
    end: today + "T14:30",
    procedure_ids: [3],
    time_locked: true,
  });
  await click("See results");
  const result = page.locator("#eng-results");
  await expect(result).toContainText("50%");
  await expect(result).toContainText("1 patient · 1 booking");
  await expect(result).not.toContainText("Alex Rivera");
  await shot("campaign-results");
  await click("Preview totals");
  await expect(page.locator("#work-paper")).toContainText("Fictional open day");
  await expect(page.locator("#work-paper")).not.toContainText("Jamie Chen");
  await click("Close preview");
  const [stats] = await Promise.all([page.waitForEvent("download"), click("Export totals")]);
  const contents = await readFile(await stats.path(), "utf8");
  expect(contents).toContain("50%");
  expect(contents).not.toMatch(/Rivera|Chen|Private|example|Demo handoff|Fictional open day/);
  await page.getByRole("combobox", { name: "Group by", exact: true }).selectOption("channel");
  await click("Update results");
  await expect(p.button("Details")).toHaveCount(2);
  await page.getByRole("combobox", { name: "Channel", exact: true }).selectOption("portal");
  await click("Update results");
  await expect(p.button("Details")).toHaveCount(1);
  await click("Details");
  await expect(result).toContainText("Alex Rivera");
  await expect(result).not.toContainText("Jamie Chen");
  await expect(result).toContainText("14:00");
  await page.locator("#eng-activity").selectOption("attended");
  await expect(result).toContainText("No matching recipients.");
  await page.locator("#eng-activity").selectOption("booked");
  await page.setViewportSize({ width: 375, height: 800 });
  await shot("campaign-results-phone");
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(375);
  await click("Delivery");
  await expect(page.locator("#camp-deliver")).toContainText("Reported delivered");
});
test("revise a draft and prevent access before the scheduled time", async ({
  page,
  practice: p,
}) => {
  const { api, click, modal, save, fill } = p;
  await grant(api, 1, ["portal"]);
  await click("Inbox");
  await click("Patient campaigns");
  await click("New campaign");
  await draft(p);
  await click("Edit");
  const day = await page.evaluate(() => dayOffset(localDate(), 2));
  await fill("Earliest release · local time", day + "T10:15");
  await fill("Private draft note", "Rescheduled");
  await modal.locator("[name=confirm]").check();
  await save("Save draft");
  await click("Review audience");
  await click("Select eligible");
  await click("Approve selected");
  await modal.locator("[name=confirm]").check();
  await save("Approve audience");
  await expect(page.locator("#camp-deliver")).toContainText("Scheduled");
  await expect(p.button("Post to portal")).toHaveCount(0);
  await release(p, "Cancel remaining");
  await expect(page.locator("#camp-deliver")).toContainText("Cancelled");
});
