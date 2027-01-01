"use strict";
const { test, expect } = require("./practice.cjs");
async function prepare(practice) {
  const { api } = practice;
  const line = await api("ledger", {
    patient_id: 1,
    kind: "charge",
    amount_cents: 120000,
    description: "Private lab description",
  });
  const { today } = await api("financing/available/1");
  const terms = {
    first: today,
    frequency: "monthly",
    down_cents: 20000,
    rate_bps: 1200,
    grace: 0,
    count: 12,
  };
  const selection = {
    title: "Visit payment terms",
    patient_id: 1,
    charge_ids: [line.id],
    valid_through: today,
    options: [
      { ...terms, label: "Twelve months" },
      { ...terms, label: "Short option", rate_bps: 0, count: 6 },
    ],
  };
  const { digest } = await api("financing/preview", selection);
  return api("financing/offer", {
    selection,
    digest,
    request_id: "fictional-offer-001",
    confirm: true,
  });
}
test("one-use pass collects the exact chosen schedule without releasing the ledger", async ({
  page,
  practice,
}) => {
  const { click, modal, fill, api, shot } = practice;
  const offer = await prepare(practice);
  await page.evaluate(() => load());
  await click("Inbox");
  await click("Patient portal");
  await click("Create patient pass");
  await modal.getByLabel("Payment options (optional)").selectOption(String(offer.id));
  await click("Issue one-time pass");
  const pass = await page.getByLabel("Patient pass", { exact: true }).inputValue();
  await click("Sign out & open kiosk");
  await fill("Patient pass", pass);
  await click("Open my portal");
  await page.setViewportSize({ width: 390, height: 840 });
  const card = page.locator("section.portal-financing");
  await expect(card).toContainText("$1,266.19 total");
  await expect(card).toContainText("Short option");
  await expect(page.locator("#app")).not.toContainText("Private lab description");
  await card.scrollIntoViewIfNeeded();
  await shot("portal-financing");
  expect(await card.evaluate((e) => e.scrollWidth <= e.clientWidth + 1)).toBeTruthy();
  await click("Choose option 1");
  const dialog = page.locator("#modal");
  await dialog.getByText(/Installments · first/).click();
  await expect(dialog.locator("li")).toHaveCount(12);
  await fill("Your full name", "Alex Rivera");
  await dialog.getByRole("checkbox").check();
  await click("Sign selection");
  await expect(card).toContainText("Choice received");
  await expect(card).not.toContainText("Short option");
  await expect(card.getByRole("button")).toHaveCount(1);
  await expect(card).toContainText("$1,266.19");
  await api("state", undefined, "GET", 401);
});
test("record a signed guarantor copy, print the chosen schedule and withdraw before activation", async ({
  page,
  practice,
}) => {
  const { click, modal, fill, save, api } = practice;
  await api("patients/1", { guarantor_id: 4 }, "PUT");
  await prepare(practice);
  await page.evaluate(() => load());
  await click("Account");
  await click("Financing");
  await click("Record signed copy");
  await expect(modal).toContainText("Jamie Chen");
  await modal.getByLabel("Decision on signed copy").selectOption("1");
  const confirm = modal.getByRole("checkbox");
  await confirm.check();
  await modal.getByLabel("Decision on signed copy").selectOption("2");
  await expect(confirm).not.toBeChecked();
  await expect(modal.locator("#fn-evidence")).toContainText("Short option");
  await fill("Name on signature", "Jamie Chen");
  await fill("Signed document reference", "File XYZ 42");
  await confirm.check();
  await save("Record decision");
  await expect(page.locator(".fn-decision")).toContainText("File XYZ 42");
  await click("Print decision");
  const paper = page.locator("#work-paper");
  await expect(paper).not.toContainText("File XYZ 42");
  await expect(paper).not.toContainText("Twelve months");
  await expect(paper).toContainText("Short option");
  await expect(paper).toContainText("Jamie Chen");
  await expect(paper.locator("tbody tr")).toHaveCount(6);
  await click("Close preview");
  await click("Withdraw signed choice");
  await fill("Reason for withdrawal", "Patient requested revision");
  await confirm.check();
  await save("Withdraw offer");
  await expect(page.locator(".fn-history")).toContainText("withdrawn");
  const s = await api("state");
  expect(s.payment_plans).toHaveLength(0);
  expect(s.financing_decisions).toHaveLength(1);
  expect(s.ledger).toHaveLength(1);
});
