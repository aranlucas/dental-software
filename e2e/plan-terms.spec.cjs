"use strict";
const { test, expect } = require("./practice.cjs");
async function loadPlans(p, page) {
  const a = await p.api("insurance_plans", {
    plan_name: "Copper Trail",
    carrier: "Fictional First",
    coverage_percent: 80,
    deductible_cents: 10000,
    annual_max_cents: 100000,
  });
  const b = await p.api("insurance_plans", {
    plan_name: "Spring Grove",
    carrier: "Example Dental",
    coverage_percent: 60,
    deductible_cents: 7500,
    annual_max_cents: 160000,
  });
  const c = await p.api("insurance_plans", {
    plan_name: "Union Horizon",
    carrier: "Local",
    coverage_percent: 70,
    deductible_cents: 5500,
    annual_max_cents: 120000,
  });
  const e = await p.api("enrollments", {
    plan_id: b.id,
    patient_id: 1,
    subscriber_id: "POLICY-PRIVATE",
    subscriber_name: "Alex Rivera",
    effective_date: "2020-01-01",
  });
  await p.api("insurance/benefits", {
    scope: "plan",
    target_id: a.id,
    expected: a,
    revision: 0,
    reason: "Revised handbook",
    rules: [
      {
        label: "Routine <exam>",
        matcher: { kind: "codes", codes: ["DEMO-EXAM"] },
        priority: 1,
        waive_deductible: true,
        copay_cents: 1950,
        effective_from: "2020-01-01",
        effective_through: "",
      },
    ],
  });
  await page.evaluate(() => load());
  await p.click("Manage");
  await p.click("Payer directory");
  return { a, b, c, e };
}
async function detail(page, name) {
  await page
    .locator(".pyd-directory tr")
    .filter({ hasText: name })
    .getByRole("button", { name: "Open plan" })
    .click();
}
async function review(p) {
  await p.fill("Reason for change", "Updated booklet");
  await p.click("Review change");
  const ok = p.modal.getByLabel("I reviewed the current and proposed plan terms.");
  await expect(ok).toBeVisible();
  await ok.check();
  return ok;
}
test("compare a dated procedure across three plans, keep personal usage off paper and copy only the selected rate", async ({
  page,
  practice: p,
}) => {
  const { a, b, c, e } = await loadPlans(p, page);
  await p.click("Compare plans");
  await p.modal.getByLabel("First plan").selectOption(String(a.id));
  await p.modal.getByLabel("Second plan").selectOption(String(b.id));
  await p.modal.getByLabel("Third plan").selectOption(String(c.id));
  await p.fill("Procedure code", "demo-exam");
  await p.fill("Tooth (optional)", "7");
  await p.fill("Billed fee ($)", "85");
  await p.click("View comparison");
  const paper = page.locator("#work-paper");
  await expect(paper).toContainText("DEMO-EXAM");
  await expect(paper).toContainText("$19.50 patient copay");
  await expect(paper).toContainText("Routine <exam>");
  await expect(paper).toContainText("60%");
  await expect(paper).toContainText("Union Horizon");
  await expect(paper).not.toContainText(e.subscriber_id);
  await expect(paper).not.toContainText("Alex Rivera");
  await p.shot("terms-compare");
  await page.emulateMedia({ media: "print" });
  await expect(paper.locator("article")).toBeVisible();
  await expect(paper.locator(".paper-controls")).toBeHidden();
  await page.emulateMedia({ media: "screen" });
  await page.setViewportSize({ width: 390, height: 820 });
  expect(await paper.evaluate((el) => el.scrollWidth - el.clientWidth)).toBeLessThanOrEqual(1);
  await p.shot("terms-comparison-phone");
  await p.click("Close preview");
  await detail(page, "Spring Grove");
  await p.click("Copy plan terms");
  await p.modal.getByLabel("Copy from").selectOption(String(a.id));
  await p.modal.getByLabel("Coverage rules", { exact: true }).check();
  await review(p);
  await expect(p.modal.locator(".pt-summary")).toContainText("$19.50");
  await p.shot("terms-copy-phone");
  await p.save("Publish terms");
  const s = await p.api("state");
  expect(s.insurance_plans.find((r) => r.id === b.id)).toEqual(b);
  expect(s.enrollments).toEqual([e]);
  expect(s.plan_term_changes[0].sections).toEqual(["rates"]);
  expect(s.ledger).toEqual([]);
  await p.click("Term history");
  await expect(paper).toContainText("Copper Trail");
  await expect(paper).toContainText("Coverage rules");
  await expect(paper).toContainText("Updated booklet");
});
test("changing a default invalidates review and another staff publication blocks a stale write", async ({
  page,
  practice: p,
}) => {
  const { b } = await loadPlans(p, page);
  await detail(page, "Spring Grove");
  await p.click("Edit default benefits");
  await p.fill("Annual maximum ($)", "2050");
  const ok = await review(p);
  await p.fill("Deductible ($)", "40");
  await expect(ok).toHaveCount(0);
  await review(p);
  const draft = {
    target_id: b.id,
    base: { annual_max_cents: 170000, deductible_cents: 1000, coverage_percent: 72 },
    reason: "Second desk",
  };
  const q = await p.api("payers/terms/preview", draft);
  await p.api("payers/terms/save", {
    draft,
    stamp: q.stamp,
    confirm: true,
    request_id: "terms-second-desk-001",
  });
  await p.click("Publish terms");
  await expect(page.locator("#form-error")).toContainText("changed");
  await expect(p.modal.getByLabel("Deductible ($)")).toHaveValue("40");
  await review(p);
  await expect(p.modal).toContainText("$1,700.00");
  await p.save("Publish terms");
  await expect(page.locator(".pyd-directory")).toContainText("$2,050.00");
  await p.click("Term history");
  await expect(page.locator("#work-paper")).toContainText("Second desk");
  await expect(page.locator("#work-paper")).toContainText("$2,050.00");
});
test("a blank source coverage table requires separate confirmation before clearing existing terms", async ({
  page,
  practice: p,
}) => {
  const { b } = await loadPlans(p, page);
  await detail(page, "Copper Trail");
  await p.click("Copy plan terms");
  await p.modal.getByLabel("Copy from").selectOption(String(b.id));
  await p.modal.getByLabel("Coverage rules", { exact: true }).check();
  await review(p);
  await p.click("Publish terms");
  await expect(p.modal).toBeVisible();
  expect((await p.api("state")).plan_term_changes).toEqual([]);
  await p.modal.getByLabel(/Remove the current settings/).check();
  await p.save("Publish terms");
  expect((await p.api("state")).plan_term_changes[0].clears).toEqual(["rates"]);
});
test("compare a dated alternate, check the receiving plan for price gaps and copy just the necessary tables", async ({
  page,
  practice: p,
}) => {
  const { a, b } = await loadPlans(p, page);
  const fees = await p.api("insurance/fee-schedules", {
    purpose: "allowed",
    name: "Covered table",
    reason: "Practice",
    fees: [
      { code: "DEMO-EXAM", cents: 8000, effective_from: "2020-01-01", effective_through: "" },
      { code: "ALT", cents: 4900, effective_from: "2020-01-01", effective_through: "" },
    ],
  });
  const { after } = await p.api("insurance/fee-schedules/assign", {
    plan_id: a.id,
    expected: a,
    version_id: fees.id,
    reason: "Handbook",
  });
  const selection = {
    plan_id: a.id,
    expected_plan: after,
    previous_id: null,
    rules: [
      {
        code: "DEMO-EXAM",
        area: "posterior",
        substitute: "ALT",
        effective_from: "2020-01-01",
        effective_through: null,
      },
    ],
  };
  const { digest } = await p.api("benefits/substitutions/check", selection);
  await p.api("benefits/substitutions/save", {
    selection,
    digest,
    confirm: true,
    source: "Staff handbook",
    request_id: "alternate-price-setup-rules",
  });
  await page.evaluate(() => load());
  await p.click("Compare plans");
  await p.modal.getByLabel("First plan").selectOption(String(a.id));
  await p.modal.getByLabel("Second plan").selectOption(String(b.id));
  await p.fill("Procedure code", "DEMO-EXAM");
  await p.fill("Tooth (optional)", "4");
  await p.fill("Billed fee ($)", "85");
  await p.click("View comparison");
  const paper = page.locator("#work-paper");
  await expect(paper).toContainText("$49.00");
  await expect(paper).toContainText("ALT reduces the estimate basis by $31.00");
  await expect(paper).toContainText("Alternate benefits");
  await expect(paper).not.toContainText("Staff handbook");
  await p.shot("substitutions-terms");
  await p.click("Close preview");
  await detail(page, "Spring Grove");
  await p.click("Copy plan terms");
  await p.modal.getByLabel("Copy from").selectOption(String(a.id));
  await p.modal.getByLabel("Alternate benefits", { exact: true }).check();
  await review(p);
  await expect(p.modal.locator(".bs-gaps")).toContainText("ALT on 2020-01-01");
  await p.shot("substitutions-gaps");
  await p.modal.getByLabel("Allowed fee schedule", { exact: true }).check();
  await expect(p.modal.locator(".bs-gaps")).toHaveCount(0);
  await review(p);
  await expect(p.modal.locator(".pt-summary")).toContainText("Covered table");
  await expect(p.modal.locator(".bs-gaps")).toHaveCount(0);
  await p.save("Publish terms");
  const s = await p.api("state");
  expect(s.plan_term_changes[0].sections).toEqual(["fees", "substitutions"]);
  expect(s.benefit_substitution_versions[1].plan_id).toBe(b.id);
  expect(s.benefit_substitution_versions[1].schedule_version_id).toBe(fees.id);
  expect(s.ledger).toEqual([]);
});
