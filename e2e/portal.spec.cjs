"use strict";
const { test, expect } = require("./practice.cjs");
test("pass hand-off, chair check-in, form signing, portal booking and a patient message", async ({
  page,
  practice,
  practiceURL,
  request,
}) => {
  const { api, click, fill, button, modal, shot } = practice;
  const tpl = await api("form-templates/create", {
    kind: "intake",
    title: "Before your visit",
    body: "Let us know your communication preferences.",
    fields: [
      { label: "How can we help?", key: "question", type: "text", required: true },
      {
        key: "timing",
        type: "select",
        label: "Contact time",
        options: ["Morning", "Afternoon"],
        required: true,
      },
      {
        key: "review",
        type: "checkbox",
        label: "Contact me about follow-up appointments",
        required: false,
      },
    ],
  });

  const tx = await api("care/cases", {
    patient_id: 1,
    name: "Preventive visit",
    follow_up: "2030-01-02",
    options: [
      {
        name: "One visit",
        notes: "Private clinical note",
        insurance_cents: 3500,
        lines: [{ procedure_id: 3, phase: 1, fee_cents: 8500 }],
      },
    ],
  });
  await api("statements/create", { patient_id: 1 });
  const form = await api("patient-forms/create", { patient_id: 1, template_id: tpl.id });
  await api("team/contacts", {
    patient_id: 1,
    channel: "phone",
    direction: "inbound",
    subject: "Internal call log",
    body: "Fictional staff note",
    outcome: "received",
  });
  await page.evaluate(() => load());
  await click("Inbox");
  await click("Patient portal");
  await click("Write message");
  await fill("Subject", "Welcome to the office");
  await fill(
    "Message to patient",
    "Please check in when you arrive. We look forward to seeing you.",
  );
  await modal.getByRole("checkbox").check();
  await practice.save("Post to portal");
  await click("Create patient pass");

  await modal
    .getByRole("combobox", { name: "Treatment decision (optional)" })
    .selectOption(String(tx.id));
  await modal.getByRole("checkbox", { name: /Before your visit/ }).check();
  await modal.getByRole("checkbox", { name: /Include current balance/ }).check();
  await modal.getByRole("checkbox", { name: "Offer appointment times" }).check();
  await fill("Visit label", "Hygiene follow-up");
  await click("Issue one-time pass");
  const pass = await page.getByLabel("Patient pass", { exact: true }).inputValue();
  expect(pass).toHaveLength(32);
  await click("Sign out & open kiosk");
  await expect(page).toHaveURL(practiceURL + "/portal.html");
  await shot("portal-enter");
  await fill("Patient pass", pass);
  await click("Open my portal");
  await expect(page.getByRole("heading", { name: "Hello, Alex Rivera" })).toBeVisible();
  expect(await page.evaluate(() => window.enamelSessionToken)).toBeUndefined();
  await expect(page.locator("body")).not.toContainText("Internal call log");
  await expect(page.locator("body")).not.toContainText("Jamie Chen");
  await expect(page.locator("body")).toContainText("Welcome to the office");
  expect((await request.post(practiceURL + "/api/portal/enter", { data: { pass } })).status()).toBe(
    401,
  );
  await shot("portal");
  await page.setViewportSize({ width: 390, height: 844 });
  await shot("portal-mobile");
  expect(await page.evaluate(() => document.body.scrollWidth)).toBeLessThanOrEqual(390);
  await click("Confirm visit");
  await click("Yes, confirm");
  await expect(page.locator("#status")).toHaveText("Your visit is confirmed.");
  await click("Check in");
  await click("I’m here");
  await expect(page.getByText("Checked in", { exact: true })).toBeVisible();
  await click("Review form");
  await fill("How can we help?", "Book my next visit");
  await page.getByRole("combobox", { name: "Contact time" }).selectOption("Morning");
  await fill("Your full name", "Alex Rivera");
  await page.getByRole("checkbox", { name: /I reviewed/ }).check();
  await click("Sign & submit");
  await expect(page.locator("#status")).toContainText("signed and filed");

  await page.getByText(/^Statement ·/).click();
  await expect(page.getByText(/^Balance on/)).toBeVisible();
  await expect(page.getByText(/Estimated patient share/)).toContainText("$50.00");
  await expect(page.locator("body")).not.toContainText("Private clinical note");
  await click("Select this option");
  await fill("Your full name", "Alex Rivera");
  await page.getByRole("checkbox", { name: /I have reviewed these options/ }).check();
  await click("Accept option");
  await expect(page.locator("#status")).toContainText("decision has been recorded");
  await button("Choose").first().click();
  await click("Book visit");
  await expect(page.locator("#status")).toContainText("booked and confirmed");
  await expect(button("Choose")).toHaveCount(0);
  await click("Write message");
  await fill("Subject", "Follow-up question");
  await fill("Message", "Can I receive a printed receipt?");
  await click("Send message");
  await expect(page.getByText("Follow-up question", { exact: true })).toBeVisible();
  await click("Finish & sign out");
  await expect(page.locator("body")).not.toContainText("Alex");
  await expect(page.locator("body")).not.toContainText("Follow-up question");
  await expect(page.locator("#status")).toContainText("signed out");
  await api("state", undefined, "GET", 401);
  await page.getByRole("link", { name: "Staff sign-in" }).click();
  await fill("Username", "admin");
  await fill("Password", "Fictional-only-passphrase");
  await click("Sign in");
  await expect(page.getByRole("heading", { name: "Schedule", level: 1 })).toBeVisible();
  await click("Menu");
  await click("Inbox");
  await expect(page.getByText("Portal · Follow-up question", { exact: true })).toBeVisible();
  await click("Patient portal");
  await expect(page.getByText("Can I receive a printed receipt?", { exact: true })).toBeVisible();
  await shot("portal-office");
  const state = await page.evaluate(() => fetch("/api/state").then((r) => r.json()));
  expect(state.appointments.filter((a) => a.patient_id === 1)).toHaveLength(2);
  expect(state.patient_forms.find((f) => f.id === form.id)).toMatchObject({
    status: "final",
    answers: { question: "Book my next visit", timing: "Morning", review: false },
    captured_actor: { role: "patient_portal" },
  });

  expect(state.procedures.find((p) => p.id === 3).status).toBe("accepted");
  expect(state.ledger).toHaveLength(0);
});
