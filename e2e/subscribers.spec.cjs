"use strict";
const { test, expect } = require("./practice.cjs");
async function plans(p, page, member = true) {
  const first = await p.api("insurance_plans", {
    carrier: "North Health",
    plan_name: "Circle plan",
  });
  const next = await p.api("insurance_plans", {
    carrier: "Group Benefits",
    plan_name: "Preferred",
  });
  if (member)
    await p.api("enrollments", {
      plan_id: first.id,
      patient_id: 1,
      subscriber_name: "Alex Rivera",
      subscriber_id: "POL-180",
      effective_date: "2021-01-01",
    });
  await page.evaluate(() => load());
  return [first, next];
}
async function review(p, shot = "") {
  await p.fill("Reason for change", "Subscriber reviewed terms");
  await p.click("Review change");
  const agreement = p.modal.getByLabel(
    "I confirmed the patients, subscriber, priorities and dates.",
  );
  await expect(agreement).toBeVisible();
  const warnings = p.modal.getByLabel("I verified the coverage warnings.");
  if (await warnings.count()) await warnings.check();
  await agreement.check();
  if (shot) await p.shot(shot);
}
async function add(p, name) {
  await p.fill("Find a chart", name);
  await p.modal.getByRole("combobox", { name: "Matching patient" }).selectOption({ index: 1 });
  await p.click("Add to review");
}
test("attach a dependent, switch a policy in one review and stop only the individual selected", async ({
  page,
  practice: p,
}) => {
  const [first, next] = await plans(p, page);
  await p.click("Account");
  await p.click("Policy members");
  await p.click("Add dependents");
  await add(p, "Jamie Chen");
  await p.fill("Coverage begins", "2025-04-01");
  await review(p, "subscriber-add");
  await p.save("Save coverage");
  let st = await p.api("state");
  expect(st.enrollments.map((e) => e.subscriber_id)).toEqual(["POL-180", "POL-180"]);
  expect(st.enrollments[1].relationship).toBe("child");
  await p.click("Policy members");
  await expect(page.locator("#work-paper")).toContainText("Jamie Chen");
  await p.click("Change plan");
  await p.modal.getByRole("combobox", { name: "New insurance plan" }).selectOption(String(next.id));
  await p.fill("Subscriber ID", "POL-2028");
  await p.fill("Coverage begins", "2028-01-01");
  await p.modal.getByLabel(/#4 · Jamie Chen/).check();
  await review(p, "subscriber-change");
  await p.save("Save coverage");
  st = await p.api("state");
  expect(st.enrollments).toHaveLength(4);
  expect(st.enrollments.slice(0, 2).map((e) => [e.plan_id, e.end_date])).toEqual([
    [first.id, "2027-12-31"],
    [first.id, "2027-12-31"],
  ]);
  const row = page
    .locator("tr")
    .filter({ hasText: "POL-2028" })
    .filter({ has: p.button("Policy members") });
  await p.button("Policy members", row).click();
  await p.click("End coverage");
  await p.fill("Last covered day", "2028-04-30");
  await review(p);
  await p.save("Save coverage");
  st = await p.api("state");
  expect(st.enrollments.find((e) => e.plan_id === next.id && e.patient_id === 1).end_date).toBe(
    "2028-04-30",
  );
  expect(st.enrollments.find((e) => e.plan_id === next.id && e.patient_id === 4).end_date).toBe("");
  expect(st.enrollment_revisions).toHaveLength(3);
  expect(st.ledger).toEqual([]);
});
test("start with a plan and two active charts, review an outside subscriber on a phone, and view the roster", async ({
  page,
  practice: p,
}) => {
  const [first] = await plans(p, page, false);
  await p.click("Manage");
  await p.click("Payer directory");
  const row = page.locator("tr").filter({ hasText: first.plan_name });
  await p.button("Open plan", row).click();
  await page.setViewportSize({ width: 390, height: 833 });
  await p.click("Enroll members");
  await p.fill("Subscriber name", "Outside Subscriber");
  await p.fill("Subscriber ID", "PV-A10");
  await p.modal.getByRole("combobox", { name: "Relationship", exact: true }).selectOption("spouse");
  await add(p, "Sam Taylor");
  await p.shot("subscriber-phone");
  await review(p, "subscriber-phone-terms");
  expect(await p.modal.evaluate((el) => el.scrollWidth - el.clientWidth)).toBeLessThanOrEqual(1);
  await p.save("Save coverage");
  await expect(page.locator(".pyd-directory")).toContainText("Outside Subscriber");
  await p.click("Policy members");
  await expect(page.locator("#work-paper")).toContainText("Sam Taylor");
  await expect(page.locator("#work-paper")).toContainText("Alex Rivera");
  expect((await p.api("state")).subscriber_enrollments).toHaveLength(1);
});
test("reject a stale competing policy and let staff keep the selected charts for correction", async ({
  page,
  practice: p,
}) => {
  const [, next] = await plans(p, page);
  await p.click("Account");
  await p.click("Policy members");
  await p.click("Add dependents");
  await add(p, "Jamie");
  await add(p, "Sam");
  await review(p);
  await p.api("enrollments", {
    plan_id: next.id,
    patient_id: 7,
    subscriber_name: "Sam Taylor",
    subscriber_id: "BASIC-1",
    effective_date: "2022-01-01",
  });
  await p.click("Save coverage");
  await expect(page.locator("#form-error")).toContainText("Overlapping");
  await expect(p.modal.getByLabel(/Jamie Chen/)).toBeChecked();
  expect((await p.api("state")).enrollments).toHaveLength(2);
  await p.modal
    .locator(".sc-row")
    .filter({ hasText: "Sam Taylor" })
    .getByLabel("Priority")
    .fill("2");
  await expect(
    p.modal.getByLabel("I confirmed the patients, subscriber, priorities and dates."),
  ).toHaveCount(0);
  await review(p);
  await p.save("Save coverage");
  expect((await p.api("state")).enrollments).toHaveLength(4);
});
test("staff must review the affected submitted claim before ending its coverage", async ({
  page,
  practice: p,
}) => {
  await plans(p, page);
  const e = (await p.api("state")).enrollments[0];
  await p.api("procedures/3/complete", {});
  const claim = await p.api("claims/create", {
    patient_id: 1,
    enrollment_id: e.id,
    procedure_ids: [3],
  });
  for (const status of ["ready", "submitted"])
    await p.api(`claims/${claim.id}/status`, { status }, "PUT");
  const entry = await p.api("state");
  await page.evaluate(() => load());
  await p.click("Account");
  await p.click("Policy members");
  await p.click("End coverage");
  await p.fill("Last covered day", "2024-12-31");
  await review(p);
  const acknowledge = p.modal.getByLabel(new RegExp(`I reviewed claim #${claim.id}`));
  await expect(acknowledge).not.toBeChecked();
  await p.click("Save coverage");
  await expect(p.modal).toBeVisible();
  expect((await p.api("state")).enrollments[0].end_date).toBe("");
  await acknowledge.check();
  await p.save("Save coverage");
  const after = await p.api("state");
  expect(after.enrollments[0].end_date).toBe("2024-12-31");
  expect(after.claims).toEqual(entry.claims);
  expect(after.ledger).toEqual(entry.ledger);
});
