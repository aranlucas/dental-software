"use strict";
const { test, expect } = require("./practice.cjs");
async function two(page, p) {
  const ids = [];
  for (const order of [1, 2]) {
    const plan = await p.api("insurance_plans", {
      carrier: order === 1 ? "Summit" : "River",
      plan_name: order === 1 ? "Pine" : "Blue",
      annual_max_cents: 125000,
      deductible_cents: order === 1 ? 1000 : 0,
      coverage_percent: order === 1 ? 40 : 60,
    });
    const enrollment = await p.api("enrollments", {
      patient_id: 1,
      plan_id: plan.id,
      subscriber_name: "Alex Rivera",
      subscriber_id: "SECRET-" + order,
      relationship: "self",
      priority: 10 * order,
      effective_date: "2020-01-01",
    });
    ids.push(enrollment.id);
  }
  await page.evaluate(() => load());
  await p.click("Account");
  await p.click("Benefit balances");
  await p.click("Estimate services");
  await page
    .locator("#prj-items")
    .getByLabel(/examination/)
    .check();
  await p.click("Coordinate dental plans");
  const editor = page.locator("#prj-joint");
  const method = editor.getByRole("combobox", { name: "Plan 2 coordination", exact: true });
  const basis = editor.getByRole("combobox", { name: "Contract calculation", exact: true });
  await method.selectOption("maintenance");
  await basis.selectOption("lowest");
  return { editor, method, basis, review: page.locator("#prj-review"), ids };
}
async function release(p) {
  await p.click("Save projection");
  await expect(p.modal).toContainText("Each plan has a separate deductible");
  await p.modal.getByRole("checkbox").check();
  await p.save("Save projection");
}
async function update(p, page, id) {
  const request = {
    patient_id: 1,
    enrollment_id: id,
    service_date: await page.evaluate(() => localDate()),
  };
  const b = await p.api("benefits/balance", request);
  await p.api("benefits/record", {
    ...request,
    digest: b.digest,
    source: "Private updated activity",
    used_cents: 124950,
    deductible_cents: 0,
    request_id: "joint-review-newer-activity",
    confirm: true,
  });
}
test("coordinate a treatment across two plans, retain the reviewed order in a case and show only amounts on a personal pass", async ({
  page,
  practice: p,
  practiceURL,
  context,
}) => {
  const { editor, review, method, basis } = await two(page, p);
  await editor.scrollIntoViewIfNeeded();
  await p.shot("joint-options");
  await p.click("Calculate estimate");
  await expect(review).toContainText("Patient share$22.00");
  await review.locator(".prj-split summary").nth(1).click();
  await expect(review).toContainText("Adjusted allowance $55.00");
  await expect(review).not.toContainText("SECRET-");
  await p.shot("joint-results");
  await method.selectOption("carve_out");
  await expect(review).toBeEmpty();
  await p.click("Calculate estimate");
  await expect(review).toContainText("Patient share$34.00");
  await basis.selectOption("none");
  await expect(review).toBeEmpty();
  await method.selectOption("maintenance");
  await p.click("Calculate estimate");
  await release(p);
  await page.locator(".prj-saved > summary").click();
  await p.click("Print projection");
  const paper = page.locator("#work-paper");
  await expect(paper).toContainText("Estimated patient share $22.00");
  await expect(paper).toContainText("Estimated payment $30.00");
  await expect(paper).toContainText("Estimated payment $33.00");
  await expect(paper).not.toContainText("Your share includes the estimated deductible.");
  await expect(paper).not.toContainText("SECRET-");
  await p.shot("joint-print");
  await p.click("Close preview");
  const [quote] = (await p.api("state")).office_projections;
  await p.click("Treatment");
  await p.click("Cases");
  await p.click("New case");
  await p.fill("Case name", "Joint insurance");
  await p.fill("Option name", "Exam");
  await p.modal.getByLabel(/Demonstration examination/).check();
  await p.modal.getByRole("combobox", { name: /office projection/i }).selectOption(`${quote.id}-1`);
  await expect(p.modal).toContainText("Est. patient $22.00");
  await expect(p.modal).toContainText("Summit $30.00");
  await p.save("Present case");
  await p.click("Print case");
  await expect(paper).toContainText("Plan 2 $33.00");
  await expect(paper).not.toContainText("SECRET-");
  await p.click("Close preview");
  const [care] = (await p.api("state")).treatment_cases;
  const grant = await p.api("portal/issue", {
    patient_id: 1,
    case_id: care.id,
    case_revision: 1,
    form_ids: [],
    show_balance: false,
  });
  const patient = await context.newPage();
  try {
    await patient.goto(practiceURL + "/portal.html");
    await patient.getByLabel("Patient pass", { exact: true }).fill(grant.pass);
    await patient.getByRole("button", { name: "Open my portal", exact: true }).click();
    await expect(patient.locator("body")).toContainText("Plan 1 $30.00");
    await expect(patient.locator("body")).toContainText("Plan 2 $33.00");
    await expect(patient.locator("body")).not.toContainText("Summit");
    await expect(patient.locator("body")).not.toContainText("SECRET-");
  } finally {
    await patient.close();
  }
  expect((await p.api("state")).ledger).toEqual([]);
});
test("a secondary change holds the patient copy even with the same primary terms", async ({
  page,
  practice: p,
}) => {
  const { ids } = await two(page, p);
  await p.click("Calculate estimate");
  await release(p);
  await page.locator(".prj-saved > summary").click();
  await p.click("Print projection");
  const paper = page.locator("#work-paper");
  await expect(paper).toBeVisible();
  await page.evaluate(() => {
    window.print = () => (window.printed = true);
  });
  await update(p, page, ids[1]);
  await p.click("Print");
  await expect(page.locator("#notice")).toContainText(/no longer current/);
  await expect(paper).toBeHidden();
  expect(await page.evaluate(() => !!window.printed)).toBe(false);
  await page.evaluate(() => load());
  await expect(page.locator(".prj-saved")).toContainText("Needs review");
});
test("keep plan order, benefit controls and results usable on a phone when reverting to one plan", async ({
  page,
  practice: p,
}) => {
  const { editor, review, method } = await two(page, p);
  await page.setViewportSize({ width: 390, height: 844 });
  await method.scrollIntoViewIfNeeded();
  await p.shot("joint-options-phone");
  expect(
    await page.evaluate(() => document.documentElement.scrollWidth - innerWidth),
  ).toBeLessThanOrEqual(1);
  await p.click("Calculate estimate");
  await expect(review).toContainText("Patient share$22.00");
  await review.locator(".prj-split summary").nth(1).click();
  await review.locator("h3").first().scrollIntoViewIfNeeded();
  await p.shot("joint-results-phone");
  expect(
    await page.evaluate(() => document.documentElement.scrollWidth - innerWidth),
  ).toBeLessThanOrEqual(1);
  await p.click("Use one plan");
  await expect(review).toBeEmpty();
  await expect(editor).not.toContainText("Plan 2 coordination");
  await p.click("Calculate estimate");
  await expect(review).toContainText("Estimated patient share$55.00");
  await p.click("Coordinate dental plans");
  await expect(review).toBeEmpty();
  await expect(method).toHaveValue("");
});
test("an older response after switching back to a single plan never restores a combined projection", async ({
  page,
  practice: p,
}) => {
  const { review } = await two(page, p);
  let release;
  const hold = new Promise((resolve) => {
    release = resolve;
  });
  let fetched;
  const waiting = new Promise((resolve) => {
    fetched = resolve;
  });
  await page.route(
    "**/api/benefits/estimate",
    async (route) => {
      const response = await route.fetch();
      fetched();
      await hold;
      await route.fulfill({ response });
    },
    { times: 1 },
  );
  await p.click("Calculate estimate");
  await waiting;
  const delivered = page.waitForResponse((r) => r.url().endsWith("/api/benefits/estimate"));
  try {
    await p.click("Use one plan");
  } finally {
    release();
  }
  await delivered;
  await expect(review).toBeEmpty();
  await p.click("Calculate estimate");
  await expect(review).toContainText("Estimated patient share$55.00");
  await expect(review).not.toContainText("Combined estimate");
});
