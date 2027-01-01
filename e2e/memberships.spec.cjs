"use strict";
const { test, expect } = require("./practice.cjs");
test("publish service allowances, compare versions, archive a plan and retain its original terms", async ({
  page,
  practice,
}) => {
  const { api, click, modal, save, fill, shot, button } = practice;
  await click("Manage");
  await click("Membership plans");
  await click("New membership plan");
  await fill("Plan code", "CARE");
  await fill("Plan name", "Lakeside Club");
  await fill("Standard price ($)", "95");
  await fill("Additional member ($)", "75");
  await fill("Savings cap per term ($)", "150");
  await fill("Default discount (%)", "10");
  await click("Add service group");
  await fill("Group name", "Checkups");
  await fill("Uses per term · 0 for unlimited", "1");
  await fill("Codes, separated by commas", "DEMO-EXAM, RECHECK");
  await fill("Terms shown to members", "One included checkup per year.");
  await fill("Internal reason for publishing", "Staff only.");
  await modal.getByRole("checkbox").check();
  await save("Publish version");
  const card = page.locator(".member-offer");
  await expect(card).toContainText("Lakeside Club");
  await expect(card).toContainText("$95.00");
  await card.locator("summary").first().click();
  await expect(card).toContainText("100% off");
  await shot("member-summary");
  await click("Revise");
  await fill("Standard price ($)", "110");
  await fill("Uses per term · 0 for unlimited", "2");
  await fill("Internal reason for publishing", "New limits");
  await modal.getByRole("checkbox").check();
  await save("Publish version");
  const s = await api("state");
  expect(s.membership_plans).toHaveLength(2);
  await click("Test prices");
  await modal
    .getByRole("combobox", { name: "Plan 2" })
    .selectOption(String(s.membership_plans[0].id));
  const inputs = modal.locator(".member-line");
  for (const [i, code] of ["DEMO-EXAM", "RECHECK", "FILL"].entries()) {
    if (i) await button("Add procedure", modal).click();
    await inputs.nth(i).getByLabel("Procedure code").fill(code);
    await inputs.nth(i).getByLabel("Original fee ($)").fill("100");
  }
  await click("Compare prices");
  const paper = page.locator("#work-paper");
  await expect(paper).toContainText("Group limit reached");
  await expect(paper).toContainText("Limited by term cap");
  await expect(paper).toContainText("$260.00");
  await expect(paper).toContainText("$285.00");
  await expect(paper).not.toContainText("Staff only.");
  expect(
    await paper
      .locator("thead th")
      .evaluateAll((nodes) => nodes.every((n) => n.offsetWidth > 105 && n.offsetHeight < 100)),
  ).toBeTruthy();
  await shot("member-comparison");
  await click("Close preview");
  await click("Archive");
  await fill("Reason for archiving", "Retire plan");
  await modal.getByRole("checkbox").check();
  await save("Archive plan");
  await page.setViewportSize({ width: 390, height: 840 });
  await page.getByText("Archived plans · 1").click();
  await expect(card).toContainText("Version 3");
  expect(await card.evaluate((e) => e.scrollWidth <= e.clientWidth + 1)).toBeTruthy();
  await card.locator("summary").last().click();
  await button("View terms", card).last().click();
  await expect(paper).toContainText("$95.00");
  await expect(paper).not.toContainText("$110.00");
  expect((await api("state")).ledger).toHaveLength(0);
});
