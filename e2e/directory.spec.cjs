"use strict";
const { test, expect } = require("./practice.cjs");
// Keep all high-volume fixtures local to a single practice and browser.
async function seed(p, page, length = 501) {
  const data = await p.api("state");
  data.patients.push(
    ...Array.from({ length }, (_, i) => ({
      ...data.patients[0],
      id: 10000 + i,
      name: `Demo Person ${String(i).padStart(3, "0")}`,
      phone: `555-${String(i).padStart(4, "0")}`,
      preferred_name: i === 500 ? "Fictitious Ópal" : "",
      status: i === 497 ? "inactive" : "active",
      address: i === 498 ? "Forty Example Square" : "",
      email: `test${i}@example.test`,
      primary_provider: i === 500 || i === 498 ? "Sample dentist" : "",
      guarantor_id: i === 500 ? 1 : null,
      dob: i === 500 ? "1989-02-05" : "1981-05-10",
      medical_alerts: "",
    })),
  );
  data.duplicate_charts = { ...data.duplicate_charts, 10499: 1 };
  await page.route("**/api/state", (route) =>
    route.fulfill({ status: 200, contentType: "application/json", body: JSON.stringify(data) }),
  );
  await page.evaluate(() => load());
  return data;
}
test("browse large patient lists, keep filters while paging, and open the exact chart from a family shortcut", async ({
  practice: p,
  page,
}) => {
  await seed(p, page);
  const header = page.locator("#patient-select");
  await expect(header.locator("option")).toHaveCount(3);
  await expect(header.locator("optgroup[label=Family]")).toContainText("Demo Person 500");
  await p.click("Patients");
  const directory = page.locator("#directory-results"),
    rows = directory.locator("tbody tr");
  await expect(rows).toHaveCount(25);
  await expect(directory).toContainText("1–25 of 504 patients");
  await p.click("Next patients");
  await expect(directory).toContainText("26–50");
  await page.getByLabel("Search patients", { exact: true }).fill("Person Demo");
  await expect(directory).toContainText("1–25 of 500");
  await directory.getByLabel("Rows").selectOption("50");
  await expect(rows).toHaveCount(50);
  await directory.getByLabel("Page", { exact: true }).fill("10");
  await directory.getByLabel("Page", { exact: true }).press("Enter");
  await expect(rows.last()).toContainText("#10500");
  await expect(directory).not.toContainText("#10499");
  await p.shot("directory-large");
  await page.getByLabel("Assigned provider").selectOption("Sample dentist");
  await expect(rows).toHaveCount(2);
  await page.locator("#directory .dir-advanced summary").click();
  await page.getByLabel("Only the selected patient’s household").check();
  await expect(rows).toHaveCount(1);
  await p.button("Open chart", rows.first()).click();
  await expect(header).toHaveValue("10500");
  await header.selectOption("1");
  await expect(header).toHaveValue("1");
  await header.selectOption("find");
  const find = page.locator("#find-query");
  await find.fill("#10499");
  await expect(page.locator("#find-results")).toContainText("No matches");
  await find.fill("opal");
  await find.press("Enter");
  await expect(header).toHaveValue("10500");
  await expect(page.locator("#content .ov-heading")).toContainText("Demo Person 500");
});
test("filter by multiple identifiers on a phone and discard cached results after reloading a changed roster", async ({
  practice: p,
  page,
}) => {
  const data = await seed(p, page);
  await p.click("Patients");
  await page.setViewportSize({ width: 390, height: 844 });
  const out = page.locator("#directory-results"),
    input = page.locator("#search");
  await expect(out).toContainText("1–25");
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
  await p.shot("directory-phone");
  for (const [q, id] of [
    ["opal fictitious", 10500],
    ["02/05/1989", 10500],
    ["#10500", 10500],
    ["5550498", 10498],
    ["Example Square", 10498],
  ]) {
    await input.fill(q);
    await expect(out).toContainText("#" + id);
    await expect(out.locator("tbody tr")).toHaveCount(1);
  }
  await p.click("Clear filters");
  await expect(input).toHaveValue("");
  await page.locator("#patient-status-filter").selectOption("inactive");
  await expect(out).toContainText("#10497");
  await p.click("Clear filters");
  await page.locator("#directory .dir-advanced summary").click();
  await page.getByLabel("Exact birth date").fill("1989-02-05");
  await expect(out).toContainText("#10500");
  await p.click("Clear filters");
  await page.keyboard.press("Control+k");
  await page.locator("#find-query").fill("opal");
  data.duplicate_charts[10500] = 1;
  data.patients.at(-1).status = "archived";
  await page.evaluate(() => load());
  await page.locator("#find-query").press("Enter");
  await expect(page.locator("#patient-select")).toHaveValue("1");
  await input.fill("opal");
  await expect(out).toContainText("No matching patients");
  await expect(page.locator("#patient-select")).not.toContainText("Demo Person 500");
});
test("five thousand extra charts stay searchable without thousands of rows or header options", async ({
  practice: p,
  page,
}) => {
  await seed(p, page, 5000);
  await p.click("Patients");
  await expect(page.locator("#patient-select option")).toHaveCount(3);
  const output = page.locator("#directory-results");
  await expect(output.locator("tbody tr")).toHaveCount(25);
  await expect(output.locator("tbody tr").first()).toContainText("Alex Rivera");
  await page.locator("#search").fill("Demo");
  await expect(output.locator("tbody tr")).toHaveCount(25);
  await page.getByRole("combobox", { name: "Sort by", exact: true }).selectOption("recent");
  await expect(output.locator("tbody tr").first()).toContainText("#14999");
  await page.locator("#search").fill("#14999");
  await p.button("Open chart", output).click();
  await expect(page.locator("#patient-select")).toHaveValue("14999");
  await expect(page.locator("#patient-select optgroup[label='Recent patients']")).toContainText(
    "Alex Rivera",
  );
  await page.keyboard.press("Control+k");
  await page.locator("#find-query").fill("Demo Person 4998");
  await page.locator("#find-query").press("Enter");
  await expect(page.locator("#patient-select")).toHaveValue("14998");
  await p.click("Sign out");
  await expect(page.locator("#patient-select option")).toHaveCount(0);
  await expect(page.locator("body")).not.toContainText("Demo Person 4998");
});
