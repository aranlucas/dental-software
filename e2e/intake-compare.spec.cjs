"use strict";
const { test, expect } = require("./practice.cjs");
const { returningIntake } = require("./returning-intake.cjs");
async function signed(page, p, phone = false) {
  const f = await returningIntake(page, p);
  const { target } = f;
  const { proposal } = await p.api("patient-forms/prefill-options", {
    patient_id: 1,
    form_id: target.id,
    revision: target.revision,
  });
  const copied = await p.api("patient-forms/prefill", {
    patient_id: 1,
    form_id: target.id,
    revision: target.revision,
    fields: ["contact", "timing", "late"],
    digest: proposal.digest,
    confirm: true,
  });
  const saved = await p.api(
    `patient-forms/${target.id}`,
    {
      revision: copied.revision,
      answers: { contact: "In person", late: false, review: true, initials: "AR2", questions: "" },
    },
    "PUT",
  );
  const final = await p.api(`patient-forms/${target.id}/finalize`, {
    revision: saved.revision,
    signature_method: "typed",
    signer_name: "Fictional signer",
    signer_role: "patient",
    acknowledged: true,
    strokes: [],
  });
  await p.api("answer-maps", {
    version_id: target.template_snapshot.id,
    links: { preferred_name: "initials" },
    confirm: true,
  });
  await page.evaluate(() => load());
  if (phone) {
    await page.setViewportSize({ width: 375, height: 820 });
    await p.click("Menu");
  }
  await p.click("Forms");
  await p.click("Signed intakes");
  return { ...f, final };
}
test("compare two signed intakes, focus on changes and print only visible questions", async ({
  page,
  practice: p,
}) => {
  const { prior, target } = await signed(page, p);
  await p.button("Compare answers").first().click();
  const review = page.locator("#work-paper .ic-review");
  await expect(review).toContainText("4 of 6 questions changed");
  await expect(review).toContainText(`#${prior.id}`);
  await expect(review).toContainText(`#${target.id}`);
  await expect(review).toContainText("Started from prior answer");
  await expect(review).toContainText("Ask <only me>");
  await expect(review).toContainText("Morning");
  await expect(review).toContainText("Not shown");
  await expect(review).toContainText("Left blank");
  await expect(review).not.toContainText("Original Signer");
  await expect(review.locator('[data-change="same"]')).toHaveCount(2);
  await review.getByLabel("Changes only").check();
  await expect(review.locator('[data-change="same"]').first()).toBeHidden();
  await p.shot("intake-compare");
  await page.evaluate(() => {
    window.print = () => {
      window.visible = document.querySelector(".ic-review").innerText;
    };
  });
  await p.click("Print");
  await expect.poll(() => page.evaluate(() => window.visible)).toContain("Showing changes only");
  expect(await page.evaluate(() => window.visible)).not.toContain("Evening calls");
  await p.click("Close preview");
  await p.button("Compare answers").last().click();
  await expect(review).toContainText("first signed intake");
  await expect(review).toContainText("newer signed intake");
  await expect(review).not.toContainText("AR2");
});
test("a late correction on mobile stops a stale comparison going to print", async ({
  page,
  practice: p,
}) => {
  const { correct } = await signed(page, p, true);
  await p.button("Compare answers").first().click();
  const review = page.locator("#work-paper");
  await expect(review).toContainText("Now hidden");
  expect(await review.evaluate((el) => el.scrollWidth - el.clientWidth)).toBeLessThan(2);
  await p.shot("intake-compare-mobile");
  await page.evaluate(() => {
    window.print = () => {
      window.didPrint = true;
    };
  });
  await correct();
  await p.click("Print");
  await expect(review).not.toBeVisible();
  await expect(page.locator("#notice")).toContainText("signed history changed");
  expect(await page.evaluate(() => !!window.didPrint)).toBe(false);
  await p.button("Compare answers").first().click();
  await expect(review).toContainText("correction to the earlier intake");
  await expect(review).not.toContainText("Morning");
});
test("show only linked answers at handoff and reject a change in the prior document", async ({
  page,
  practice: p,
}) => {
  const { correct } = await signed(page, p);
  await p.button("Review answers").first().click();
  await expect(p.modal).toContainText("Previous answer");
  await expect(p.modal).toContainText("AR2");
  await expect(p.modal).toContainText("Changed");
  await expect(p.modal).not.toContainText("Morning");
  await expect(p.modal).not.toContainText("Ask <only me>");
  await p.modal.getByLabel("Send contact answers for review").check();
  await p.modal.getByLabel(/I checked this patient/).check();
  await correct();
  await p.click("Send to intake review");
  await expect(page.locator("#form-error")).toContainText("signed history changed");
  expect((await p.api("state")).contact_intakes).toEqual([]);
});
test("discard a comparison if the staff member switched charts before loading finished", async ({
  page,
  practice: p,
}) => {
  await signed(page, p);
  let resume;
  const paused = new Promise((resolve) => (resume = resolve));
  await page.route(/\/api\/patient-forms\/\d+\/comparison\?/, async (route) => {
    const response = await route.fetch();
    await paused;
    await route.fulfill({ response });
  });
  const sent = page.waitForRequest((r) => r.url().includes("/comparison?"));
  await p.button("Compare answers").first().click();
  await sent;
  await page.locator("#patient-select").selectOption("4");
  const replied = page.waitForResponse((r) => r.url().includes("/comparison?"));
  resume();
  await replied;
  await expect(page.locator("#content")).toContainText("Jamie Chen");
  await expect(page.locator("#work-paper")).not.toBeVisible();
  await expect(page.locator("body")).not.toContainText("Morning\n8–10");
});
