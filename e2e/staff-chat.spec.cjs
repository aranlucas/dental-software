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
  const fresh = tab.waitForResponse((r) => r.url().endsWith("/api/staff-chat/signal"), {
    timeout: 5000,
  });
  await tab.clock.fastForward(8100);
  await fresh;
}
async function sendTo(page, name, text) {
  const modal = page.locator("#sc-chat");
  await press(page, "New chat");
  await modal.getByRole("checkbox", { name }).check();
  await modal.locator("textarea").fill(text);
  await press(page, "Send");
  await expect(modal.locator("#sc-history")).toContainText(text);
}
test("staff chat follows two workstations, keeps a pending reply and shows receipt and archive status", async ({
  practice: p,
  page,
  context,
  practiceURL,
}) => {
  await p.api("staff", credentials);
  const other = await second(context, practiceURL);
  try {
    await p.click("Staff chat");
    await sendTo(page, /Toni Lane/, "Meet <b>after</b> the huddle.");
    await expect(page.locator("#sc-history b").filter({ hasText: "after" })).toHaveCount(0);
    await advance(other);
    await expect(other.locator("#sc-count")).toHaveText("1");
    await expect(other.locator("body")).not.toContainText("after</b> the huddle");
    await press(other, "Staff chat");
    const otherChat = other.locator("#sc-chat");
    await other.locator("#sc-list .sc-thread").click();
    await expect(otherChat).toContainText("Meet <b>after</b>");
    await press(other, "Mark read · 1");
    await expect(by(other, "Mark read · 1")).toHaveCount(0);
    await p.click("Refresh chats");
    await expect(page.locator("#sc-chat")).toContainText("Read by Toni Lane");
    await press(other, "Reply");
    await otherChat.locator("textarea").fill("I can help");
    await press(other, "Close staff chat");
    await press(other, "Staff chat");
    await expect(otherChat.locator("textarea")).toHaveValue("I can help");
    await page.locator("#sc-room textarea").fill("Meet in room 2");
    await p.click("Send");
    await expect(page.locator("#sc-history")).toContainText("Meet in room 2");
    await advance(other);
    await expect(otherChat.locator("#sc-history")).toContainText("Meet in room 2");
    await expect(otherChat.locator("textarea")).toHaveValue("I can help");
    await expect(otherChat.locator("#sc-quote")).toContainText("Reply to Practice Admin");
    await press(other, "Send");
    await expect(otherChat.locator("#sc-history p").last()).toContainText("I can help");
    await p.click("Refresh chats");
    await expect(page.locator("#sc-history blockquote")).toContainText("Meet <b>after</b>");
    await p.shot("office-messages");
    await p.click("Archive");
    await expect(page.locator("#sc-list")).toContainText("Start a conversation");
    await p.click("Archived");
    await page.locator("#sc-list .sc-thread").click();
    await expect(p.button("Restore")).toBeVisible();
    await otherChat.locator("textarea").fill("Layout update");
    await press(other, "Send");
    await expect(otherChat.locator("#sc-history")).toContainText("Layout update");
    await p.click("Refresh chats");
    await expect(page.locator("#sc-history")).toContainText("Layout update");
    await expect(p.button("Archive")).toBeVisible();
    await p.click("Close staff chat");
    await expect(page.locator("#sc-chat")).toBeEmpty();
  } finally {
    await other.close();
  }
});
test("group participants stay visible when the search changes and a new sign-in cannot recover draft text", async ({
  practice: p,
  page,
}) => {
  const { api, click, fill, shot } = p;
  await api("staff", credentials);
  await api("staff", {
    ...credentials,
    username: "front",
    display_name: "Reception Case",
    role: "receptionist",
  });
  await api("staff", {
    ...credentials,
    username: "observer",
    display_name: "Read only",
    role: "read_only",
  });
  await page.setViewportSize({ width: 390, height: 844 });
  await click("Staff chat");
  await click("New chat");
  const chat = page.locator("#sc-chat");
  await expect(chat).not.toContainText("Read only");
  await chat.getByRole("checkbox", { name: /Toni Lane/ }).check();
  await chat.getByLabel("Find staff").fill("Reception");
  await chat.getByRole("checkbox", { name: /Reception Case/ }).check();
  await expect(chat.locator("#sc-selected")).toContainText("Toni Lane");
  await chat.getByLabel("Group name").fill("Morning preparation");
  await chat.locator("textarea").fill("Ready to meet at nine?");
  await shot("staff-chat-choice");
  await click("Send");
  await expect(chat.locator("#sc-history")).toContainText("Ready to meet");
  await expect(chat.locator("#sc-room-header")).toContainText("3 participants");
  await chat.locator("textarea").fill("Unsaved message at reception");
  await shot("staff-chat-mobile");
  expect(await chat.evaluate((el) => el.scrollWidth <= el.clientWidth + 2)).toBeTruthy();
  await click("Close staff chat");
  await click("Menu");
  await click("Sign out");
  await fill("Username", "observer");
  await fill("Password", credentials.password);
  await click("Sign in");
  await expect(page.getByRole("heading", { level: 1, name: "Schedule" })).toBeVisible();
  await expect(page.locator("#staff-chat-open")).toBeHidden();
  await expect(page.locator("#sc-chat")).toBeEmpty();
  await click("Menu");
  await click("Sign out");
  await fill("Username", "admin");
  await fill("Password", "Fictional-only-passphrase");
  await click("Sign in");
  await click("Staff chat");
  await chat.locator("#sc-list .sc-thread").click();
  await expect(chat.locator("#sc-history")).toContainText("Ready to meet at nine?");
  await expect(chat.locator("textarea")).toHaveValue("");
});
test("a delayed history response cannot repopulate chat after another team member signs in", async ({
  practice: p,
  page,
}) => {
  const { api, click, fill } = p;
  const person = await api("staff", credentials);
  const unrelated = {
    ...credentials,
    username: "different",
    display_name: "Another Person",
    role: "billing",
  };
  await api("staff", unrelated);
  const first = await api("staff-chat/send", {
    recipients: [{ id: person.id, name: credentials.display_name, role: credentials.role }],
    body: "Staff-only conversation",
    request_id: "first-private-history-001",
  });
  let release, started;
  const wait = new Promise((resolve) => (release = resolve));
  const intercepted = new Promise((resolve) => (started = resolve));
  await page.route("**/api/staff-chat/history/" + first.thread_id, async (route) => {
    const response = await route.fetch();
    started();
    await wait;
    await route.fulfill({ response });
  });
  await click("Staff chat");
  await page.locator("#sc-list .sc-thread").click();
  await intercepted;
  try {
    await click("Close staff chat");
    await click("Sign out");
    await fill("Username", unrelated.username);
    await fill("Password", unrelated.password);
    await click("Sign in");
    await click("Staff chat");
    await expect(page.locator("#sc-list")).toContainText("Start a conversation");
  } finally {
    release();
  }
  await click("Refresh chats");
  await expect(page.locator("#sc-chat")).not.toContainText("Staff-only conversation");
  await expect(page.locator("#sc-list .sc-thread")).toHaveCount(0);
  await expect(page.locator("#sc-chat")).not.toContainText("Toni Lane");
});
