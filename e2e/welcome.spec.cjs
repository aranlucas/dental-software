"use strict";
const { test, expect } = require("./practice.cjs");
async function release(page, p, contact = false) {
  const { click, button, modal, save } = p;
  await click("Welcome passes");
  await click("New welcome pass");
  if (contact) await modal.getByLabel("Time options").selectOption("0");
  await button("Review options", modal).click();
  await expect(modal).not.toBeVisible();
  if (!contact) {
    await page.locator("[data-welcome-choice]").nth(1).check();
    await expect(page.locator("#welcome-count")).toContainText("1 time selected");
  }
  await click("Review pass");
  await modal.getByLabel(/I checked the visit/).check();
  await save("Issue welcome pass");
  return page.getByRole("textbox", { name: "Welcome pass", exact: true }).inputValue();
}
async function welcome(visitor, pass) {
  await visitor.getByLabel("One-time pass").fill(pass);
  await visitor.getByRole("button", { name: "Continue" }).click();
  await expect(visitor.getByRole("heading", { name: "About you" })).toBeVisible();
}
async function fill(visitor) {
  await visitor.getByLabel("Full name").fill("Taylor Fictional");
  await visitor.getByLabel("Date of birth").fill("1982-03-04");
  await visitor.locator("[name=callback]").selectOption("email");
  await visitor.getByLabel("Email", { exact: true }).fill("visitor@example.test");
  await visitor.getByLabel(/I agree to a reply/).check();
}
test("hand off a selected time without a chart, then book the held request from Chair view", async ({
  page,
  practice,
  practiceURL,
}) => {
  const { click, fill: field, modal, shot, save } = practice;
  const day = await page.evaluate(() => dayOffset(localDate(), 1));
  const pass = await release(page, practice);
  await click("Sign out & open kiosk");
  await expect(page).toHaveURL(practiceURL + "/welcome.html");
  await shot("welcome-login");
  await welcome(page, pass);
  await expect(page.locator("#times input")).toHaveCount(2);
  await expect(page.locator("main")).not.toContainText("Dr. Morgan");
  await page.getByLabel("09:30–10:00").check();
  await fill(page);
  await shot("welcome-form");
  await click("Review my request");
  await expect(page.locator("#review")).toContainText("09:30–10:00");
  await click("Edit details");
  await expect(page.getByLabel("Full name")).toHaveValue("Taylor Fictional");
  await click("Review my request");
  await page.getByLabel(/I checked these fictional/).check();
  await click("Send request to reception");
  await expect(page.locator("#app")).toContainText("Request received");
  await expect(page.locator("#app")).not.toContainText("Taylor Fictional");
  await expect(page.locator("input")).toHaveCount(0);
  expect(await page.evaluate(() => JSON.stringify([localStorage, sessionStorage]))).not.toContain(
    "visitor@example.test",
  );
  await click("Done");
  await page.getByRole("link", { name: "Staff sign-in" }).click();
  await field("Username", "admin");
  await field("Password", "Fictional-only-passphrase");
  await click("Sign in");
  await click("Chair view");
  await page.locator("#cal-date").fill(day);
  const card = page.locator("[data-work^='cal-welcome:']");
  await expect(card).toContainText("First visit");
  await expect(card).not.toContainText("Taylor");
  await card.click();
  await expect(page.locator(".inq-host")).toContainText("Held until");
  await click("Review registration");
  await modal.locator("select[name=choice]").selectOption("new");
  await modal.getByLabel("Requested time").selectOption("book");
  await field("Registration review note", "Checked name and date directly");
  await modal.getByLabel(/I checked the identity/).check();
  await save("Complete registration");
  await expect(page.locator(".inq-host")).toContainText("Booked during registration");
  await click("Open visit");
  await expect(page.locator("#content")).toContainText("Taylor Fictional");
  await expect(page.locator("[data-work^='cal-welcome:']")).toHaveCount(0);
});
test("revoke a contact-only pass and clear outstanding intake on the visitor's phone", async ({
  page,
  practice,
  practiceURL,
  context,
}) => {
  const pass = await release(page, practice, true);
  await practice.click("Done");
  const visitor = await context.newPage();
  try {
    await visitor.setViewportSize({ width: 390, height: 844 });
    await visitor.goto(practiceURL + "/welcome.html");
    await welcome(visitor, pass);
    await expect(visitor.locator("#times input")).toHaveCount(1);
    await fill(visitor);
    await visitor.getByRole("button", { name: "Review my request" }).click();
    expect(await visitor.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(
      true,
    );
    await practice.click("Refresh");
    await expect(page.locator(".booking-center")).toContainText("In use");
    await practice.click("End pass");
    await practice.modal.getByLabel(/End this pass/).check();
    await practice.save("End access");
    await visitor.getByLabel(/I checked these fictional/).check();
    await visitor.getByRole("button", { name: "Send request to reception" }).click();
    await expect(visitor.locator("#problem")).toContainText("unavailable");
    await expect(visitor.locator("#request")).toHaveCount(0);
    await expect(visitor.locator("#app")).not.toContainText("Taylor Fictional");
    expect((await practice.api("state")).prospect_inquiries).toEqual([]);
  } finally {
    await visitor.close();
  }
});
test("a stale time leaves the visitor form editable, then inactivity removes the request", async ({
  page,
  practice,
  practiceURL,
}) => {
  const pass = await release(page, practice);
  const day = await page.evaluate(() => dayOffset(localDate(), 1));
  await practice.click("Done");
  await page.clock.install();
  await page.goto(practiceURL + "/welcome.html");
  await welcome(page, pass);
  await page.getByLabel("09:30–10:00").check();
  await fill(page);
  await practice.api("appointments", {
    provider: "Dr. Morgan",
    operatory: "Room 1",
    patient_id: 4,
    start: day + "T09:30",
    end: day + "T10:00",
    reason: "Another booking",
  });
  await practice.click("Review my request");
  await page.getByLabel(/I checked these fictional/).check();
  await practice.click("Send request to reception");
  await expect(page.locator("#problem")).toContainText("unavailable");
  await practice.click("Refresh times");
  await expect(page.locator("#times input")).toHaveCount(1);
  await expect(page.getByLabel("Full name")).toHaveValue("Taylor Fictional");
  await page.clock.fastForward(181000);
  await expect(page.locator("#problem")).toContainText("session ended");
  await expect(page.locator("#request")).toHaveCount(0);
  expect((await practice.api("state")).prospect_inquiries).toEqual([]);
});
