"use strict";
const { test, expect } = require("./practice.cjs");
const { returningIntake } = require("./returning-intake.cjs");

async function portal(page, p, url) {
  const data = await returningIntake(page, p);
  const { target } = data;
  const { proposal } = await p.api("patient-forms/prefill-options", {
    patient_id: 1,
    form_id: target.id,
    revision: target.revision,
  });
  const { pass } = await p.api("portal/issue", {
    patient_id: 1,
    form_ids: [target.id],
    show_balance: false,
    intake_prefills: [
      { form_id: target.id, digest: proposal.digest, fields: ["contact", "timing"], confirm: true },
    ],
  });
  await page.goto(url + "/portal.html");
  await p.fill("Patient pass", pass);
  await p.click("Open my portal");
  return data;
}
async function choose(page, p) {
  await p.click("Review previous answers");
  const modal = page.locator("#modal");
  await expect(modal).toContainText("Morning");
  await expect(modal).not.toContainText("Ask <only me>");
  await expect(modal).not.toContainText("Original Signer");
  const contact = modal.getByRole("checkbox", { name: /^How should/ }),
    timing = modal.getByRole("checkbox", { name: /Best time/ });
  await expect(timing).toBeDisabled();
  await contact.check();
  await timing.check();
  await contact.uncheck();
  await expect(timing).not.toBeChecked();
  await contact.check();
  await timing.check();
  await p.shot(page.viewportSize().width < 600 ? "portal-prior-mobile" : "portal-prior");
  await p.click("Use selected answers");
  await expect(page.locator('[name="answer-contact"]')).toHaveValue("Phone");
  await expect(page.locator('[name="answer-timing"]')).toHaveValue("Morning\n8–10 am");
  await expect(page.locator('[name="answer-review"]')).not.toBeChecked();
  await expect(page.locator('[name="signer_name"]')).toHaveValue("");
}
async function finish(page, p) {
  await page.locator('[name="answer-contact"]').selectOption("In person");
  await page.locator('[name="answer-review"]').check();
  await p.fill("Your full name", "Fictional Alex Rivera");
  await page.locator('[name="acknowledged"]').check();
  await p.click("Sign & submit");
}
test("staff limit a personal release to two responses and the patient can change them before signing on mobile", async ({
  page,
  practice: p,
}) => {
  const { target } = await returningIntake(page, p);
  await p.click("Inbox");
  await p.click("Patient portal");
  await p.click("Create patient pass");
  const checkbox = p.modal.getByRole("checkbox", { name: /Welcome back/ });
  const review = `Review answers to share for #${target.id}`;
  await expect(p.button(review)).toBeHidden();
  await checkbox.check();
  await p.click(review);
  const prior = p.modal.locator(".ip-release");
  await prior.getByLabel("How should we get in touch?").check();
  const agree = prior.getByLabel(/Allow this patient/);
  await agree.check();
  await prior.getByLabel("Best time").check();
  await expect(agree).not.toBeChecked();
  await p.click("Issue one-time pass");
  await expect(page.locator("#form-error")).toContainText("Select and confirm");
  await checkbox.uncheck();
  await expect(prior).toBeHidden();
  await expect(prior).not.toContainText("Morning");
  await checkbox.check();
  await p.click(review);
  await expect(prior.getByLabel("How should we get in touch?")).not.toBeChecked();
  await prior.getByLabel("How should we get in touch?").check();
  await prior.getByLabel("Best time").check();
  await agree.check();
  await prior.scrollIntoViewIfNeeded();
  await p.shot("pass-prior-release");
  await p.click("Issue one-time pass");
  await expect(page.locator("#portal-pass-dialog")).toContainText("1 with prior answers");
  const pass = await page.getByLabel("Patient pass", { exact: true }).inputValue();
  await p.click("Sign out & open kiosk");
  await page.setViewportSize({ width: 380, height: 812 });
  await p.fill("Patient pass", pass);
  await p.click("Open my portal");
  await expect(p.button("Start blank")).toBeVisible();
  await expect(page.locator("body")).not.toContainText("Morning");
  await choose(page, p);
  expect(
    await page.locator("#modal").evaluate((el) => el.scrollWidth - el.clientWidth),
  ).toBeLessThan(2);
  await finish(page, p);
  await expect(page.locator("#status")).toContainText("signed and filed");
  await p.click("View signed form");
  const copy = page.locator(".signed-form-copy");
  await expect(copy).toContainText("In person");
  await expect(copy).not.toContainText("Morning");
  await expect(copy).not.toContainText("Original Signer");
  await p.click("Done");
  await expect(p.button("Review previous answers")).toHaveCount(0);
});
test("a correction while reviewing prior answers requires a new selection or a blank start", async ({
  page,
  practice: p,
  practiceURL,
}) => {
  const { correct } = await portal(page, p, practiceURL);
  await choose(page, p);
  await correct();
  await finish(page, p);
  await expect(page.locator("#problem")).toContainText("earlier intake changed");
  await p.click("Cancel");
  await p.click("Start blank");
  await expect(page.locator('[name="answer-contact"]')).toHaveValue("");
  await expect(page.locator('[name="signer_name"]')).toHaveValue("");
  await finish(page, p);
  await expect(page.locator("#status")).toContainText("signed and filed");
  const signed = (await p.api("state")).patient_forms[1];
  expect(signed.status).toBe("final");
  expect(signed).not.toHaveProperty("prefill");
});
test("terminating a session while selected prior answers load leaves the kiosk blank", async ({
  page,
  practice: p,
  practiceURL,
}) => {
  await portal(page, p, practiceURL);
  await expect(p.button("Review previous answers")).toBeVisible();
  let resume;
  const pending = new Promise((resolve) => (resume = resolve));
  await page.route("**/api/portal/action", async (route) => {
    if (route.request().postDataJSON().action !== "review_prior") return route.continue();
    const response = await route.fetch();
    await pending;
    await route.fulfill({ response });
  });
  const sent = page.waitForRequest(
    (r) => r.url().endsWith("/api/portal/action") && r.postDataJSON().action === "review_prior",
  );
  await p.click("Review previous answers");
  await sent;
  const replied = page.waitForResponse(
    (r) =>
      r.url().endsWith("/api/portal/action") &&
      r.request().postDataJSON().action === "review_prior",
  );
  await page.evaluate(() => window.dispatchEvent(new Event("pagehide")));
  await expect(p.button("Open my portal")).toBeVisible();
  resume();
  await replied;
  await expect(page.locator("#modal")).not.toBeVisible();
  await expect(page.locator("body")).not.toContainText("Morning");
  await expect(page.locator("body")).not.toContainText("Welcome back");
});
test("staff cannot issue a pass mid-review and deselecting an intake discards the late response", async ({
  page,
  practice: p,
}) => {
  const { target } = await returningIntake(page, p);
  await p.click("Inbox");
  await p.click("Patient portal");
  await p.click("Create patient pass");
  const assigned = p.modal.getByRole("checkbox", { name: /Welcome back/ });
  await assigned.check();
  let finish;
  const paused = new Promise((resolve) => (finish = resolve));
  await page.route("**/api/patient-forms/prefill-options", async (route) => {
    const response = await route.fetch();
    await paused;
    await route.fulfill({ response });
  });
  const sent = page.waitForRequest((r) => r.url().endsWith("prefill-options"));
  await p.click(`Review answers to share for #${target.id}`);
  await sent;
  await p.click("Issue one-time pass");
  await expect(page.locator("#form-error")).toContainText("Wait for the answers");
  await assigned.uncheck();
  await expect(page.locator("#form-error")).toBeEmpty();
  const loaded = page.waitForResponse((r) => r.url().endsWith("prefill-options"));
  finish();
  await loaded;
  await expect(p.modal).not.toContainText("Morning");
  await p.click("Issue one-time pass");
  await expect(page.locator("#portal-pass-dialog")).toContainText("0 forms");
});
