"use strict";
const { test, expect } = require("./practice.cjs"),
  fs = require("node:fs/promises");
test("filter unbooked care by matching benefits, check private exports, assign tasks and open a specific plan", async ({
  page,
  practice,
}) => {
  const { api, click, save, modal, button, shot } = practice;
  for (const [carrier, max] of [
    ["First Benefit", 20000],
    ["Second Benefit", 100000],
  ]) {
    const plan = await api("insurance_plans", {
      carrier,
      plan_name: "Example policy",
      annual_max_cents: max,
      deductible_cents: 10000,
      coverage_percent: 80,
    });
    await api("enrollments", {
      patient_id: 1,
      plan_id: plan.id,
      priority: carrier === "First Benefit" ? 1 : 2,
      subscriber_name: "Alex Rivera",
      subscriber_id: "PERSONAL-123",
      relationship: "self",
      effective_date: "2020-01-01",
    });
  }
  await api("procedures", {
    patient_id: 1,
    code: "DEMO-OTHER",
    description: "Demo procedure",
    fee_cents: 5000,
    tooth: "8",
  });
  await page.evaluate(() => load());
  await click("Reports");
  await click("Treatment finder");
  const area = page.locator("#ub-page"),
    out = area.locator("#ub-results");
  await expect(out).toContainText("5 unscheduled services");
  await expect(out).toContainText("$135.00");
  await area.getByLabel("Other upcoming visits").selectOption("none");
  await expect(out).toHaveAttribute("inert", "");
  await click("Find treatment");
  await expect(out).toContainText("No unscheduled treatment matches");
  await area.getByLabel("Other upcoming visits").selectOption("");
  await area.getByLabel("Minimum benefits left ($)").fill("500");
  await area.locator(".ub-more summary").click();
  await area.getByLabel("Check benefits on").selectOption("any");
  await click("Find treatment");
  await expect(out).toContainText("2 unscheduled services");
  await expect(out).toContainText("Second Benefit");
  await expect(out).not.toContainText("Jamie Chen");
  await out.locator(".ub-card summary").click();
  await expect(out).toContainText("$1,000.00 left");
  await shot("finder-benefits");
  await click("Print totals");
  const paper = page.locator("#work-paper");
  await expect(paper).toContainText("$135.00 across 2 services");
  await expect(paper).not.toContainText("Alex");
  await click("Close preview");
  const [file] = await Promise.all([page.waitForEvent("download"), click("Export services")]);
  const csv = await fs.readFile(await file.path(), "utf8");
  expect(csv).toContain("DEMO-OTHER");
  expect(csv).toContain("Second Benefit");
  for (const val of ["202-555", "demo0@", "PERSONAL-123", "Jamie Chen"])
    expect(csv).not.toContain(val);
  await click("Select eligible on page");
  await click("Assign follow-up (1)");
  await modal.getByLabel("Assign to").selectOption({ label: "Practice Admin" });
  await modal.getByRole("checkbox").check();
  await save("Assign tasks");
  await expect(out).toContainText("Assigned");
  await expect(out.getByLabel("Select Alex Rivera")).toBeDisabled();
  expect((await api("state")).tasks.filter((x) => x.patient_id === 1)).toHaveLength(1);
  await button("Benefits", out).click();
  await expect(page.locator("#content")).toContainText("$1,000.00");
  await expect(page.locator("#content")).toContainText("Second Benefit");
});
test("require fresh contact settings before export and prefill only one treatment line on a small screen", async ({
  page,
  practice,
}) => {
  const { api, click, button, modal, shot } = practice;
  await click("Reports");
  await click("Treatment finder");
  const results = page.locator("#ub-results");
  await expect(results).toContainText("Jamie Chen");
  const now = await page.evaluate(() => localDate());
  await api("reminders/settings", {
    patient_id: 4,
    blocked_channels: [],
    blocked_events: [],
    pause_through: now,
    confirm: true,
    note: "Patient request",
  });
  await click("Export services");
  await expect(page.locator("#notice")).toContainText("Refresh and review");
  await button("Refresh", page.locator("#ub-page")).click();
  const chart = results.locator('[data-ub-chart="4"]');
  await expect(chart).toContainText("Check contact");
  await expect(chart.getByRole("checkbox")).toBeDisabled();
  await page.setViewportSize({ width: 390, height: 844 });
  await chart.locator("summary").click();
  await expect(chart).not.toContainText("202-555-0111");
  await chart.scrollIntoViewIfNeeded();
  await shot("finder-compact");
  expect(
    await page.locator("#ub-page").evaluate((el) => el.scrollWidth <= el.clientWidth + 1),
  ).toBe(true);
  await button("Schedule", chart).click();
  await expect(modal).toBeVisible();
  await expect(modal.locator('[name="patient_id"]')).toHaveValue("4");
  await expect(modal.locator('[name="attached_procedure"]:checked')).toHaveCount(1);
  await expect(modal.locator('[name="attached_procedure"]:checked')).toHaveValue("6");
  await expect(modal.locator('[name="reason"]')).toHaveValue("Demonstration examination");
});
