"use strict";
const { test, expect } = require("./practice.cjs");
async function entered(p) {
  const me = await p.api("auth/me");
  const change = await p.api("workforce/corrections", {
    staff_id: me.id,
    request_id: "demo-pay-period-0001",
    kind: "add",
    start: "2021-01-04T08:00",
    end: "2021-01-04T15:30",
    breaks: [],
    reason: "Private punch comment",
  });
  await p.api(`workforce/corrections/${change.id}/review`, {
    status: "approved",
    revision: 1,
    note: "Reviewed",
  });
}
async function open(p) {
  await p.click("Manage");
  await p.click("Pay periods");
  await p.click("Add periods");
}
async function publish(p, page) {
  await p.click("Confirm calendar");
  await p.fill("Administrator note", "Private budget note");
  await p.modal.getByRole("checkbox").check();
  await p.save("Publish calendar");
  await expect(page.locator("#pay-board")).toBeVisible();
}
test("publish recurring dates, open a time card from the team, submit and protect the period", async ({
  practice: p,
  page,
}) => {
  await entered(p);
  await open(p);
  await p.fill("First day", "2021-01-04");
  await p.modal.getByLabel("Frequency").selectOption("weekly");
  await p.fill("Days after period end", "6");
  await p.click("Review dates");
  const review = page.locator("#pay-review");
  await expect(review).toContainText("2021-01-18");
  await expect(review).toContainText("Adjusted");
  await publish(p, page);
  const area = page.locator("#pay-board");
  await expect(area.locator("table").first()).toContainText("Ready to submit");
  await expect(area.locator("table").first()).toContainText("7h 30m");
  await p.shot("pay-progress");
  await p.click("Open card");
  await expect(page.locator("[name=published_period]")).toHaveValue("2021-01-04");
  await p.click("Next period");
  await expect(page.locator("[name=wf_from]")).toHaveValue("2021-01-11");
  await p.click("Previous period");
  await p.click("Submit card");
  await expect(p.modal).toContainText("Planned pay date · 2021-01-18");
  await p.modal.getByRole("checkbox").check();
  await p.save("Submit for approval");
  await p.click("Team progress");
  await expect(area.locator("table").first()).toContainText("Needs approval");
  await area.getByLabel("Card status").selectOption("submitted");
  await p.click("Print progress");
  await expect(page.locator("#work-paper")).toContainText("Needs approval");
  await p.click("Close preview");
  const output = page.waitForEvent("download");
  await p.click("Export progress");
  const text = await require("node:fs/promises").readFile(await (await output).path(), "utf8");
  expect(text).toContain("27000");
  expect(text).toContain("Practice Admin");
  expect(text).not.toContain("Private");
  await p.click("Withdraw dates");
  await p.click("Review withdrawal");
  await expect(review).toContainText("prevents withdrawal");
  await expect(p.button("Confirm withdrawal")).toHaveCount(0);
  await p.click("Discard review");
  await area.locator("[name=pay_period]").selectOption("2021-01-11");
  await expect(area.locator("table").first()).toContainText("No activity");
  await p.click("Withdraw dates");
  await p.click("Review withdrawal");
  await p.click("Confirm withdrawal");
  await p.fill("Administrator note", "Replacement planned");
  await p.modal.getByRole("checkbox").check();
  await p.save("Withdraw periods");
  await expect(area).toContainText("Published calendar · 1");
});
test("generate split dates through a leap day, edit and inspect them on a phone", async ({
  practice: p,
  page,
}) => {
  await open(p);
  await p.modal.getByLabel("Frequency").selectOption("twice_monthly");
  await p.fill("First day", "2024-02-01");
  await p.fill("Last day of first half", "12");
  await p.click("Review dates");
  await expect(page.locator("#pay-review")).toContainText("2024-02-29");
  await p.click("Edit dates");
  await expect(p.modal.getByLabel("Last day of first half")).toHaveValue("12");
  await p.fill("Number of periods", "4");
  await p.click("Review dates");
  await publish(p, page);
  await page.setViewportSize({ width: 390, height: 844 });
  await page.evaluate(() => scrollTo(0, 0));
  await expect(page.locator("#pay-board")).toContainText("Published calendar · 4");
  await p.shot("pay-progress-phone");
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
  await page.locator("#pay-board [name=pay_period]").selectOption("2024-02-13");
  await expect(page.locator("#pay-board .rcm-summary")).toContainText("2024-03-05");
  await p.click("Withdraw dates");
  await p.modal.locator("[name=withdraw_choice]").selectOption("later");
  await p.click("Review withdrawal");
  await expect(page.locator("#pay-review")).toContainText("3 periods");
  await p.click("Confirm withdrawal");
  await p.fill("Administrator note", "Change split date");
  await p.modal.getByRole("checkbox").check();
  await p.save("Withdraw periods");
  await expect(page.locator("#pay-board")).toContainText("Published calendar · 1");
});
test("plan a short payroll followed by the first Friday after a weekly period", async ({
  page,
  practice: p,
}) => {
  await open(p);
  await p.modal.getByLabel("Frequency").selectOption("single");
  await p.fill("First day", "2021-01-01");
  await p.fill("Through", "2021-01-03");
  await p.fill("Planned pay date", "2021-01-04");
  await p.click("Review dates");
  await publish(p, page);
  await p.click("Add periods");
  await expect(p.modal.getByLabel("First day")).toHaveValue("2021-01-04");
  await p.modal.getByLabel("Frequency").selectOption("weekly");
  await p.modal.getByLabel("Pay timing").selectOption("5");
  await expect(p.modal.getByLabel("Days after period end")).toBeHidden();
  await p.click("Review dates");
  await expect(page.locator("#pay-review")).toContainText("2021-01-15");
  await publish(p, page);
  await expect(page.locator("#pay-board")).toContainText("Published calendar · 3");
});
