const { test, expect } = require("./practice.cjs");
const { surgeryCase } = require("./surgery-fixture.cjs");
async function record(p, at, amount, gas = false) {
  const { modal, click, fill, save } = p;
  await click("Record administration");
  if (gas) await modal.getByLabel("Entry type").selectOption("gas");
  await fill("Agent as recorded", gas ? "Gas F" : "Compound F");
  if (!gas) await fill("Formulation or concentration", "Fictional preparation A");
  await fill("Route", "Example route");
  await fill("Administration time", at);
  await fill("Amount or setting", amount);
  await modal.getByLabel("Recorded unit").selectOption(gas ? "%" : "mg");
  await fill("Administered by", "Dr. Demo");
  await modal.locator("[name=confirm]").check();
  await save("Sign administration");
}
test("repeat only agent details, review exact totals and preserve corrections and previous administrations", async ({
  practice,
  page,
}) => {
  const { click, modal, button, save, shot, fill } = practice;
  const { at } = await surgeryCase(practice, page, { started: true });
  await record(practice, at("09:05"), "0.10");
  await click("Repeat agent");
  await expect(modal.getByLabel("Amount or setting")).toBeEmpty();
  await expect(modal.getByLabel("Agent as recorded")).toHaveValue("Compound F");
  await expect(modal.getByLabel("Recorded unit")).toBeDisabled();
  await expect(modal.getByLabel("Administered by")).toBeEmpty();
  await fill("Administration time", at("09:15"));
  await fill("Amount or setting", "0.2");
  await fill("Administered by", "Dr. Demo");
  await modal.locator("[name=confirm]").check();
  await save("Sign administration");
  const totals = page.locator(".surgery-agents");
  await expect(totals).toContainText("0.3 mg");
  const row = page.locator(".surgery-log li").filter({ hasText: "0.2 mg" });
  await button("Correct record", row).click();
  await fill("Amount or setting", "0.24");
  await modal.locator("[name=reason]").fill("Rechecked entry");
  await modal.locator("[name=confirm]").check();
  await save("Sign correction");
  await expect(totals).toContainText("0.34 mg");
  await record(practice, at("09:22"), "15", true);
  await expect(totals).toContainText("without an end time");
  await click("Record stop");
  await fill("Stopped at", at("09:30"));
  await modal.locator("[name=confirm]").check();
  await save("Sign stop");
  await expect(totals).toContainText("8 min");
  await expect(totals).not.toContainText("without an end time");
  await totals.evaluate((el) => el.scrollIntoView());
  await shot("surgical-agents");
  await click("Print surgical record");
  const paper = page.locator("#work-paper");
  for (const word of ["0.34 mg", "0.2 mg", "Rechecked entry", "15 %", "8 min"])
    await expect(paper).toContainText(word);
});
test("reject a conflicting gas setting and preserve the editable values on mobile", async ({
  practice,
  page,
}) => {
  const { click, modal, fill, shot } = practice;
  const { at } = await surgeryCase(practice, page, { started: true });
  await record(practice, at("09:22"), "15", true);
  await page.setViewportSize({ width: 390, height: 820 });
  await page.locator(".surgery-agents").evaluate((el) => el.scrollIntoView());
  await shot("mobile-surgical-agents");
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
  await click("Record stop");
  await fill("Stopped at", at("09:17"));
  await modal.locator("[name=confirm]").check();
  await click("Sign stop");
  await expect(page.locator("#form-error")).toContainText("after");
  await expect(modal.getByLabel("Stopped at")).toHaveValue(at("09:17"));
});
