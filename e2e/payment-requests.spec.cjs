"use strict";
const { test, expect } = require("./practice.cjs");
test("an outside payment report waits for staff verification before posting one receipt", async ({
  page,
  practice,
  practiceURL,
}) => {
  const { api, click, fill, button, modal, save, shot } = practice;
  const charge = await api("ledger", {
    patient_id: 1,
    kind: "charge",
    description: "Internal code",
    amount_cents: 18000,
  });
  await page.evaluate(() => load());
  await click("Finance");
  await click("Payment requests");
  await click("New payment request");
  await modal.getByRole("combobox", { name: "Patient", exact: true }).selectOption("1");
  await fill("Requested amount ($)", "180");
  await click("Review details");
  await expect(modal).toContainText(`Charge #${charge.id} · $180.00`);
  await fill("Requested amount ($)", "125");
  await expect(modal.locator("#pq-proof")).toBeEmpty();
  await click("Review details");
  await modal.getByRole("checkbox").check();
  await save("Create request");
  await click("Open patient portal");
  await click("Create patient pass");
  const request = modal.getByLabel("Payment request (optional)");
  await expect(request).toHaveValue("");
  await request.selectOption({ index: 1 });
  await click("Issue one-time pass");
  const pass = await page.getByLabel("Patient pass", { exact: true }).inputValue();
  await click("Done");
  await click("Finance");
  await click("Payment requests");
  const other = await page.context().newPage();
  const problems = [];
  other.on("pageerror", (e) => problems.push(e.message));
  try {
    await other.setViewportSize({ width: 390, height: 840 });
    await other.goto(practiceURL + "/portal.html");
    await other.getByLabel("Patient pass").fill(pass);
    await button("Open my portal", other).click();
    const request = other.locator("#my-payment-request");
    await expect(request).toContainText("$125.00");
    await expect(other.locator("#app")).not.toContainText(/Internal code|Current balance|180\.00/);
    expect(await request.evaluate((e) => e.scrollWidth <= e.clientWidth + 1)).toBe(true);
    await button("Report outside payment", other).click();
    await expect(other.locator("#modal")).toContainText("does not send any money");
    await other.locator("#modal").getByRole("checkbox").check();
    await button("Send response", other).click();
    await expect(request).toContainText("waiting for the office");
    expect((await api("state")).ledger).toHaveLength(1);
    const queue = page.locator("#pq-page");
    await button("Refresh", queue).click();
    await click("Verify payment");
    await modal.getByLabel("Payment method").selectOption("eft");
    await fill("Outside receipt reference", "RECEIPT-0008");
    await click("Review details");
    await expect(modal.locator("#pq-proof")).toContainText("$55.00");
    await shot("patient-payment-check");
    await modal.getByRole("checkbox").check();
    await save("Confirm match");
    await expect(queue).toContainText("New receipt");
    await click("View receipt");
    await expect(page.locator("#work-paper")).toContainText("$125.00");
    const s = await api("state");
    expect(s.ledger).toHaveLength(2);
    expect(s.ledger[1].amount_cents).toBe(-12500);
    expect(s.allocations[0].charge_id).toBe(charge.id);
    await button("Refresh", other).click();
    await expect(request).toContainText("office matched your payment");
    await expect(other.locator("#app")).not.toContainText("RECEIPT-0008");
    await button("Finish & sign out", other).click();
    await expect(request).toHaveCount(0);
    expect(problems).toEqual([]);
  } finally {
    await other.close();
  }
});
test("prepare a deposit for one future visit and withdraw it without changing the visit", async ({
  page,
  practice,
}) => {
  const { api, click, modal, save, fill, shot } = practice;
  const day = await page.evaluate(() => dayOffset(localDate(), 7));
  const visit = await api("appointments", {
    patient_id: 1,
    provider: "Dr. Morgan",
    operatory: "Room 1",
    reason: "Private reminder",
    start: `${day}T09:00`,
    end: `${day}T09:40`,
  });
  await page.evaluate(() => load());
  await click("Account");
  await click("Payment requests");
  await click("New payment request");
  await modal.getByLabel("Request for").selectOption("deposit");
  await modal.getByLabel("Future appointment").selectOption(String(visit.id));
  await fill("Requested amount ($)", "35.00");
  await click("Review details");
  await modal.getByRole("checkbox").check();
  await save("Create request");
  await page.setViewportSize({ width: 390, height: 840 });
  const queue = page.locator("#pq-page");
  await expect(queue).toContainText("Visit deposit");
  await queue.locator(".payment-request").scrollIntoViewIfNeeded();
  await shot("deposit-request");
  expect(await queue.evaluate((e) => e.scrollWidth <= e.clientWidth + 1)).toBe(true);
  await click("Close request");
  await modal.getByLabel("Reason for closing").selectOption("canceled");
  await modal.getByRole("checkbox").check();
  await save("Close request");
  await expect(queue).toContainText("No requests match");
  const s = await api("state");
  expect(s.ledger).toEqual([]);
  expect(s.appointments.at(-1)).toEqual(visit);
});
