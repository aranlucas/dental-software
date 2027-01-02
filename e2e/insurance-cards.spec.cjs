"use strict";
const { test, expect } = require("./practice.cjs");
async function originals(p, page) {
  const plan = await p.api("insurance_plans", { carrier: "Test payer", plan_name: "Families" });
  await p.api("enrollments", {
    patient_id: 1,
    plan_id: plan.id,
    subscriber_id: "TEST-8765",
    subscriber_name: "Alex Rivera",
    effective_date: "2020-01-01",
  });
  const png = await page.evaluate(() => {
    const canvas = document.createElement("canvas"),
      c = canvas.getContext("2d");
    canvas.width = 600;
    canvas.height = 360;
    c.fillStyle = "#194d55";
    c.fillRect(0, 0, 600, 360);
    c.fillStyle = "#e2f6ea";
    c.font = "bold 20px sans-serif";
    c.fillText("FICTIONAL PLAN", 43, 62);
    c.font = "bold 30px sans-serif";
    c.fillText("Families   /   Test payer", 43, 116);
    c.fillRect(43, 148, 500, 2);
    c.font = "22px sans-serif";
    c.fillText("Alex Rivera", 43, 225);
    c.font = "bold 26px monospace";
    c.fillText("TEST-8765", 43, 282);
    return canvas.toDataURL().split(",")[1];
  });
  const pdf = "%PDF-1.7\nBack of example card only\n%%EOF";
  async function doc(name, content_base64, media_type = "application/pdf", category = "Insurance") {
    return p.api("documents", {
      patient_id: 1,
      name,
      category,
      content_base64,
      media_type,
      note: "Private document details",
    });
  }
  const front = await doc("Card front", png, "image/png");
  const back = await doc("Card back", Buffer.from(pdf).toString("base64"));
  await doc(
    "Treatment history",
    Buffer.from(pdf).toString("base64"),
    "application/pdf",
    "Clinical",
  );
  await p.click("Account");
  await p.click("Insurance cards");
  await expect(page.locator("#ic-work")).toContainText("••••8765");
  await expect(page.locator("#ic-work")).not.toContainText("TEST-8765");
  return { front, back, pdf };
}
async function release(p, page) {
  const { front, back, pdf } = await originals(p, page);
  const m = p.modal;
  await p.click("Release card");
  await m.getByLabel("Front or complete file").selectOption(String(front.id));
  await expect(m.getByLabel("Front or complete file")).not.toContainText("Treatment history");
  await expect(m.locator("#ic-source-front a")).toHaveAttribute(
    "href",
    `/api/documents/${front.id}/file`,
  );
  await m.getByLabel(/I reviewed/).check();
  await m.getByLabel("Back file").selectOption(String(back.id));
  await expect(m.getByLabel(/I reviewed/)).not.toBeChecked();
  await m.getByLabel(/I reviewed/).check();
  await m.getByLabel(/Authorize this/).check();
  await p.shot("ic-authorize");
  await p.save("Authorize billing access");
  await expect(page.locator("#ic-work")).toContainText("Release history");
  await expect(page.locator("#ic-work")).toContainText("Released through");
  return pdf;
}
test("review the original sides, open and rotate just the released image as billing, save the approved PDF and recheck a withdrawal", async ({
  page,
  practice: p,
  practiceURL,
  request,
}) => {
  const pdf = await release(p, page);
  await p.api("staff", {
    username: "cardbilling",
    display_name: "Card Reviewer",
    role: "billing",
    password: "Fictional-card-35791",
  });
  const r = (await p.api("state")).insurance_card_releases[0];
  await p.click("Sign out");
  await p.fill("Username", "cardbilling");
  await p.fill("Password", "Fictional-card-35791");
  await p.click("Sign in");
  await p.click("Account");
  await p.click("Insurance cards");
  await expect(p.button("View card")).toBeVisible();
  await expect(page.locator("#ic-work")).not.toContainText("Release history");
  await expect(p.button("Replace release")).toHaveCount(0);
  await expect(p.button("Withdraw access")).toHaveCount(0);
  await expect(page.locator("#ic-work")).not.toContainText("Private document details");
  await p.click("View card");
  await p.click("Open front image");
  const img = p.modal.locator(".ic-scroll img");
  await expect(img).toBeVisible();
  await p.shot("ic-billing");
  await p.click("Zoom in");
  await expect(p.modal).toContainText("150%");
  await p.click("Rotate");
  await expect(img).toHaveAttribute("style", /rotate\(90deg\)/);
  await p.click("Fit");
  await p.click("Clear image");
  await expect(img).toHaveCount(0);
  const download = page.waitForEvent("download");
  await p.click("Save back PDF");
  const file = await download;
  expect(file.suggestedFilename()).toEqual("enamel-insurance-back.pdf");
  expect(require("node:fs").readFileSync(await file.path(), "utf8")).toEqual(pdf);
  const login = await request.post(practiceURL + "/api/auth/login", {
    data: { username: "admin", password: "Fictional-only-passphrase" },
    headers: { origin: practiceURL },
  });
  expect(login.ok()).toBeTruthy();
  const revoked = await request.post(practiceURL + "/api/insurance-cards/sign", {
    headers: { origin: practiceURL, authorization: "Bearer " + (await login.json()).token },
    data: {
      action: "withdraw",
      scope: r.scope,
      patient_id: 1,
      target_id: r.target_id,
      target_stamp: r.target_stamp,
      previous_id: r.id,
      confirm: true,
      request_id: "test-withdraw-while-reviewing",
      reason: "closed",
    },
  });
  expect(revoked.ok()).toBeTruthy();
  await p.click("Open front image");
  await expect(p.modal.locator("#ic-viewer")).toContainText("unavailable");
  await expect(img).toHaveCount(0);
  await p.click("Done");
  await p.click("Refresh");
  await expect(page.locator("#ic-work")).toContainText("Withdrawn");
  await expect(p.button("View card")).toHaveCount(0);
});
test("inspect a mobile release, discard late responses, confirm withdrawal and check the retained history", async ({
  page,
  practice: p,
}) => {
  await release(p, page);
  await page.setViewportSize({ width: 390, height: 825 });
  await p.click("View card");
  await p.click("Open front image");
  const img = p.modal.locator(".ic-scroll img");
  await expect(img).toBeVisible();
  await expect(p.modal.getByRole("button", { name: "Zoom in" })).toBeVisible();
  await p.shot("ic-phone");
  expect(await p.modal.evaluate((el) => el.scrollWidth <= el.clientWidth + 1)).toBe(true);
  await p.click("Clear image");
  let unblock;
  const blocked = new Promise((r) => (unblock = r));
  await page.route(
    "**/api/insurance-cards/open",
    async (route) => {
      const reply = await route.fetch();
      await blocked;
      await route.fulfill({ response: reply });
    },
    { times: 1 },
  );
  const sent = page.waitForRequest((r) => r.url().endsWith("/insurance-cards/open"));
  await p.click("Open front image");
  await sent;
  await p.click("Done");
  await p.click("View card");
  const reply = page.waitForResponse((r) => r.url().endsWith("/insurance-cards/open"));
  unblock();
  await reply;
  await expect(p.modal.locator("#ic-viewer")).toBeEmpty();
  await p.click("Done");
  await p.click("Withdraw access");
  await p.modal.getByLabel("Reason for withdrawal").selectOption("consent");
  await p.modal.locator("[name=confirm]").check();
  await p.save("Withdraw release");
  await expect(page.locator("#ic-work")).toContainText("Withdrawn · Access withdrawn");
  await expect(p.button("View card")).toHaveCount(0);
  await p.shot("ic-withdrawn");
  await p.click("Chart documents");
  await expect(page.locator("#content")).toContainText("Card front");
});
