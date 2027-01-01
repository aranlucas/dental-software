"use strict";
const { test, expect } = require("./practice.cjs");
const { join } = require("node:path");
const btn = (el, name) => el.getByRole("button", { name, exact: true });
async function login(page, practice, practiceURL) {
  const { api } = practice;
  const { pass } = await api("portal/issue", { patient_id: 1, show_balance: false, form_ids: [] });
  const visitor = await page.context().newPage();
  await visitor.setViewportSize({ width: 390, height: 844 });
  await visitor.goto(practiceURL + "/portal.html");
  await visitor.getByLabel("Patient pass").fill(pass);
  await btn(visitor, "Open my portal").click();
  await expect(visitor.getByRole("heading", { name: "Messages", exact: true })).toBeVisible();
  return visitor;
}
test("explicit read markers, replies and personal follow-up survive portal refresh", async ({
  page,
  practice,
  practiceURL,
}) => {
  const { api, click, modal, save, shot } = practice;
  await click("Inbox");
  await click("Patient portal");
  await click("Write message");
  await modal.getByLabel("Subject").fill("Reaching the practice");
  await modal.getByLabel("Message to patient").fill("The front desk is on floor one.");
  await modal.getByRole("checkbox").check();
  await save("Post to portal");
  const office = page.locator(".mb-thread");
  await expect(office).toHaveCount(1);
  const visitor = await login(page, practice, practiceURL);
  try {
    const thread = visitor.locator(".pu-conversation");
    await expect(thread).toContainText("1 unread");
    await btn(thread, "Mark read").click();
    await expect(thread).not.toContainText("1 unread");
    await click("Refresh");
    await expect(office).toContainText("Patient marked read");
    await btn(thread, "Reply").click();
    await expect(visitor.getByLabel("Subject")).toHaveCount(0);
    await visitor.getByLabel("Message", { exact: true }).fill("Can someone show me the lift?");
    await btn(visitor, "Send message").click();
    await expect(thread).toContainText("Can someone show me the lift?");
    await click("Refresh");
    await expect(office).toHaveCount(1);
    await expect(office.locator(".mb-unread")).toBeVisible();
    await office.locator("summary").click();
    await shot("message-office");
    await btn(office, "Mark read").click();
    await expect(btn(office, "Mark unread")).toBeVisible();
    await btn(office, "Reply").click();
    await expect(modal).toContainText("Reaching the practice");
    await expect(modal.getByLabel("Subject")).toHaveCount(0);
    await modal.getByLabel("Message to patient").fill("Please meet the team by the entrance.");
    await modal.getByRole("checkbox").check();
    await save("Post to portal");
    await btn(visitor, "Refresh").click();
    await expect(thread).toContainText("meet the team by the entrance");
    await expect(thread).toHaveCount(1);
    await thread.locator("summary").click();
    await thread.scrollIntoViewIfNeeded();
    if (process.env.ENAMEL_EVIDENCE)
      await visitor.screenshot({ path: join(process.env.ENAMEL_EVIDENCE, "message-mobile.png") });
    expect(await thread.evaluate((el) => el.scrollWidth <= el.clientWidth + 1)).toBe(true);
    await btn(thread, "Reply").click();
    await visitor.getByLabel("Message", { exact: true }).fill("Thank you for arranging this.");
    await btn(visitor, "Send message").click();
    await expect(thread).toContainText("Thank you for arranging this.");
    const s = await api("state");
    expect(s.communications.filter((m) => m.direction === "inbound").map((m) => m.task_id)).toEqual(
      [s.tasks[1].id, s.tasks[1].id],
    );
    expect(s.tasks).toHaveLength(2);
  } finally {
    await visitor.close();
  }
});
test("stale kiosk replies retain their unsent words and never land in a different conversation", async ({
  page,
  practice,
  practiceURL,
}) => {
  const { api } = practice;
  const root = await api("portal/reply", {
    patient_id: 1,
    subject: "Follow-up",
    body: "Welcome",
    publish: true,
  });
  const visitor = await login(page, practice, practiceURL);
  try {
    await btn(visitor, "Reply").click();
    await visitor.getByLabel("Message", { exact: true }).fill("My unsent reply");
    await api("portal/reply", {
      patient_id: 1,
      reply_to: root.id,
      body: "New information",
      publish: true,
    });
    await btn(visitor, "Send message").click();
    await expect(visitor.locator("#problem")).toContainText("conversation changed");
    await expect(visitor.getByLabel("Message", { exact: true })).toHaveValue("My unsent reply");
    await btn(visitor, "Cancel").click();
    await api("portal/reply", {
      patient_id: 1,
      subject: "Follow-up",
      body: "Separate topic",
      publish: true,
    });
    await btn(visitor, "Refresh").click();
    await expect(visitor.locator(".pu-conversation")).toHaveCount(2);
    expect((await api("state")).communications).toHaveLength(3);
  } finally {
    await visitor.close();
  }
});
