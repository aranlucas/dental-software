"use strict";
const { test, expect } = require("./practice.cjs");
const { join } = require("node:path");
async function directory(p) {
  async function publish(change, suffix) {
    const preview = await p.api("payers/preview", change);
    return p.api("payers/save", {
      change,
      expected: preview.stamp,
      confirm: true,
      accept_warnings: true,
      request_id: "coverage-intake-test-" + suffix,
    });
  }
  const payer = await publish(
    {
      operation: "organization",
      status: "active",
      revision: 0,
      values: {
        kind: "payer",
        name: "River Dental",
        payer_id: "RV88",
        phone: "202-555-0174",
        contact: "Billing contact",
      },
      reason: "Checked directory",
    },
    "org",
  );
  const group = await publish(
    {
      operation: "group",
      revision: 0,
      status: "active",
      reason: "New employer plan",
      definition: {
        carrier: "River",
        plan_name: "North Plus",
        annual_max_cents: 124500,
        coverage_percent: 80,
      },
      values: { payer_ref: payer.entity_id, number: "G-44", name: "Management", class: "ppo" },
    },
    "group",
  );
  return group.plan_ids[0];
}
async function start(p, page, practiceURL, uploads = false) {
  await p.click("Coverage intake");
  await p.click("Request insurance");
  await expect(p.modal.getByLabel(/Request primary and secondary/)).toBeChecked();
  if (uploads) await p.modal.getByLabel(/Allow this patient to submit/).check();
  await p.click("Issue one-time pass");
  const code = await page.getByLabel("Patient pass", { exact: true }).inputValue();
  await expect(page.locator("#portal-pass-dialog")).toContainText("Insurance requested");
  await p.click("Done");
  const kiosk = await page.context().newPage();
  await kiosk.setViewportSize({ width: 390, height: 844 });
  await kiosk.goto(practiceURL + "/portal.html");
  await kiosk.getByLabel("Patient pass").fill(code);
  await p.button("Open my portal", kiosk).click();
  await expect(kiosk.locator("#insurance-request")).toContainText("Dental coverage");
  return kiosk;
}
async function submit(p, kiosk, rank = 1, file = false) {
  await p.button(rank === 1 ? "Report primary plan" : "Report secondary plan", kiosk).click();
  const m = kiosk.locator("#modal");
  await m.getByLabel("Insurance carrier").fill("River Dental");
  await m.getByLabel("Subscriber or member ID").fill(rank === 1 ? "LOCAL-4829" : "OTHER-4024");
  await m.getByLabel("Group number").fill(rank === 1 ? "G-44" : "G-UNKNOWN");
  await m.getByLabel("Plan name").fill("North Plus");
  await m
    .getByLabel("Your relationship to the subscriber")
    .selectOption(rank === 1 ? "self" : "child");
  if (rank === 2) {
    await m.getByLabel("Subscriber full name").fill("Fictional Parent");
    await m.getByLabel("Subscriber birth date").fill("1954-10-01");
  } else await expect(m.getByLabel("Subscriber full name")).toBeHidden();
  await m.getByLabel("Coverage start").fill("2026-01-01");
  if (file) {
    await m.getByLabel("Front or complete card").selectOption("1");
    await m.getByLabel("Back of card").selectOption("2");
  }
  await m.getByLabel("Full name of signer").fill("Alex Rivera");
  await m.getByRole("checkbox").check();
  await m.getByLabel("Employer").fill("Employer example");
  await expect(m.getByRole("checkbox")).not.toBeChecked();
  await m.getByRole("checkbox").check();
  expect(await m.evaluate((el) => el.scrollWidth <= el.clientWidth + 1)).toBeTruthy();
  if (process.env.ENAMEL_EVIDENCE)
    await kiosk.screenshot({
      path: join(process.env.ENAMEL_EVIDENCE, `insurance-pass-${rank}.png`),
    });
  await p.button("Submit plan for review", kiosk).click();
  await expect(m).toBeHidden();
  await expect(kiosk.locator("#insurance-request")).toContainText("Received for review");
  await expect(kiosk.locator("body")).not.toContainText("LOCAL-4829");
}
test("a mobile dental plan submission becomes a single enrollment after an independent office review", async ({
  page,
  practice: p,
  practiceURL,
}) => {
  const plan = await directory(p);
  const k = await start(p, page, practiceURL);
  try {
    await expect(k.locator("body")).not.toContainText("North Plus");
    await submit(p, k);
    await p.click("Refresh");
    const queue = page.locator("#coverage-results");
    await expect(queue).toContainText("River Dental");
    await expect(queue).not.toContainText("LOCAL-4829");
    await p.shot("coverage-submitted");
    await p.click("Review plan");
    await expect(p.modal).toContainText("One carrier and group match");
    await expect(p.modal).toContainText("LOCAL-4829");
    await p.modal.getByLabel("Coverage decision").selectOption("enroll");
    await expect(p.modal.getByLabel("Office dental plan")).toHaveValue(String(plan));
    await p.modal.getByLabel("Review reason").fill("Checked group and subscriber");
    await p.click("Preview decision");
    await expect(p.modal).toContainText("One new enrollment");
    expect((await p.api("state")).enrollments).toHaveLength(0);
    await p.modal.getByLabel("Review reason").fill("Also confirmed start date");
    await expect(p.modal.getByText("One new enrollment", { exact: false })).toHaveCount(0);
    await p.click("Preview decision");
    await p.modal.locator("[name=confirm]").check();
    await p.shot("coverage-preview");
    await p.save("Sign coverage review");
    const after = await p.api("state");
    expect(after.enrollments).toHaveLength(1);
    expect(after.enrollments[0]).toMatchObject({
      patient_id: 1,
      priority: 1,
      plan_id: plan,
      subscriber_id: "LOCAL-4829",
      subscriber_name: "Alex Rivera",
    });
    expect(after.coverage_reviews[0].enrollment_id).toBe(after.enrollments[0].id);
    expect(after.ledger).toHaveLength(0);
    await page.locator("#coverage-status").selectOption("enroll");
    await p.click("Review history");
    await expect(p.modal).toContainText("Also confirmed start date");
    await p.button("Done", p.modal).click();
    await p.click("Check eligibility");
    await expect(page.getByText("Patient coverage", { exact: true }).first()).toBeVisible();
  } finally {
    await k.close();
  }
});
test("hold linked card files for independent review and require the latest decision before new coverage", async ({
  page,
  practice: p,
  practiceURL,
}) => {
  await directory(p);
  const k = await start(p, page, practiceURL, true);
  try {
    for (const side of ["Front", "Back"]) {
      await p.button("Upload a card first", k).click();
      const form = k.locator("#modal");
      await expect(form.getByLabel("File type")).toHaveValue("insurance");
      await form.getByLabel("Title for the practice").fill(`Example card ${side}`);
      await form.getByLabel("File to upload").setInputFiles({
        name: "private.pdf",
        mimeType: "application/pdf",
        buffer: Buffer.from(`%PDF-1.7\nFictional ${side}\n%%EOF`),
      });
      await form.getByRole("checkbox").check();
      await p.button("Upload for review", k).click();
      await expect(form).toBeHidden();
    }
    await submit(p, k, 1, true);
    await p.click("Refresh");
    await p.click("Review plan");
    await expect(p.modal).toContainText("must review the card");
    await expect(p.modal.locator("select[name=decision] option[value=enroll]")).toHaveCount(0);
    await p.modal.locator("#cancel").click();
    const { patient_uploads } = await p.api("state");
    for (const u of patient_uploads)
      await p.api("uploads/review", {
        patient_id: 1,
        upload_id: u.id,
        digest: u.digest,
        decision: "filed",
        document: {
          name: u.title,
          category: "Insurance",
          note: "Private reviewer note",
          reviewed: true,
        },
        confirm: true,
        request_id: "review-example-insurance-" + u.id,
      });
    await p.click("Insurance cards");
    await p.click("Release card");
    for (const side of ["front", "back"]) {
      await expect(p.modal.locator("select[name=" + side + "]")).toHaveValue(/^[0-9]+$/);
      await expect(p.modal.locator("select[name=" + side + "] option")).toHaveCount(2);
    }
    await p.modal.getByLabel(/I reviewed/).check();
    await p.modal.getByLabel(/Authorize this/).check();
    await p.save("Authorize billing access");
    await expect(p.button("View card")).toBeVisible();
    await p.button("Coverage intake", page.locator(".ic-item")).click();
    await p.click("Review plan");
    await expect(p.modal).toContainText("Billing access to the released card ends");
    await expect(p.modal).toContainText("Filed as document");
    await expect(p.modal).not.toContainText("Private reviewer note");
    await p.modal.getByLabel("Coverage decision").selectOption("enroll");
    await p.modal.getByLabel("Review reason").fill("Reviewed both filed sides");
    await p.click("Preview decision");
    await p.modal.locator("[name=confirm]").check();
    await p.save("Sign coverage review");
    const r = (await p.api("state")).coverage_reviews[0];
    expect(r.cards.map((c) => c.side)).toEqual(["front", "back"]);
    expect(r.cards.every((c) => c.status === "filed" && c.document_id)).toBeTruthy();
    await page.locator("#coverage-status").selectOption("enroll");
    await p.click("Insurance cards");
    await expect(page.locator(".ic-item")).toContainText("Not released");
    await expect(p.button("View card")).toHaveCount(0);
    await p.click("Release card");
    await expect(p.modal.locator("select[name=back]")).toHaveValue(String(r.cards[1].document_id));
  } finally {
    await k.close();
  }
});
test("resolve a secondary request in My work and reject a competing review on mobile", async ({
  page,
  practice: p,
  practiceURL,
}) => {
  await directory(p);
  const k = await start(p, page, practiceURL);
  try {
    await submit(p, k, 2);
    await p.click("Refresh");
    await p.click("Inbox");
    await p.click("My work");
    await page.setViewportSize({ width: 390, height: 815 });
    await p.click("Review plan");
    await expect(p.modal).toContainText("Fictional Parent");
    await expect(p.modal).toContainText("No unique carrier");
    await p.shot("coverage-phone");
    await p.modal.getByLabel("Coverage decision").selectOption("decline");
    await p.modal.getByLabel("Review reason").fill("Need a current group number");
    await p.click("Preview decision");
    await p.modal.locator("[name=confirm]").check();
    const s = (await p.api("state")).coverage_submissions[0];
    const request = { patient_id: 1, submission_id: s.id };
    const info = await p.api("coverage-intake/open", request);
    const draft = {
      ...request,
      stamp: info.stamp,
      decision: "decline",
      reason: "Contact office directly",
    };
    const preview = await p.api("coverage-intake/preview", draft);
    await p.api("coverage-intake/save", {
      draft,
      stamp: preview.stamp,
      confirm: true,
      request_id: "coverage-example-second-desk",
    });
    await p.button("Sign coverage review", p.modal).click();
    await expect(p.modal.locator("#form-error")).toContainText("already on file");
    await expect(p.modal.getByLabel("Review reason")).toHaveValue("Need a current group number");
    expect((await p.api("state")).coverage_reviews).toHaveLength(1);
  } finally {
    await k.close();
  }
});
