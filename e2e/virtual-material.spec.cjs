"use strict";
const { test, expect } = require("./practice.cjs");
const { openVisit } = require("./virtual-room.cjs");
const { createHash } = require("node:crypto");
test("a private chart panel stays with the clinician and the reviewed estimate is withdrawn as soon as the decision changes", async ({
  page,
  practice: p,
  practiceURL,
}) => {
  test.setTimeout(25000);
  const day = await page.evaluate(() => localDate());
  const add = await p.api("procedures", {
    patient_id: 1,
    code: "DEMO-ADD",
    description: "Additional service",
    fee_cents: 4500,
    tooth: "8",
  });
  const line = { procedure_id: 3, phase: 1, fee_cents: 8500 };
  const c = await p.api("care/cases", {
    patient_id: 1,
    name: "Care options <demo>",
    follow_up: day,
    options: [
      { name: "Visit only", notes: "Staff discussion", lines: [line] },
      {
        name: "Two visits",
        notes: "Private review",
        insurance_cents: 4000,
        lines: [line, { procedure_id: add.id, phase: 2, fee_cents: 4500 }],
      },
    ],
  });
  await p.api("care/health", {
    patient_id: 1,
    allergies: "Example allergen",
    medications: "Private medication",
    conditions: "Example condition",
    notes: "Office scheduling note",
    reviewed_on: day,
  });
  await page.evaluate(() => load());
  const { host, guest, visitor, admit, issues } = await openVisit(page, p, practiceURL, true);
  await p.click("Review chart");
  await expect(host.locator(".vc-body")).toContainText("Private medication");
  await expect(host.locator(".vc-body")).toContainText("Additional service");
  await expect(visitor).not.toContainText("Private medication");
  await p.shot("vc-chart");
  await p.click("Hide chart");
  await expect(host.locator(".vc-body")).toBeEmpty();
  await admit();
  await p.click("Preview estimate");
  const preview = host.locator(".vf-plan");
  await expect(preview).toContainText("Care options <demo>");
  await expect(preview).toContainText("$90.00");
  await expect(visitor.locator(".vv-figure")).toBeHidden();
  await expect(p.button("Show to visitor")).toBeDisabled();
  await host.getByLabel(/I checked the proposed/).check();
  await p.click("Show to visitor");
  await p.button("Shared item available", guest).click();
  await expect(p.button("Open estimate", guest)).toBeFocused();
  await p.button("Open estimate", guest).click();
  const shown = visitor.locator(".vf-plan");
  await expect(shown).toContainText("Two visits");
  expect(await shown.innerText()).toEqual(await preview.innerText());
  for (const text of [
    "Staff discussion",
    "Private review",
    "Private medication",
    "Example allergen",
    "1990-04-12",
  ])
    await expect(visitor).not.toContainText(text);
  expect(
    await guest.evaluate(() => document.documentElement.scrollWidth <= innerWidth + 1),
  ).toBeTruthy();
  if (process.env.ENAMEL_EVIDENCE)
    await guest.screenshot({ path: process.env.ENAMEL_EVIDENCE + "/vc-plan.png", fullPage: true });
  await p.api(`care/cases/${c.id}/decision`, {
    patient_id: 1,
    revision: 1,
    status: "accepted",
    option_index: 1,
    signer: "Alex Rivera",
    attest: true,
    note: "Private office log",
  });
  await expect(visitor.locator(".vv-figure")).toBeHidden();
  await expect(shown).toBeEmpty();
  await expect(host.locator(".vf-plan")).toBeEmpty();
  await expect(host.getByRole("log")).toBeVisible();
  await p.click("Preview estimate");
  await expect(host.locator(".vv-error")).toContainText("available presentation");
  await p.click("End visit");
  await expect(visitor).toBeEmpty();
  expect(
    (await p.api("state")).virtual_visit_events.filter((r) => r.event === "withdrawn"),
  ).toHaveLength(1);
  expect(issues).toEqual([]);
  await guest.close();
});
test("a filed session photo is shown from the reviewed original and a concealed preview never reaches the guest", async ({
  page,
  practice: p,
  practiceURL,
}) => {
  test.setTimeout(20000);
  const base = {
    patient_id: 1,
    identity: { name: "Alex Rivera", dob: "1990-04-12" },
    request_id: "virtual-material-clinical-photo-01",
  };
  const pixels = Buffer.alloc(96 * 64 * 3, 168);
  const raw = { width: 96, height: 64, digest: createHash("sha256").update(pixels).digest("hex") };
  await p.api("capture/frame", { ...base, ...raw, pixels: pixels.toString("base64"), slot: 0 });
  const receipt = await p.api("capture/file", {
    ...base,
    provider: "Dr. Morgan",
    service_date: await page.evaluate(() => localDate()),
    title: "Intraoral <sample>",
    columns: 1,
    permission: true,
    confirm: true,
    allow_duplicates: false,
    views: [
      {
        label: "Front",
        frame: {
          kind: "intraoral",
          rotation: 90,
          flip_x: false,
          tooth: "9",
          note: "Private history",
          ...raw,
        },
      },
    ],
  });
  await page.evaluate(() => load());
  const { host, guest, visitor, admit, issues } = await openVisit(page, p, practiceURL);
  await admit();
  await p.click("Preview photo");
  await expect(host.locator(".vf-scroll img")).toBeVisible();
  await p.click("Cancel preview");
  await expect(host.locator(".vf-scroll")).toBeHidden();
  await expect(visitor.locator(".vv-figure")).toBeHidden();
  await p.click("Preview photo");
  await host.getByLabel(/I checked this image/).check();
  await p.click("Show to visitor");
  await p.button("Open photo", guest).click();
  const seen = visitor.locator(".vf-scroll img");
  await expect(seen).toBeVisible();
  const bytes = Buffer.from((await seen.getAttribute("src")).split(",")[1], "base64");
  expect(createHash("sha256").update(bytes).digest("hex")).toBe(receipt.views[0].file_digest);
  await expect(visitor).not.toContainText("Private history");
  await p.click("Stop sharing");
  await expect(seen).not.toHaveAttribute("src", /.+/);
  await p.click("End visit");
  await expect(visitor).toBeEmpty();
  expect(issues).toEqual([]);
  await guest.close();
});
