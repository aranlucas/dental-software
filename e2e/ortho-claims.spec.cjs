const { test, expect } = require("./practice.cjs");
async function seed(page, practice) {
  const { api } = practice;
  const [start, period, end] = await page.evaluate(() =>
    [-70, -7, 310].map((n) => dayOffset(localDate(), n)),
  );
  const c = await api("ortho/case", {
    patient_id: 1,
    revision: 0,
    title: "Example clinical case",
    provider: "Dr. Morgan",
    goals: "Fictional plan",
    appliance: "Example system",
    status: "active",
    service_date: start,
    expected_end: end,
    target_visits: 6,
    reason: "Start",
    confirm: true,
    request_id: "example-claims-case-123",
  });
  const plan = await api("insurance_plans", {
    carrier: "Example Dental",
    plan_name: "Example policy",
  });
  await api("enrollments", {
    patient_id: 1,
    plan_id: plan.id,
    subscriber_name: "Alex Rivera",
    subscriber_id: "EX-01",
    effective_date: "2020-01-01",
  });
  const terms = {
    start,
    end,
    total_cents: 110000,
    placement_cents: 50000,
    removal_cents: 9000,
    visits: 6,
    primary_cents: 50000,
    secondary_cents: 0,
    down_cents: 12000,
    first_due: start,
    frequency: "monthly",
    payments: 6,
  };
  async function save(action, version, payload) {
    const body = {
      patient_id: 1,
      plan_id: c.id,
      case_id: c.case_id,
      version,
      action,
      reason: "Test",
      payload,
    };
    const preview = await api("ortho-billing/preview", body);
    return api("ortho-billing/record", {
      ...body,
      token: preview.token,
      request_id: `ortho-claim-setup-${action}`,
      confirm: true,
    });
  }
  const schedule = await save("schedule", 0, terms);
  await save("link", schedule.id, { key: "visit-1", procedure_id: 3 });
  await api("procedures/3/complete", {});
  await page.evaluate(() => load());
  return { period, start };
}
test("configure periodic targets, review months and open the resulting orthodontic claim from the worklist", async ({
  page,
  practice,
}) => {
  const { click, fill, save, modal, api, shot } = practice;
  const { period, start } = await seed(page, practice);
  await click("Account");
  await click("Ortho billing");
  await click("Claim schedule");
  await click("Set rule");
  await expect(modal.locator("[name=placement_date]")).toHaveValue(start);
  await fill("Treatment months", "16");
  await modal.locator("[name=interval]").selectOption("1");
  await fill("First periodic claim", period);
  await fill("Reason for this rule", "Review monthly");
  await modal.getByRole("checkbox").check();
  await save("Save rule");
  await click("Due list");
  await page.getByRole("combobox", { name: "Worklist", exact: true }).selectOption("ready");
  await expect(page.locator("#oc-results")).toContainText("Visit 1");
  await click("Select ready (1)");
  await fill("Months remaining for Visit 1", "13");
  await shot("oc-ready");
  await click("Preview drafts");
  await expect(modal).toContainText("13 of 16 mo.");
  const preview = await api("state");
  expect(preview.claims).toEqual([]);
  expect(preview.ledger).toHaveLength(1);
  await modal.getByRole("checkbox").check();
  await save("Save drafts");
  const s = await api("state");
  expect(s.claims).toHaveLength(1);
  expect(s.ledger).toEqual(preview.ledger);
  const claim = s.claims[0];
  expect(claim.orthodontics.placement_date).toBe(start);
  expect(claim.orthodontics.target).toBe(period);
  await click(`Open #${claim.id}`);
  await page.locator(".rcm-entry details summary").first().click();
  await expect(page.locator(".rcm-detail").first()).toContainText("13 of 16 months remaining");
});
