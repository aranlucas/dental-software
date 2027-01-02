"use strict";
const { test, expect } = require("./practice.cjs");
async function setup(page, p, fixed = false) {
  let secondary;
  for (const index of [1, 2]) {
    const plan = await p.api("insurance_plans", {
      carrier: index === 1 ? "Summit" : "Cedar",
      plan_name: "Fictional dental",
      annual_max_cents: 50000,
      deductible_cents: index === 1 ? 0 : 1000,
      coverage_percent: index === 1 ? 40 : 75,
    });
    await p.api("enrollments", {
      plan_id: plan.id,
      patient_id: 1,
      priority: index * 10,
      subscriber_name: "Alex Rivera",
      subscriber_id: "DEMO-" + index,
      relationship: "self",
      effective_date: "2018-01-01",
    });
    if (index === 2) secondary = plan;
  }
  if (fixed)
    await p.api("insurance/benefits", {
      scope: "plan",
      target_id: secondary.id,
      expected: secondary,
      revision: 0,
      reason: "Fictional agreement",
      rules: [
        {
          label: "Fixed cost",
          matcher: { kind: "all" },
          percent: null,
          copay_cents: 1200,
          waive_deductible: false,
          priority: 1,
          effective_from: "2018-01-01",
          effective_through: "",
        },
      ],
    });
  await page.evaluate(() => load());
  await p.click("Chart");
  await p.click("Coordinate coverages");
  await p.click("Save changes");
  await p.click("Configure coverage inputs");
  const form = page.locator("#coordination-form");
  for (const i of [0, 1]) {
    await form.locator(`[name=annual_${i}]`).fill("0");
    await form.locator(`[name=deductible_${i}]`).fill("0");
  }
  const method = form.getByRole("combobox", { name: "Coordination rule", exact: true });
  await form.locator("[name=allowed_1_3]").fill("80");
  await method.selectOption("maintenance");
  await expect(form.locator("#rule_1-help")).toContainText(
    "Subtract earlier payments from the allowed fee",
  );
  return { form, method };
}
async function result(page, p) {
  const resp = page.waitForResponse((r) => r.url().endsWith("/api/insurance/coordinated-estimate"));
  await p.click("Calculate coordinated estimate");
  const value = await (await resp).json();
  await expect(p.button("Edit inputs")).toBeVisible();
  return value;
}
test("maintenance uses the remaining allowance before deductible and percentage, with a distinct result for non-duplication", async ({
  page,
  practice: p,
}) => {
  const { form, method } = await setup(page, p);
  await p.shot("coordination-maintenance");
  const res = await result(page, p);
  expect(res.coverage_results[0].lines[0].insurance_cents).toBe(3400);
  expect(res.coverage_results[1].lines[0]).toMatchObject({
    insurance_cents: 2700,
    deductible_cents: 1000,
    coordination: { adjusted_allowed_cents: 4600, base_estimate_cents: 5250 },
  });
  expect(res.totals.remaining_cents).toBe(2400);
  await expect(page.locator("#content")).toContainText("Adjusted allowance $46.00");

  expect(
    await page
      .locator(".co-results .table-wrap")
      .evaluateAll((list) => list.map((x) => x.scrollWidth - x.clientWidth)),
  ).toEqual([0, 0, 0]);
  await p.shot("combined-amounts");
  await p.click("Edit inputs");
  await expect(method).toHaveValue("maintenance");
  await expect(form.locator("#rule_1-help")).toContainText(
    "Subtract earlier payments from the allowed fee",
  );
  await method.selectOption("carve_out");
  await expect(form.locator("#rule_1-help")).toContainText("from the normal benefit");
  const other = await result(page, p);
  expect(other.totals.remaining_cents).toBe(3250);
  expect(other.coverage_results[1].lines[0].insurance_cents).toBe(1850);
  await p.click("Edit inputs");
  await method.selectOption("traditional");
  expect((await result(page, p)).totals.remaining_cents).toBe(0);
  expect((await p.api("state")).ledger).toEqual([]);
});
test("use a fixed share after a partial or exhausted secondary allowance on a narrow screen", async ({
  page,
  practice: p,
}) => {
  const { form } = await setup(page, p, true);
  await page.setViewportSize({ width: 390, height: 844 });
  await p.shot("coordination-phone");
  const res = await result(page, p);
  expect(res.coverage_results[1].lines[0]).toMatchObject({
    insurance_cents: 2400,
    deductible_cents: 1000,
    copayment: { applied_cents: 1200 },
  });
  await p.click("Edit inputs");
  await form.locator("[name=allowed_1_3]").fill("36");
  const partial = await result(page, p);
  expect(partial.coverage_results[1].lines[0]).toMatchObject({
    insurance_cents: 0,
    deductible_cents: 200,
    copayment: { applied_cents: 0 },
  });
  await p.click("Edit inputs");
  await form.locator("[name=allowed_1_3]").fill("30");
  const zero = await result(page, p);
  expect(zero.coverage_results[1].lines[0]).toMatchObject({
    insurance_cents: 0,
    deductible_cents: 0,
    copayment: { applied_cents: 0 },
  });
  await p.shot("coordination-result-phone");
  expect(
    await page.evaluate(() => document.documentElement.scrollWidth - innerWidth),
  ).toBeLessThanOrEqual(1);
});
test("staff print revalidates the estimate and never includes prior payer source notes", async ({
  page,
  practice: p,
}) => {
  const { form } = await setup(page, p);
  await form.locator("[name=source_0_3]").selectOption("staff_recorded_paid");
  for (const [field, v] of [
    ["payment", "34"],
    ["writeoff", "0"],
    ["applied", "0"],
    ["note", "Private breakdown"],
  ]) {
    await form.locator(`[name=${field}_0_3]`).fill(v);
  }
  await result(page, p);
  await p.click("Print estimate");
  const paper = page.locator("#work-paper");
  await expect(paper).toContainText("Alex Rivera");
  await expect(paper).toContainText("Staff-recorded payment");
  await expect(paper).not.toContainText("Private breakdown");
  await expect(paper).not.toContainText("DEMO-1");
  await p.shot("coordination-worksheet");
  await page.evaluate(() => {
    window.print = () => (window.printed = true);
  });
  await p.api("patients/1", { name: "Fictional correction" }, "PUT");
  await p.click("Print");
  await expect(paper).toBeHidden();
  await expect(page.locator("#notice")).toContainText(/Calculate the estimate again/);
  expect(await page.evaluate(() => !!window.printed)).toBe(false);
});
