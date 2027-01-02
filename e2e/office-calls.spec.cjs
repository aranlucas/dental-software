"use strict";
const { test, expect } = require("./practice.cjs");
const by = (page, name) => page.getByRole("button", { name, exact: true });
const press = (page, name) => by(page, name).click();
const credentials = {
  username: "client",
  password: "Fictional-passphrase-team",
  display_name: "Toni Lane",
  role: "clinician",
};
async function second(context, url) {
  const tab = await context.newPage();
  await tab.clock.install();
  await tab.goto(url);
  await tab.getByLabel("Username", { exact: true }).fill(credentials.username);
  await tab.getByLabel("Password", { exact: true }).fill(credentials.password);
  await press(tab, "Sign in");
  await expect(tab.getByRole("heading", { name: "Schedule", level: 1 })).toBeVisible();
  return tab;
}
async function advance(tab) {
  const signal = tab.waitForResponse((r) => r.url().includes("/api/office-calls/signal"), {
    timeout: 5000,
  });
  await tab.clock.fastForward(5200);
  await signal;
}
test("a room request from Chair view can be claimed, released and answered without patient details", async ({
  practice: p,
  page,
  context,
  practiceURL,
}) => {
  await p.api("staff", credentials);
  const other = await second(context, practiceURL);
  try {
    await p.click("Chair view");
    await page.locator('[data-work="chair-open:2"]').click();
    await p.click("Request help");
    const board = page.locator("#office-calls");
    await expect(board.locator("[name=station]")).toHaveValue(/Room 1/);
    await board.locator('[data-call="send:ready"]').click();
    await expect(board.locator(".oc-card")).toContainText("Waiting");
    await expect(board.locator('[data-call="send:ready"]')).toBeDisabled();
    await expect(board).not.toContainText("Alex Rivera");
    await p.shot("room-signal");
    await advance(other);
    await expect(other.locator("#oc-count")).toHaveText("1");
    const message = other.locator("#oc-banner");
    await expect(message).toHaveText("1 room request · View");
    await message.click();
    const panel = other.locator("#office-calls");
    await expect(panel).toContainText("Room 1");
    await expect(panel).not.toContainText("Rivera");
    await press(other, "On my way");
    await expect(panel.locator(".oc-card")).toContainText("Toni Lane");
    await expect(other.locator("#oc-count")).toBeHidden();
    await press(other, "Release");
    await expect(panel.locator(".oc-card")).toContainText("Waiting");
    await press(other, "On my way");
    await expect(panel.locator(".oc-card")).toContainText("On the way");
    await p.click("Refresh requests");
    await expect(board.locator(".oc-card")).toContainText("Toni Lane");
    await press(board, "Complete");
    await expect(board.locator(".oc-card")).toHaveCount(0);
    await p.click("Recent history");
    await board.locator("summary").click();
    await expect(board.locator(".oc-card")).toContainText("Completed");
    await expect(board.locator("details")).toContainText("Released");
    await p.click("Close room requests");
    await expect(board).toBeEmpty();
    await advance(other);
    await expect(panel.locator(".oc-card")).toHaveCount(0);
  } finally {
    await other.close();
  }
});
test("button revisions preserve a draft across alerts and keep the prior label on old requests", async ({
  page,
  practice: p,
}) => {
  const { click, api, shot } = p;
  await page.clock.install();
  await click("Room requests");
  await expect(page.locator('[data-call="send:phone"]')).toContainText("No responders");
  await click("Buttons");
  await click("Edit Phone call");
  const board = page.locator("#office-calls");
  const label = board.getByLabel("Button label");
  await label.fill("Call at reception");
  const prior = await api("office-calls/board");
  await api("office-calls/request", {
    station: prior.stations[0],
    preset_key: "phone",
    preset_id: 0,
    recipient: null,
    audience: "all",
    confirm: true,
    request_id: "room-alert-during-edit",
  });
  await advance(page);
  await expect(label).toHaveValue("Call at reception");
  await board.locator("[name=color]").selectOption("plum");
  await board.locator("[name=confirm]").check();
  await click("Save button");
  await expect(p.button("Edit Call at reception")).toBeVisible();
  await click("Open requests");
  await expect(board.locator(".oc-card")).toContainText("Phone call");
  await expect(board.locator(".oc-presets")).toContainText("Call at reception");
  await click("Cancel request");
  await expect(board.locator(".oc-card")).toHaveCount(0);
  await board.locator("[name=station]").selectOption({ label: "Front desk" });
  await board.locator('[data-call="send:phone"]').click();
  await expect(board.locator(".oc-card")).toContainText("Call at reception");
  await page.setViewportSize({ width: 360, height: 700 });
  await shot("mobile-office-calls");
  expect(await board.evaluate((node) => node.scrollWidth - node.clientWidth)).toBeLessThanOrEqual(
    1,
  );
  await click("Buttons");
  await click("New button");
  await label.fill("Room check");
  await board.locator("[name=confirm]").check();
  await click("Save button");
  await expect(p.button("Edit Room check")).toBeVisible();
  await click("Edit Room check");
  await board.locator("[name=active]").uncheck();
  await board.locator("[name=confirm]").check();
  await click("Save button");
  await expect(p.button("Edit Room check")).toBeVisible();
  await click("Open requests");
  await expect(board.locator(".oc-presets")).not.toContainText("Room check");
});
test("an alert to one colleague stays off other workstations and disappears after sign-out", async ({
  page,
  practice: p,
  context,
  practiceURL,
}) => {
  await p.api("staff", credentials);
  const other = await second(context, practiceURL);
  try {
    await p.click("Room requests");
    const board = page.locator("#office-calls");
    await board.locator("[name=station]").selectOption({ label: "Front desk" });
    await board.locator("[name=audience]").selectOption({ label: "Toni Lane · clinician" });
    await board.locator('[data-call="send:desk"]').click();
    await expect(board.locator(".oc-card")).toContainText("Toni Lane");
    await expect(page.locator("#oc-count")).toBeHidden();
    await advance(other);
    await expect(other.locator("#oc-banner")).toBeVisible();
    await press(other, "Sign out");
    await expect(other.locator("#oc-banner")).toHaveCount(0);
    await expect(other.locator("#office-calls-open")).toBeHidden();
    await expect(other.locator("#office-calls")).toBeEmpty();
  } finally {
    await other.close();
  }
});
