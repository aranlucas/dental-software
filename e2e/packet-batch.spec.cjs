"use strict";
const { test, expect } = require("./practice.cjs");
async function setup(page, p) {
  const tpl = await p.api("form-templates/create", {
    kind: "intake",
    title: "Contact details",
    body: "Fictional paperwork",
    fields: [],
  });
  const config = {
    name: "Welcome",
    frequency: "once",
    template_ids: [tpl.id],
    audience: "all",
    interval: 0,
    on_update: true,
  };
  await p.api("packets/create", config);
  await p.api("packets/create", { ...config, name: "Visit intake", frequency: "visit" });
  await page.evaluate(() => load());
  await p.click("Forms");
  await p.click("Forms due");
  await p.click("Prepare several packets");
  return page.locator("#fp-batch");
}
test("prepare selected patients together after comparing shared requests, without sending passes", async ({
  page,
  practice: p,
}) => {
  const root = await setup(page, p);
  await expect(root.getByRole("checkbox")).toHaveCount(8);
  await expect(p.button("Preview drafts")).toBeDisabled();
  await p.click("Select all");
  await expect(root).toContainText("8 selected");
  await p.click("Clear");
  await expect(root).toContainText("0 selected");
  for (const name of ["Alex Rivera", "Jamie Chen"]) {
    const choices = root.getByRole("checkbox", { name: new RegExp(name) });
    await choices.first().check();
    await choices.last().check();
  }
  await expect(root).toContainText("4 selected");
  await p.click("Preview drafts");
  await expect(root.locator(".fp-review")).toHaveCount(2);
  await expect(root.locator("#fp-check")).not.toContainText("Sam Taylor");
  await expect(root.locator("#fp-check")).toContainText("Welcome · #2");
  await expect(root.locator("#fp-check")).toContainText("Visit intake · #2");
  await expect(root.locator(".rcm-summary")).toContainText("New drafts2");
  await p.shot("packet-batch");
  await p.click("Change selection");
  await expect(root).toContainText("4 selected");
  await root.getByLabel(/Robin Patel.*Welcome/).check();
  await p.click("Preview drafts");
  await expect(root.locator(".fp-review")).toHaveCount(3);
  await root.getByLabel(/I checked every patient/).check();
  await p.save("Create reviewed drafts");
  const state = await p.api("state");
  expect(state.form_preparations).toHaveLength(1);
  expect(state.form_preparations[0]).toMatchObject({ people: 3, packets: 5, forms: 3, shared: 2 });
  expect(state.form_dispatches).toHaveLength(3);
  expect(state.patient_forms.map((f) => f.patient_id)).toEqual([1, 4, 10]);
  expect(state.patient_forms.every((f) => f.status === "draft")).toBe(true);
  await expect(page.locator("#portal-pass-dialog")).not.toBeVisible();
  // Both packets reference the same template for Robin's visit. The one
  // prepared draft is eligible in both, even though we selected only one.
  await expect(p.button("Share ready forms")).toHaveCount(6);
  await expect(page.locator("#content .rcm-summary")).toContainText(
    "Ready to share3Distinct blank drafts",
  );
  const day = await page.evaluate(() => localDate());
  const { rows } = await p.api("packets/due?day=" + day);
  const robin = rows.filter((q) => q.patient_id === 10);
  expect(robin.map((q) => q.lines[0].form_id)).toEqual([
    state.patient_forms[2].id,
    state.patient_forms[2].id,
  ]);
  expect(rows.filter((q) => q.patient_id === 7).every((q) => q.lines[0].status === "due")).toBe(
    true,
  );
});
test("a competing preparation invalidates the whole preview on a phone", async ({
  page,
  practice: p,
}) => {
  const root = await setup(page, p);
  await page.setViewportSize({ width: 390, height: 844 });
  await p.click("Select all");
  await p.click("Preview drafts");
  await expect(root.locator(".fp-review")).toHaveCount(4);
  expect(await root.evaluate((n) => n.scrollWidth <= n.clientWidth + 1)).toBe(true);
  await p.shot("packet-batch-phone");
  const date = await page.evaluate(() => localDate());
  const { rows } = await p.api(`packets/due?day=${date}`);
  await p.api("packets/prepare", { preview: rows.at(-1), request_id: "competing-prep-group-001" });
  await root.getByLabel(/I checked every patient/).check();
  await p.click("Create reviewed drafts");
  await expect(page.locator("#form-error")).toContainText("Refresh forms due");
  const s = await p.api("state");
  expect(s.form_preparations).toHaveLength(0);
  expect(s.patient_forms).toHaveLength(1);
  await page.keyboard.press("Escape");
  await page.setViewportSize({ width: 1280, height: 840 });
  await p.click("Refresh");
  await p.button("Prepare packet").first().click();
  await expect(p.button("Create drafts")).toBeVisible();
});
test("changing or closing the selection during preview never enables the old batch", async ({
  page,
  practice: p,
}) => {
  const root = await setup(page, p);
  let resume;
  const stop = new Promise((r) => {
    resume = r;
  });
  await page.route("**/api/packets/batch-preview", async (route) => {
    const response = await route.fetch();
    await stop;
    await route.fulfill({ response });
  });
  const started = page.waitForRequest("**/api/packets/batch-preview");
  await p.click("Select all");
  await p.click("Preview drafts");
  await started;
  await p.click("Clear");
  const delivered = page.waitForResponse("**/api/packets/batch-preview");
  resume();
  await delivered;
  await expect(root.locator("#fp-check")).toBeHidden();
  await expect(root).toContainText("0 selected");
  await expect(p.button("Create reviewed drafts")).not.toBeVisible();
  await page.keyboard.press("Escape");
  const s = await p.api("state");
  expect(s.patient_forms).toHaveLength(0);
  expect(s.form_dispatches).toHaveLength(0);
});
