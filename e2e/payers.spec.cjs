"use strict";
const { test, expect } = require("./practice.cjs");
async function open(p) {
  await p.click("Manage");
  await p.click("Payer directory");
}
async function save(p, shot = "") {
  await p.fill("Reason for change", "Checked the fictional booklet");
  await p.click("Review change");
  const agree = p.modal.getByLabel("I verified these contacts and the affected plans.");
  await expect(agree).toBeVisible();
  const warning = p.modal.getByLabel("I reviewed all warnings and want to continue.");
  if (await warning.count()) await warning.check();
  await agree.check();
  if (shot) await p.shot(shot);
  await p.save("Save directory change");
}
async function add(p, name = "River Health", id = "RP42") {
  await p.click("Add payer");
  await p.fill("Payer name", name);
  await p.fill("Electronic payer ID", id);
  await p.fill("Telephone", "202-555-0142");
  await p.fill("Mailing address", "Fictional claims department\nBox 111");
  await save(p);
}
async function create(p, company = false) {
  await p.click("New group plan");
  await p.modal.getByRole("combobox", { name: "Payer", exact: true }).selectOption({ index: 1 });
  if (company)
    await p.modal
      .getByRole("combobox", { name: "Employer", exact: true })
      .selectOption({ index: 1 });
  await p.fill("Plan name", "Foothill Advantage");
  await p.fill("Annual maximum ($)", "1000");
  await p.fill("Group number", "C-001");
  await p.fill("Group name", "Valley North");
  await p.modal.getByLabel("Type of plan").selectOption("ppo");
  await save(p, "payer-review");
}
test("register organizations, review a group, locate members by date, export a roster, and seed a test profile", async ({
  page,
  practice: p,
}) => {
  await open(p);
  await add(p);
  await p.click("Add employer");
  await p.fill("Employer name", "Foothill Paper");
  await p.fill("Contact person", "Jordan Lee");
  await save(p);
  await create(p, true);
  const container = page.locator(".pyd-directory");
  await expect(container).toContainText("Foothill Paper");
  await expect(container).toContainText("River Health");
  await expect(container).toContainText("$1,000.00");
  const plan = (await p.api("state")).insurance_plans[0];
  const member = {
    patient_id: 1,
    plan_id: plan.id,
    subscriber_name: "Alex Rivera",
    subscriber_id: "RR-13",
    effective_date: "2024-01-01",
  };
  await p.api("enrollments", member);
  await p.api("enrollments", {
    ...member,
    subscriber_name: "Robin Patel",
    subscriber_id: "RR-15",
    patient_id: 10,
    end_date: "2024-12-31",
  });
  await page.evaluate(() => load());
  await expect(container).toContainText("RR-13");
  await expect(container).not.toContainText("RR-15");
  await p.fill("Coverage on", "2024-06-01");
  await p.click("Show members");
  await expect(container).toContainText("RR-15");
  await p.shot("payer-plan");
  await p.fill("Patient or subscriber", "Patel");
  await p.click("Show members");
  await expect(container).not.toContainText("RR-13");
  await p.click("Print roster");
  await expect(page.locator("#work-paper")).toContainText("RR-15");
  await expect(page.locator("#work-paper")).not.toContainText("RR-13");
  await p.click("Close preview");
  const [csv] = await Promise.all([page.waitForEvent("download"), p.click("Export roster")]);
  const text = require("node:fs").readFileSync(await csv.path(), "utf8");
  expect(text).toContain("RR-15");
  expect(text).not.toContain("RR-13");
  await p.click("Back to directory");
  await p.fill("Search directory", "C-001");
  await p.click("Apply");
  await expect(container).toContainText("Foothill Advantage");
  await p.shot("payer-groups");
  await p.click("Open plan");
  await p.click("Claim files");
  await p.click("Payer profiles");
  await p.click("Add profile");
  await expect(p.modal.getByLabel("Payer ID", { exact: true })).toHaveValue("RP42");
  await p.click("Cancel");
  await p.click("Payer directory");
  await expect(container).toContainText("C-001");
});
test("combine directory entries on a phone and inspect the prior record and retained group history", async ({
  page,
  practice: p,
}) => {
  await open(p);
  await add(p);
  await create(p);
  await p.click("Back to directory");
  await add(p, "River Dental Group", "RP42");
  await page.setViewportSize({ width: 390, height: 815 });
  const box = page.locator(".pyd-directory");
  await expect(box).toContainText("River Dental Group");
  await p.shot("payer-phone");
  expect(
    await page.evaluate(() => document.documentElement.scrollWidth - innerWidth),
  ).toBeLessThanOrEqual(1);
  await box
    .locator("tr")
    .filter({ hasText: "River Health" })
    .getByRole("button", { name: "Combine", exact: true })
    .click();
  await p.modal.getByLabel("Entry to keep").selectOption({ index: 1 });
  await save(p, "payer-phone-review");
  await expect(box).toContainText("Combined into");
  await p.click("1 plan");
  await p.click("Open plan");
  await expect(box).toContainText("River Dental Group");
  await p.click("Group history");
  await expect(page.locator("#work-paper")).toContainText("River Health");
  await expect(page.locator("#work-paper")).toContainText("Revision 2");
});
test("link a legacy plan, invalidate an edited preview, and close only new enrollments", async ({
  page,
  practice: p,
}) => {
  const plan = await p.api("insurance_plans", { carrier: "River Health", plan_name: "Basic" });
  await page.evaluate(() => load());
  await open(p);
  await add(p);
  await p.click("Plans & groups");
  await p.click("Link plan");
  await p.fill("Group number", "009");
  await p.fill("Reason for change", "Checked");
  await p.click("Review change");
  const done = p.modal.getByLabel("I verified these contacts and the affected plans.");
  await expect(done).toBeVisible();
  await p.fill("Group number", "010");
  await expect(done).toHaveCount(0);
  await save(p);
  await p.click("Edit group");
  await p.modal.getByLabel("Availability").selectOption("retired");
  await save(p);
  await expect(page.locator(".pyd-directory")).toContainText("Closed to new enrollments");
  await p.api(
    "enrollments",
    {
      patient_id: 1,
      plan_id: plan.id,
      subscriber_name: "Alex Rivera",
      subscriber_id: "ABCDE",
      effective_date: "2021-01-01",
    },
    "POST",
    409,
  );
  await p.click("Back to directory");
  await page.getByRole("combobox", { name: "Show", exact: true }).selectOption("closed");
  await p.click("Apply");
  await expect(page.locator(".pyd-directory")).toContainText("010");
});
