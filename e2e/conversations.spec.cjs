"use strict";
const { test, expect } = require("./practice.cjs");
async function send(page, practiceURL, api, pid, subject, body) {
  const { pass } = await api("portal/issue", {
    patient_id: pid,
    show_balance: false,
    form_ids: [],
  });
  const { token } = await api("portal/enter", { pass });
  const message = async (data) => {
    const r = await page.request.post(practiceURL + "/api/portal/action", {
      headers: { authorization: "Bearer " + token, origin: practiceURL },
      data,
    });
    const v = await r.json();
    expect(r.ok(), JSON.stringify(v)).toBeTruthy();
    return v;
  };
  const v = await message({ action: "message", subject, body });
  return { message, last: v.messages.at(-1) };
}
test("assign a patient reply, open from a task, retain an internal note and reopen on the next reply", async ({
  page,
  practice,
  practiceURL,
}) => {
  const { api, click, modal, save, shot } = practice;
  const { message, last } = await send(
    page,
    practiceURL,
    api,
    4,
    "Directions",
    "Is there parking by the building?",
  );
  await send(page, practiceURL, api, 1, "Directions", "I need help with a map.");
  await page.evaluate(() => load());
  await click("Inbox");
  await click("Conversations");
  const grid = page.locator("#cv-grid"),
    cards = grid.locator(".conversation-card"),
    filter = page.getByLabel("Conversation view");
  await expect(cards).toHaveCount(2);
  await page.getByLabel("Search conversations").fill("parking");
  await expect(cards).toHaveCount(1);
  await cards.first().click();
  await expect(page.locator("#patient-select")).toHaveValue("4");
  await expect(grid.locator(".cv-reading")).not.toContainText("help with a map");
  await click("Assign follow-up");
  await modal.getByLabel("Assign to").selectOption("1");
  await modal.getByLabel("Priority").selectOption("urgent");
  await modal.getByLabel("Internal note").fill("Ask about a staff parking pass.");
  await modal.getByRole("checkbox").check();
  await save("Save assignment");
  await filter.selectOption("mine");
  await expect(grid).toContainText("Practice Admin");
  await expect(grid).toContainText("urgent");
  await click("Add internal note");
  await modal.getByLabel("Internal note").fill("Permit available at desk two.");
  await modal.getByRole("checkbox").check();
  await save("Save internal note");
  await expect(grid.locator(".cv-history")).toContainText("Permit available");
  await page.getByLabel("Search conversations").fill("");
  await shot("conversations");
  await click("Team tasks");
  await page
    .locator("tr")
    .filter({ hasText: "Jamie Chen" })
    .getByRole("button", { name: "Open conversation" })
    .click();
  await expect(grid.locator(".cv-reading")).toContainText("Permit available");
  await click("Archive conversation");
  await modal.getByRole("checkbox").check();
  await save("Archive and close");
  await filter.selectOption("archived");
  await expect(cards).toHaveCount(1);
  await cards.first().click();
  await expect(grid).toContainText("Reopen conversation");
  let status = await message({ action: "refresh" });
  expect(JSON.stringify(status)).not.toContain("Permit available");
  expect(JSON.stringify(status)).not.toContain("staff parking");
  status = await message({
    action: "message",
    reply_to: last.key,
    body: "I will be arriving at 9.",
  });
  expect(status.messages).toHaveLength(2);
  await click("Refresh");
  await expect(cards).toHaveCount(0);
  await filter.selectOption("urgent");
  await expect(cards).toHaveCount(1);
  await page.setViewportSize({ width: 390, height: 844 });
  await cards.first().click();
  await expect(grid.locator(".cv-reading")).toContainText("arriving at 9");
  expect(await grid.evaluate((el) => el.scrollWidth <= el.clientWidth + 1)).toBe(true);
  await shot("conversations-small");
  expect(
    (await api("state")).tasks.filter(
      (t) => t.patient_id === 4 && t.status === "open" && t.title.startsWith("Portal"),
    ),
  ).toHaveLength(1);
});
test("a concurrent assignment stops archival and preserves the staff note for review", async ({
  page,
  practice,
  practiceURL,
}) => {
  const { click, api, modal } = practice;
  await send(page, practiceURL, api, 1, "Office hours", "When do you open?");
  await page.evaluate(() => load());
  await click("Inbox");
  await click("Conversations");
  await page.locator(".conversation-card").click();
  await click("Archive conversation");
  await modal.getByLabel("Internal note").fill("Answered in person");
  await modal.getByRole("checkbox").check();
  const t = (await api("state")).tasks.find((x) => x.title === "Portal · Office hours");
  await api("tasks/" + t.id, { assignee_id: 1, revision: t.revision }, "PUT");
  await click("Archive and close");
  await expect(modal.locator("#form-error")).toContainText("assignment or follow-up changed");
  await expect(modal.getByLabel("Internal note")).toHaveValue("Answered in person");
  const s = await api("state");
  expect(s.mail_routes).toHaveLength(0);
  expect(s.tasks.find((x) => x.id === t.id).status).toBe("open");
});
