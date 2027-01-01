const { test, expect } = require("./practice.cjs");
async function init(page, practice) {
  const { click, api } = practice;
  const when = await page.evaluate(() => ({
    start: localDate(),
    end: dayOffset(localDate(), 360),
  }));
  const plan = await api("ortho/case", {
    patient_id: 1,
    title: "Example clinical case",
    revision: 0,
    service_date: when.start,
    provider: "Dr. Morgan",
    appliance: "Example fixed",
    goals: "Clinical details",
    status: "active",
    expected_end: when.end,
    target_visits: 6,
    next_date: "",
    procedure_id: 3,
    reason: "Initial plan",
    confirm: true,
    request_id: "ortho-billing-test-initial",
  });
  await page.evaluate(() => load());
  await click("Account");
  await click("Ortho billing");
  return plan;
}
async function review(practice, label) {
  const { modal, click, save } = practice;
  await modal.locator("[name=reason]").fill("Fictional office exercise");
  await click("Review changes");
  await modal.locator("[name=confirm]").check();
  await save(label);
}
test("estimate a course of care, link a service and put only the remaining posted balance on a payment plan", async ({
  page,
  practice,
}) => {
  const { click, button, fill, modal, api, shot, save } = practice;
  await init(page, practice);
  await click("Set fees");
  await fill("Total case fee ($)", "4400.03");
  await fill("Placement ($)", "85");
  await fill("Removal ($)", "315");
  await fill("Primary insurance estimate ($)", "1400");
  await fill("Expected down payment ($)", "1000");
  await fill("Reason for this change", "Pricing review");
  await click("Review changes");
  await expect(modal.locator("#ob-preview")).toContainText("$3,000.03");
  await fill("Secondary insurance estimate ($)", "250");
  await expect(modal.locator("#ob-preview")).toBeEmpty();
  await expect(button("Save schedule")).toBeHidden();
  await click("Review changes");
  await expect(modal.locator("#ob-preview")).toContainText("$2,750.03");
  await modal.locator("[name=confirm]").check();
  await save("Save schedule");
  await click("Print estimate");
  const paper = page.locator("#work-paper");
  await expect(paper).toContainText("Installment 6");
  await expect(paper).not.toContainText("Clinical details");
  await click("Close preview");
  await button("Link").first().click();
  await review(practice, "Link service");
  await expect(page.locator(".ob-stages")).toContainText("planned");
  await expect(button("Create payment plan")).toHaveCount(0);
  await api("procedures/3/complete", {});
  const charge = (await api("state")).ledger[0];
  const payment = await api("ledger", {
    patient_id: 1,
    kind: "payment",
    amount_cents: -1500,
    description: "Example receipt",
  });
  await api("allocations/create", {
    patient_id: 1,
    credit_id: payment.id,
    charge_id: charge.id,
    amount_cents: 1500,
  });
  await click("Refresh");
  await expect(page.locator(".ob-actual")).toContainText("$70.00");
  await shot("ob-schedule");
  await click("Create payment plan");
  await fill("Number of installments", "2");
  await review(practice, "Create plan");
  await expect(button("View plan")).toBeVisible();
  const result = await api("state");
  expect(result.ledger).toHaveLength(2);
  expect(result.payment_plans[0].principal_cents).toBe(7000);
  expect(result.payment_plans[0].schedule[0].amount_cents).toBe(3500);
  await click("View plan");
  await expect(page.locator("#content")).toContainText("$35.00");
});
test("keep the previous estimate, lock and reopen billing without affecting the clinical case", async ({
  page,
  practice,
}) => {
  const { click, fill, button, shot, api } = practice;
  const c = await init(page, practice);
  await click("Set fees");
  await fill("Total case fee ($)", "1750");
  await review(practice, "Save schedule");
  await click("Revise fees");
  await fill("Total case fee ($)", "1780");
  await review(practice, "Save schedule");
  await button("View estimate").last().click();
  await expect(page.locator("#work-paper")).toContainText("Historical estimate");
  await expect(page.locator("#work-paper")).toContainText("$1,750.00");
  await click("Close preview");
  await click("Close schedule");
  await review(practice, "Close schedule");
  await page.setViewportSize({ width: 390, height: 844 });
  await expect(button("Reopen")).toBeVisible();
  await expect(button("Revise fees")).toHaveCount(0);
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
  await shot("ob-mobile");
  await click("Reopen");
  await review(practice, "Reopen schedule");
  await click("Clinical case");
  await expect(page.locator(".ortho-top")).toContainText(`Case #${c.case_id}`);
  const state = await api("state");
  expect(state.ortho_cases[0].status).toBe("active");
  expect(state.ledger).toEqual([]);
});
