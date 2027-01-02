const { test, expect } = require("./practice.cjs");
const { finalize, ready } = require("./surgery-report-fixture.cjs");
async function attempt(p, at, date) {
  const { click, modal, fill, save } = p;
  await click("Log follow-up");
  await modal.getByRole("combobox", { name: "Action", exact: true }).selectOption("attempt");
  await fill("Activity time", at);
  await modal.getByLabel("Channel").selectOption("phone");
  await modal.locator("[name=verified]").check();
  await modal.getByLabel("Priority").selectOption("priority");
  await fill("Details or outcome", "Fictional callback attempt");
  await fill("Next action date", date);
  await fill("Follow-up plan", "Try number again");
  await modal.locator("[name=confirm]").check();
  await save("Sign follow-up");
}
test("postoperative callback list tracks corrections and clinical closure separately from a locked report", async ({
  page,
  practice: p,
}) => {
  const { at, date } = await finalize(p, page);
  const { click, modal, fill, save, api, shot } = p;
  await click("Follow-up list");
  await expect(page.locator("#content")).toContainText("Set follow-up");
  await attempt(p, at("11:15"), date);
  await page.locator("#postop-filters [name=include]").selectOption("today");
  await click("Apply filters");
  await expect(page.locator("#content")).toContainText("1 case");
  await shot("surgical-followup");
  await click("Open case");
  await click("Correct follow-up");
  await modal
    .getByRole("textbox", { name: "Details or outcome", exact: true })
    .fill("Corrected callback attempt");
  await fill("Reason for correction", "Chart review");
  await modal.locator("[name=verified]").check();
  await modal.locator("[name=confirm]").check();
  await save("Sign follow-up");
  await click("Log follow-up");
  await modal.getByRole("combobox", { name: "Action", exact: true }).selectOption("close");
  await expect(modal.getByLabel("Channel")).not.toBeVisible();
  await fill("Details or outcome", "Follow-up documented");
  await modal.locator("[name=confirm]").check();
  await save("Sign follow-up");
  await expect(p.button("Reopen follow-up")).toBeVisible();
  await click("View signed report");
  const print = page.locator("#work-paper");
  await expect(print).toContainText("Fictional operative narrative");
  await expect(print).not.toContainText("Corrected callback");
  await click("Close preview");
  await click("Print surgical record");
  for (const phrase of [
    "Fictional callback attempt",
    "Superseded",
    "Corrected callback attempt",
    "Follow-up documented",
  ])
    await expect(print).toContainText(phrase);
  const s = await api("state");
  expect(s.surgery_followups).toHaveLength(3);
  expect(s.surgery_cases[0].stage).toBe("signed");
});
test("an unsigned report stays on the list and a changed disposition leaves prior contact in history", async ({
  practice: p,
  page,
}) => {
  const { click, modal, fill, save, shot } = p;
  const { at, date } = await ready(p, page);
  await attempt(p, at("11:45"), date);
  await click("Correct disposition");
  await fill("Destination", "Recorded destination");
  await modal.locator("[name=reason]").fill("Original record");
  await modal.locator("[name=confirm]").check();
  await save("Sign correction");
  await expect(page.locator("#content")).toContainText("Previous disposition");
  await expect(p.button("Correct follow-up")).toHaveCount(0);
  await click("Follow-up list");
  await page.locator("#postop-filters [name=include]").selectOption("unsigned");
  await click("Apply filters");
  await page.setViewportSize({ width: 390, height: 844 });
  await expect(page.locator("#content")).toContainText("Report unsigned");
  await expect(page.locator("#content")).toContainText("Set follow-up");
  await p.button("Open case").scrollIntoViewIfNeeded();
  await shot("phone-surgery-list");
  expect(
    await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth),
  ).toBeTruthy();
});
