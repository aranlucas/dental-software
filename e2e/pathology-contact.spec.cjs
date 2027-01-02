const { test, expect } = require("./practice.cjs");
const { reviewed } = require("./pathology-fixture.cjs");
async function communicate(p, ctx, attempt = false) {
  const { click, modal, fill, save } = p;
  await click(attempt ? "Log attempt" : "Record contact");
  await fill("Contact time", ctx.at(attempt ? "12:00" : "12:40"));
  await modal.locator("[name=channel]").selectOption("phone");
  await fill(
    attempt ? "Attempt details" : "What was communicated",
    attempt ? "No answer" : "Confirmed with patient",
  );
  await fill("Next step", attempt ? "Try again" : "Return to office");
  await modal.locator("[name=verified]").check();
  await modal.locator("[name=confirm]").check();
  await save(attempt ? "Sign attempt" : "Sign contact");
}
test("separate attempts from completed result contact, update the plan and reopen the case on a phone", async ({
  practice: p,
  page,
}) => {
  const ctx = await reviewed(p, page);
  const { click, button, fill, save, modal, api, shot } = p;
  const chart = page.locator("#content");
  await communicate(p, ctx, true);
  await expect(chart).toContainText("Try again");
  await expect(button("Close follow-up")).toHaveCount(0);
  await communicate(p, ctx);
  await click("Update next step");
  await fill("Update time", ctx.at("12:45"));
  await fill("Reason for update", "Time selected separately");
  await modal.locator("[name=plan]").fill("Patient will return");
  await modal.locator("[name=confirm]").check();
  await save("Sign next step");
  await expect(chart).toContainText("Patient will return");
  await click("Close follow-up");
  await fill("Activity time", ctx.at("12:50"));
  await fill("Closure note", "Private closure");
  await modal.locator("[name=confirm]").check();
  await save("Sign closure");
  await expect(chart).toContainText("Follow-up complete");
  const s = await api("state");
  expect(s.pathology_cases[0].stage).toBe("closed");
  expect(s.pathology_events.filter((e) => e.action === "communicate")).toHaveLength(1);
  expect(JSON.stringify(s.tasks)).not.toContain("Private closure");
  await page.setViewportSize({ width: 390, height: 844 });
  await click("Reopen follow-up");
  await fill("Reason", "Additional question");
  await modal.locator("[name=confirm]").check();
  await shot("pathology-reopen");
  await save("Sign reopening");
  await expect(chart).toContainText("Needs contact");
  await expect(button("Close follow-up")).toHaveCount(0);
  await expect(button("Record contact")).toBeVisible();
  expect(await page.evaluate(() => document.body.scrollWidth <= innerWidth)).toBeTruthy();
});
