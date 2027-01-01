"use strict";
const { test, expect } = require("./practice.cjs");
async function release(page, p, files = false) {
  const { click, button, modal, api, save } = p;
  const source = await api("sources/directory", {
    active: true,
    details: {
      kind: "doctor",
      name: "Dr. Maple",
      organization: "Example Office",
      phone: "202-555-0140",
      specialty: "General dentistry",
    },
    request_id: "intake-clinical-provider",
    confirm: true,
  });
  await click("Welcome passes");
  await click("Refresh");
  await click("New welcome pass");
  await modal.getByLabel("Time options").selectOption("0");
  await modal.getByLabel("Office-only referral source").selectOption(String(source.id));
  await modal.getByRole("combobox", { name: "Form for", exact: true }).selectOption("doctor");
  if (files) await modal.locator("[name=allow_files]").check();
  await button("Review options", modal).click();
  await expect(modal).not.toBeVisible();
  await expect(page.locator("#content")).toContainText("Referring office");
  await click("Review pass");
  await modal.getByLabel(/I checked the visit/).check();
  await save("Issue welcome pass");
  return page.getByRole("textbox", { name: "Welcome pass", exact: true }).inputValue();
}
async function writeForm(visitor, pass) {
  await visitor.getByLabel("One-time pass").fill(pass);
  await visitor.getByRole("button", { name: "Continue" }).click();
  await visitor.getByLabel("Full name").fill("Fictional Transfer");
  await visitor.getByLabel("Date of birth").fill("1975-03-13");
  await visitor.getByLabel("Phone", { exact: true }).fill("202-555-0139");
  await visitor.getByLabel("Your name and role").fill("Dr. Maple · dentist");
  await visitor.getByLabel("Requested specialty").fill("Restorative");
  await visitor.getByLabel("Procedure or consultation").fill("Consultation");
  await visitor.getByLabel("Requested priority").selectOption("urgent");
  await visitor.locator(".intake-referral summary").click();
  await visitor.getByLabel("14", { exact: true }).check();
  await visitor.getByLabel("15", { exact: true }).check();
  await visitor.getByLabel("Clinical notes").fill("Fictional information <clinical>");
  await visitor.getByLabel(/I am authorized by/).check();
}
async function review(visitor) {
  const click = (name) => visitor.getByRole("button", { name, exact: true }).click();
  await click("Review referral");
  await expect(visitor.locator("#review")).toContainText("14, 15");
  await expect(visitor.locator("#review")).toContainText("Fictional information <clinical>");
  await visitor.getByLabel(/I verified the referral/).check();
  await click("Submit referral");
  await expect(visitor.locator("#app")).toContainText("Referral received");
  await expect(visitor.locator("main")).not.toContainText("Fictional Transfer");
}
async function register(p, page) {
  const { click, save, modal, fill } = p;
  await click("Refresh");
  await click("Inbox");
  await click("Inquiries");
  await click("Review");
  await expect(page.locator(".inq-host")).toContainText("separate clinical form");
  await expect(page.locator(".inq-host")).not.toContainText("<clinical>");
  await click("Review registration");
  await modal.locator("[name=choice]").selectOption("new");
  await fill("Registration review note", "Verified matching information");
  await modal.getByLabel(/I checked the identity/).check();
  await save("Complete registration");
}
async function record(p, files = false) {
  const { click, modal, fill, save } = p;
  await click("Referral intake");
  await click("Review form");
  await expect(modal).toContainText("Fictional information <clinical>");
  await modal.getByRole("combobox", { name: "Decision", exact: true }).selectOption("record");
  await fill("Registered full name", "Fictional Transfer");
  await fill("Registered birth date", "1975-03-13");
  if (files) {
    await modal.getByLabel(/Send to File intake · Clinical file 2/).check();
    await modal.getByLabel(/I reviewed the files/).check();
  }
  await fill("Review note", "Verified chart and sender");
  await modal.getByLabel(/I checked the sender/).check();
  await save("Save review");
}
test("receive a provider form, register the patient and verify clinical details separately", async ({
  page,
  browser,
  practice: p,
  practiceURL,
}) => {
  const { click, api, shot } = p;
  const pass = await release(page, p);
  await click("Done");
  const v = await browser.newPage({ viewport: { width: 390, height: 856 } });
  try {
    await v.goto(practiceURL + "/welcome.html");
    await writeForm(v, pass);
    expect(await v.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
    await review(v);
  } finally {
    await v.close();
  }
  expect((await api("state")).referrals).toHaveLength(0);
  await register(p, page);
  await record(p);
  await page.locator("#incoming-filter select").selectOption("done");
  await click("Apply filters");
  await expect(page.locator(".consults")).toContainText("Recorded");
  await shot("incoming-review");
  await click("Open referral");
  await expect(page.locator(".consults")).toContainText("14, 15");
  await expect(page.locator(".consults")).toContainText("Dr. Maple");
  expect((await api("state")).referrals[0].direction).toBe("incoming");
});
test("review file titles before releasing selected originals to the registered chart’s intake queue", async ({
  page,
  practice: p,
  practiceURL,
  browser,
}) => {
  const { modal, save, click, api } = p;
  const pass = await release(page, p, true);
  await click("Done");
  const v = await browser.newPage({ viewport: { width: 390, height: 844 } });
  try {
    await v.goto(practiceURL + "/welcome.html");
    await writeForm(v, pass);
    await v.getByLabel("Number of attachments").selectOption("2");
    for (const i of [1, 2]) {
      await v
        .getByLabel("Attachment " + i, { exact: true })
        .setInputFiles({
          name: "private-filename.pdf",
          mimeType: "application/pdf",
          buffer: Buffer.from(`%PDF-1.4\nFictional original ${i}\n%%EOF`),
        });
      await v.getByLabel("Title " + i, { exact: true }).fill(`Clinical file ${i}`);
    }
    expect(await v.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
    await review(v);
  } finally {
    await v.close();
  }
  const staged = await api("state");
  expect(staged.documents).toHaveLength(0);
  expect(staged.patient_uploads).toHaveLength(0);
  await register(p, page);
  await record(p, true);
  const state = await api("state");
  expect(state.patient_uploads).toHaveLength(1);
  expect(state.patient_uploads[0].title).toBe("Clinical file 2");
  expect(state.documents).toHaveLength(0);
  expect(JSON.stringify(state)).not.toContain("private-filename");
  await page.locator("#incoming-filter select").selectOption("done");
  await click("Apply filters");
  await click("Open referral");
  await click("Review office files");
  await expect(page.locator("#uf-chart")).toContainText("Referring office");
  await expect(page.locator("#uf-chart")).not.toContainText("Clinical file 1");
  await click("Review for chart");
  const [pdf] = await Promise.all([page.waitForEvent("download"), click("Save PDF for review")]);
  const bytes = await require("node:fs/promises").readFile(await pdf.path());
  expect(bytes.toString()).toBe("%PDF-1.4\nFictional original 2\n%%EOF");
  await modal.getByLabel("Chart title without extension").fill("Office copy");
  await modal.getByLabel(/I verified the patient/).check();
  await modal.getByLabel(/File this original/).check();
  await save("Add to chart");
  await click("Referral #" + state.referrals[0].id);
  await expect(page.locator(".consults")).toContainText("Chart document #");
});
