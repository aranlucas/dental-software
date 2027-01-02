const { test, expect } = require("./practice.cjs");
const { surgeryCase } = require("./surgery-fixture.cjs");
async function open(p, at) {
  const { click, fill, modal } = p;
  await click("Recovery review");
  await fill("Assessment time", at);
  await fill("Observer", "Dr. Fiction");
  await modal.getByLabel("Review status").selectOption("observing");
  await fill("Recovery observations", "Fictional recovery observations");
  await fill("Next steps", "Discuss with team");
  await modal.locator("[name=confirm]").check();
}
test("link recovery measurements and components, compare serial assessments and print a correction", async ({
  practice,
  page,
}) => {
  const { api, click, modal, save, shot } = practice;
  const { time, base, at } = await surgeryCase(practice, page, { started: true });
  await expect(practice.button("Recovery review")).toHaveCount(0);
  await time(2, "recovery", "10:00");
  const m = await api("surgery/observation", {
    ...base,
    revision: 3,
    action: "observation",
    at: at("10:02"),
    source: "Example source",
    readings: { pulse: { unit: "bpm", value: "071" } },
    request_id: "operative-measured-pulse",
  });
  await page.evaluate(() => load());
  await open(practice, at("10:05"));
  await modal.getByLabel("Recovery measurements").selectOption(String(m.id));
  await expect(modal.locator("#recovery-reading")).toContainText("071 bpm");
  await modal.getByLabel("Record modified Aldrete components").check();
  await expect(modal.locator("#surgery-total")).toHaveText("0 of 5 recorded");
  for (const [k, n] of Object.entries({
    Activity: 2,
    Respiration: 0,
    Circulation: 1,
    Consciousness: 1,
    Oxygenation: 2,
  }))
    await modal.getByRole("combobox", { name: k, exact: true }).selectOption(String(n));
  await expect(modal.locator("#surgery-total")).toHaveText("Recorded total · 6 / 10");
  await shot("recovery-review");
  await save("Sign review");
  await open(practice, at("10:12"));
  await expect(modal.getByLabel("Record modified Aldrete components")).not.toBeChecked();
  await expect(modal.getByLabel("Recovery measurements")).toHaveValue("");
  await save("Sign review");
  const trends = page.locator(".recovery-trend");
  await expect(trends).toContainText("6 / 10");
  await expect(trends).toContainText("10:12");
  const review = page.locator(".surgery-log li").filter({ hasText: "Modified Aldrete" });
  await practice.button("Correct review", review).click();
  await expect(modal.getByRole("combobox", { name: "Respiration", exact: true })).toHaveValue("0");
  await modal.getByRole("combobox", { name: "Respiration", exact: true }).selectOption("1");
  await modal.locator("[name=reason]").fill("Checked paper copy");
  await modal.locator("[name=confirm]").check();
  await save("Sign correction");
  await expect(trends).toContainText("7 / 10");
  await expect(trends).not.toContainText("6 / 10");
  await click("Print surgical record");
  const paper = page.locator("#work-paper");
  for (const word of ["6 / 10", "7 / 10", "Checked paper copy", "071 bpm"])
    await expect(paper).toContainText(word);
});
test("recovery on a narrow device rejects an earlier assessment and keeps typed observations", async ({
  practice,
  page,
}) => {
  const { modal, click, save, fill, shot } = practice;
  const { at, time } = await surgeryCase(practice, page, { started: true });
  await time(2, "recovery", "10:00");
  await page.evaluate(() => load());
  await page.setViewportSize({ width: 390, height: 844 });
  await open(practice, at("09:50"));
  await click("Sign review");
  await expect(page.locator("#form-error")).toContainText("precedes");
  await expect(modal.locator("[name=observation]")).toHaveValue("Fictional recovery observations");
  await fill("Assessment time", at("10:00"));
  await fill("Interventions", "Fictional note");
  await fill("Response", "Review pending");
  await shot("phone-recovery");
  await save("Sign review");
  await expect(page.locator(".surgery-log")).toContainText("Review pending");
  expect(
    await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth),
  ).toBeTruthy();
});
