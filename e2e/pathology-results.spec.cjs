const { test, expect } = require("./practice.cjs");
const { register, dispatch, enter } = require("./pathology-fixture.cjs");
test("amending a lab report routes both sites back to the owner for another review", async ({
  practice: p,
  page,
}) => {
  const ctx = await register(p, page);
  const { modal, click, fill, save, api, shot } = p;
  const chart = page.locator("#content");
  await dispatch(p, ctx);
  await enter(p, ctx);
  await expect(chart).toContainText("Needs review");
  await click("Review report");
  await expect(modal).toContainText("Right site");
  await fill("Review time", ctx.at("11:40"));
  await fill("Clinical review", "Original review");
  await fill("Follow-up plan", "Contact the patient");
  await modal.locator("[name=confirm]").check();
  await save("Sign review");
  await expect(chart).toContainText("Needs contact");
  await enter(p, ctx, true);
  await expect(chart).toContainText("Needs review");
  await expect(page.locator(".pathology-report")).toContainText("Updated outside report");
  await expect(page.locator(".pathology-report")).not.toContainText("Original review");
  await page.locator(".pathology-report").scrollIntoViewIfNeeded();
  await shot("pathology-amendment");
  const s = await api("state");
  expect(s.pathology_cases[0].review_id).toBeNull();
  await click("Practice tracker");
  await page.locator("#pathology-filter [name=stage]").selectOption("reported");
  await expect(chart).toContainText("Alex Rivera");
  await click("Open request");
  await click("Withdraw report");
  await fill("Reason for withdrawal", "Outside version withdrawn");
  await modal.locator("[name=confirm]").check();
  await save("Sign withdrawal");
  await expect(chart).toContainText("Awaiting report");
});
