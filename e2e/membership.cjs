"use strict";
const { expect } = require("./practice.cjs");
async function prepare({ api, click, modal, save }, page, family = false) {
  await api("memberships/publish", {
    definition: {
      code: "PARK",
      name: "Parkway care",
      months: 12,
      price_cents: 15000,
      family_cents: 10500,
      cap_cents: 25000,
      default_bps: 1500,
      site_ids: [],
      groups: [
        { label: "Check-in", codes: ["DEMO-EXAM", "REVIEW"], limit: 2, discount_bps: 10000 },
      ],
      terms: "Self-pay care only.\nFictional annual agreement.",
    },
    prior_id: null,
    action: "publish",
    reason: "Private setup note",
    confirm: true,
    request_id: "publish-test-membership-a",
  });
  if (family) await api("patients/4", { guarantor_id: 1 }, "PUT");
  await page.evaluate(() => load());
  await click("Finance");
  await click("Membership offers");
  await click("New membership offer");
  await modal.getByRole("combobox", { name: "First member", exact: true }).selectOption("1");
  if (family) await modal.getByRole("checkbox", { name: "Jamie Chen · chart #4" }).check();
  await click("Review offer");
  await expect(modal.locator("#mbo-preview")).toContainText(family ? "$255.00" : "$150.00");
  await modal.getByLabel("Payment timing").selectOption("monthly");
  await expect(modal.locator("#mbo-preview")).toBeEmpty();
  await click("Review offer");
  await expect(modal.locator("#mbo-preview")).toContainText(family ? "$21.25" : "$12.50");
  await modal.getByLabel(/I reviewed the responsible person/).check();
  await save("Save offer");
  await expect(page.locator("#mbo-list")).toContainText("Awaiting decision");
}
module.exports = { prepare };
async function enroll(practice, page, family = false) {
  const { api } = practice;
  await prepare(practice, page, family);
  const r = (await api("state")).membership_offers.at(-1);
  const d = await api("memberships/decision", {
    patient_id: r.patient_id,
    id: r.id,
    revision: r.revision,
    choice: "signed",
    signer_name: "Alex Rivera",
    reference: "TEST-SIGNATURE",
    confirm: true,
    request_id: "saved-decision-member-test",
  });
  const bill = await api("memberships/activate", {
    patient_id: r.patient_id,
    id: r.id,
    revision: r.revision + 1,
    decision_id: d.id,
    price_cents: r.snapshot.household.price_cents,
    first_due_date: r.snapshot.start,
    confirm: true,
    request_id: "activate-member-test",
  });
  await page.evaluate(() => load());
  return bill;
}
module.exports.enroll = enroll;
