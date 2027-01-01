"use strict";
const { test, expect } = require("./practice.cjs");
const { summaryFixture } = require("./summary-fixture.cjs");
test("share one reviewed copy, open it in a personal portal and print only the selected information", async ({
  page,
  practice: p,
}) => {
  const { prepare } = await summaryFixture(p, page);
  const copy = await prepare();
  const { click, fill, modal, shot } = p;
  await page.evaluate(() => load());
  await click("Chart");
  await click("Health summary");
  await click("Open summary");
  await click("Share on portal");
  const offer = modal.locator(".hs-offer");
  await expect(offer.getByLabel("Health summary (optional)")).toHaveValue(String(copy.id));
  await expect(offer).toContainText("Fictional dental summary");
  await expect(offer).not.toContainText("Private");
  await offer.getByLabel(/Offer printing/).check();
  await offer.getByLabel(/I verified the patient/).check();
  await offer.getByLabel("Health summary (optional)").selectOption("");
  await expect(offer.locator(".hs-doc")).toHaveCount(0);
  await offer.getByLabel("Health summary (optional)").selectOption(String(copy.id));
  await expect(offer.getByLabel(/Offer printing/)).not.toBeChecked();
  await expect(offer.getByLabel(/I verified the patient/)).not.toBeChecked();
  await offer.getByLabel(/Offer printing/).check();
  await offer.getByLabel(/I verified the patient/).check();
  await click("Issue one-time pass");
  const pass = await page.getByLabel("Patient pass", { exact: true }).inputValue();
  await expect(page.locator("#portal-pass-dialog")).toContainText("Health summary #" + copy.id);
  await click("Sign out & open kiosk");
  await fill("Patient pass", pass);
  await click("Open my portal");
  await expect(page.locator("#app")).toContainText("Your visit summary");
  await expect(page.locator("#app")).not.toContainText("Fictional dental summary");
  await click("Open health summary");
  const dialog = page.locator("#modal");
  await expect(dialog).toContainText("Fictional dental summary");
  await expect(dialog).toContainText("Example handout text.");
  await expect(dialog).not.toContainText(/Private|Jamie|8500|85\.00|messages/);
  await shot("patient-summary");
  await page.emulateMedia({ media: "print" });
  await page.evaluate(() => {
    window.print = () => {
      window.enamelPrintResult = {
        body: document.body.innerText,
        preview: document.getElementById("hs-print-output").innerText,
        hidden: !document.querySelector("#app").offsetWidth,
      };
    };
    document.querySelector('[data-do="summary-print"]').click();
  });
  await page.waitForFunction(() => window.enamelPrintResult);
  const result = await page.evaluate(() => window.enamelPrintResult);
  expect(result.hidden).toBeTruthy();
  expect(result.preview).toContain("Fictional dental summary");
  expect(result.body).not.toMatch(/Messages|Confirm receipt|Upcoming visits|Signed in|Private/);
  await expect(page.locator("#hs-print-output")).toHaveCount(0);
  await page.emulateMedia({ media: "screen" });
  await page.setViewportSize({ width: 375, height: 820 });
  await shot("patient-summary-phone");
  expect(await dialog.evaluate((n) => n.scrollWidth - n.clientWidth)).toBeLessThanOrEqual(1);
  await page.getByLabel(/I received this summary/).check();
  await click("Confirm receipt");
  await expect(page.locator("#app")).toContainText("Receipt confirmed");
  await expect(dialog.locator(".hs-doc")).toHaveCount(0);
  await click("Refresh");
  await click("Open health summary");
  await expect(dialog).toContainText("Done");
  await click("Done");
  await expect(dialog.locator(".hs-doc")).toHaveCount(0);
});
test("recheck clinical sources for each access and stop a stale summary without stopping other portal tasks", async ({
  page,
  practice: p,
  practiceURL,
}) => {
  const { prepare, removeVital } = await summaryFixture(p, page);
  const copy = await prepare();
  const grant = await p.api("portal/issue", {
    patient_id: 1,
    show_balance: false,
    form_ids: [],
    summary: { id: copy.id, source_digest: copy.source_digest, verified: true, allow_print: false },
  });
  await page.goto(practiceURL + "/portal.html");
  await p.fill("Patient pass", grant.pass);
  await p.click("Open my portal");
  await p.click("Open health summary");
  await expect(p.button("Print summary")).toHaveCount(0);
  await removeVital();
  await page.getByLabel(/I received this summary/).check();
  await p.click("Confirm receipt");
  await expect(page.locator("#status")).toContainText("unavailable");
  await expect(page.locator("#modal .hs-doc")).toHaveCount(0);
  await p.click("Refresh");
  await expect(p.button("Open health summary")).toHaveCount(0);
  await expect(p.button("Write message")).toBeVisible();
  expect((await p.api("state")).summary_actions.map((x) => x.action)).toEqual([
    "portal_release",
    "portal_open",
  ]);
});
