"use strict";
const { test, expect } = require("./practice.cjs");
const fs = require("node:fs/promises");
const pdf = Buffer.from("%PDF-1.4\nfictional");
async function issue(page, p, replies = false) {
  const { api, click, fill, modal, save } = p;
  const day = await page.evaluate(() => localDate());
  const r = await api("care/referrals", {
    patient_id: 1,
    direction: "outgoing",
    contact: "Dr. Branch",
    specialty: "Consult",
    reason: "Private internal note",
    due_date: day,
  });
  const d = await api("documents", {
    patient_id: 1,
    media_type: "application/pdf",
    name: "hidden.pdf",
    content_base64: pdf.toString("base64"),
  });
  const plan = {
    patient_id: 1,
    referral_id: r.id,
    revision: 1,
    files: [{ document_id: d.id, revision: d.revision, title: "Share copy" }],
    service_ids: [],
    include_phone: false,
    sender: "Fictional team",
    callback: "555-0182",
    subject: "Request review",
    message: "Message to specialist",
    through: day,
  };
  const preview = await api("consults/preview", plan);
  await api("consults/prepare", {
    plan,
    recipient: "Dr. Branch",
    authority: "Release reason",
    originals_checked: true,
    digest: preview.digest,
    confirm: true,
    request_id: "consult-approved-001",
  });
  await click("Inbox");
  await click("Referral follow-up");
  await click("Refresh");
  await click("Review");
  await click("Specialist pass");
  await fill("Type the recipient name", "Dr. Branch");
  if (replies) {
    await modal.locator("[name=allow_reply]").check();
    await modal.locator("[name=allow_file]").check();
  }
  await modal.locator("[name=confirm]").check();
  await save("Issue pass");
  return page.getByRole("textbox", { name: "Specialist pass", exact: true }).inputValue();
}
async function login(page, pass) {
  await page.getByLabel("Recipient name").fill("Dr. Branch");
  await page.getByLabel("One-time pass").fill(pass);
  await page.getByRole("button", { name: "Review referral" }).click();
  await expect(page.getByRole("heading", { name: "Request review" })).toBeVisible();
}
test("sign out for a specialist, download one approved file and acknowledge the referral", async ({
  page,
  practice: p,
}) => {
  const pass = await issue(page, p);
  await p.click("Sign out & open specialist view");
  await expect(page).toHaveURL(/\/specialist\.html$/);
  await login(page, pass);
  await expect(page.locator("main")).toContainText("Message to specialist");
  await expect(page.locator("main")).not.toContainText(
    /hidden\.pdf|Private internal|Release reason|202-555-0110|Jamie Chen/,
  );
  await expect(p.button("Acknowledge receipt")).toBeDisabled();
  const [file] = await Promise.all([page.waitForEvent("download"), p.click("Save file 1")]);
  expect(await fs.readFile(await file.path())).toEqual(pdf);
  await page.getByLabel(/I received the referral/).check();
  await p.click("Acknowledge receipt");
  await expect(page.locator("main")).toContainText("Receipt recorded");
  await p.shot("specialist-receipt");
  await p.click("Sign out");
  await expect(page.locator("body")).not.toContainText("Alex Rivera");
  expect(await page.evaluate(() => localStorage.length)).toBe(0);
});
test("revoking a specialist session clears the letter on the visitor device", async ({
  page,
  practice: p,
  practiceURL,
  browser,
}) => {
  const pass = await issue(page, p);
  await p.click("Done");
  const visitor = await browser.newPage({ viewport: { width: 390, height: 846 } });
  try {
    await visitor.clock.install();
    await visitor.goto(practiceURL + "/specialist.html");
    await login(visitor, pass);
    expect(await visitor.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(
      true,
    );
    await p.click("End specialist pass");
    await p.modal.locator("[name=confirm]").check();
    await p.save("End access");
    await visitor.clock.fastForward(17000);
    await expect(visitor.getByLabel("One-time pass")).toBeVisible();
    await expect(visitor.locator("main")).not.toContainText("Alex Rivera");
  } finally {
    await visitor.close();
  }
});
test("review a specialist upload before filing the reply and routing its report for sign-off", async ({
  page,
  practice: p,
  browser,
  practiceURL,
}) => {
  const { api, click, modal, save, fill } = p;
  const pass = await issue(page, p, true);
  await click("Done");
  const visitor = await browser.newPage({ viewport: { width: 390, height: 846 } });
  try {
    await visitor.goto(practiceURL + "/specialist.html");
    await login(visitor, pass);
    const action = (name) => visitor.getByRole("button", { name, exact: true }).click();
    await Promise.all([visitor.waitForEvent("download"), action("Save file 1")]);
    await visitor.getByLabel(/I received the referral/).check();
    await action("Acknowledge receipt");
    await visitor.getByLabel("Your name and role").fill("Dr. Branch · Example office");
    await visitor.getByLabel("Reply type").selectOption("report");
    await visitor.getByLabel("Message or report summary").fill("Example report <internal>");
    const original = Buffer.from("%PDF-1.7\nExample reply\n%%EOF\n");
    await visitor
      .getByLabel("Optional attachment")
      .setInputFiles({
        name: "internal-hidden.pdf",
        mimeType: "application/pdf",
        buffer: original,
      });
    await visitor.getByLabel("Title for the attachment").fill("Report attachment");
    await visitor.getByLabel(/I verified this patient/).check();
    expect(await visitor.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(
      true,
    );
    await action("Send reply and sign out");
    await expect(visitor.locator("main")).toContainText("Reply submitted");
    await expect(visitor.locator("main")).not.toContainText("Alex Rivera");
    const before = await api("state");
    expect(before.documents).toHaveLength(1);
    expect(before.referral_reviews).toHaveLength(0);
    expect(JSON.stringify(before.specialist_replies)).not.toContain("internal-hidden");
    await click("Refresh");
    await expect(page.locator(".consults")).toContainText("Example report <internal>");
    await click("Back to list");
    await page.locator("#consult-options [name=show]").selectOption("replies");
    await click("Apply filters");
    await click("Review");
    await click("Review incoming file");
    await expect(page.locator("#uf-chart")).toContainText("Specialist reply");
    await click("Review for chart");
    const [file] = await Promise.all([page.waitForEvent("download"), click("Save PDF for review")]);
    expect(await fs.readFile(await file.path())).toEqual(original);
    await fill("Chart title without extension", "Consult report");
    await modal.getByLabel(/I verified the patient/).check();
    await modal.getByLabel(/File this original/).check();
    await save("Add to chart");
    await click("Referral #" + before.referrals[0].id);
    await click("Handle reply");
    await modal.getByLabel("Reply disposition").selectOption("report");
    await fill("Reason or next step", "Confirmed the specialist by phone");
    await modal.locator("[name=confirm]").check();
    await save("Record reply decision");
    await expect(page.locator(".consults")).toContainText("Awaiting clinical review");
    await expect(page.locator(".consults")).toContainText("Consult report.pdf");
  } finally {
    await visitor.close();
  }
});
