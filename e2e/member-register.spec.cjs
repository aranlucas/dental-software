"use strict";
const { test, expect } = require("./practice.cjs");
const { enroll } = require("./membership.cjs");
test("filter member savings and export the shared billing balance just once", async ({
  page,
  practice,
}) => {
  const { readFile } = require("node:fs/promises"),
    { click, api, shot } = practice;
  await enroll(practice, page, true);
  await api("procedures/3/complete", {});
  await api("procedures/6/complete", {});
  await click("Membership register");
  const totals = page.locator("#mbr-counts");
  await expect(totals).toContainText("$170.00");
  await expect(totals).toContainText("$21.25");
  await expect(page.locator(".mbr-row")).toHaveCount(2);
  const downloaded = page.waitForEvent("download");
  await click("Agreement CSV");
  const file = await downloaded;
  const text = await readFile(await file.path(), "utf8");
  expect(text.trim().split(/\r?\n/)).toHaveLength(2);
  expect(text).toContain("25500");
  expect(text).not.toContain("Jamie");
  await page.locator("#mbr-filter").getByLabel("Member, signer or plan").fill("Jamie");
  await expect(totals).toBeHidden();
  await click("Apply filters");
  await expect(totals).toContainText("$85.00");
  await expect(totals).toContainText("$21.25");
  await expect(page.locator(".mbr-row")).toHaveCount(1);
  await shot("register-filters");
  await click("Print summary");
  const doc = page.locator("#work-paper");
  await expect(doc).toContainText("$105.00");
  await expect(doc).toContainText("$255.00");
  await expect(doc).not.toContainText(/Jamie|Alex/);
  await click("Close preview");
  await click("Reset");
  await expect(page.locator(".mbr-row")).toHaveCount(2);
});
test("stop and resume review, then prepare a new offer at current prices without a second charge", async ({
  page,
  practice,
}) => {
  const { click, api, modal, fill, save, shot } = practice;
  const d = {
    code: "MONTH",
    name: "Monthly review",
    months: 1,
    price_cents: 4500,
    default_bps: 2000,
    site_ids: [],
    groups: [],
    terms: "Fictional monthly term.",
  };
  async function publish(definition, prior = null) {
    return api("memberships/publish", {
      prior_id: prior,
      definition,
      reason: "Practice price review",
      action: "publish",
      confirm: true,
      request_id: `publish-term-price-revision-${prior}`,
    });
  }
  const p = await publish(d),
    today = await page.evaluate(() => localDate());
  const selection = {
    patient_id: 1,
    member_ids: [1],
    billing: "once",
    start: today,
    valid_through: today,
    plan_id: p.id,
  };
  const { digest } = await api("memberships/preview", selection);
  const r = await api("memberships/offer", {
    selection,
    digest,
    request_id: "prepare-a-patient-membership",
    confirm: true,
  });
  const decision = await api("memberships/decision", {
    id: r.id,
    revision: r.revision,
    patient_id: 1,
    choice: "signed",
    signer_name: "Alex Rivera",
    reference: "LOCATION-M",
    request_id: "review-decision-offer-membership",
    confirm: true,
  });
  await api("memberships/activate", {
    id: r.id,
    patient_id: 1,
    revision: 2,
    decision_id: decision.id,
    price_cents: 4500,
    first_due_date: today,
    request_id: "activate-membership-agreement",
    confirm: true,
  });
  await publish({ ...d, price_cents: 5000 }, p.id);
  await page.evaluate(() => load());
  await click("Finance");
  await click("Membership register");
  const card = page.locator(".mbr-row");
  await expect(card).toContainText("Ready to review");
  await click("Stop renewal review");
  await fill("Preference source or reason", "Fictional member request");
  await modal.getByRole("checkbox").check();
  await save("Save preference");
  await expect(card).toContainText("Review stopped");
  await expect(card.getByRole("button", { name: "Prepare renewal" })).toHaveCount(0);
  await click("Resume renewal review");
  await fill("Preference source or reason", "Review requested at visit");
  await modal.getByRole("checkbox").check();
  await save("Save preference");
  await click("Prepare renewal");
  await expect(modal).toContainText("v2 · $50.00");
  await expect(modal.getByLabel("First day of benefits")).toHaveValue(
    await page.evaluate((end) => dayOffset(end, 1), r.snapshot.through),
  );
  await click("Review offer");
  await expect(modal.locator("#mbo-preview")).toContainText("$50.00");
  await modal.getByRole("checkbox").check();
  await save("Save offer");
  await expect(card).toContainText("Offer pending");
  await shot("register-renew");
  await click("Review offer");
  await expect(page.locator("#mbo-page")).toContainText("Renewal of term");
  const state = await api("state");
  expect(state.ledger).toHaveLength(1);
  expect(state.membership_offers).toHaveLength(2);
  expect(state.membership_decisions).toHaveLength(1);
});
