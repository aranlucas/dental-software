"use strict";
const { test, expect } = require("./practice.cjs");
const { readFile } = require("node:fs/promises");
const { store, dicom } = require("./dicom-fixture.cjs");
async function study(page, { api, click }) {
  const r = await store(api, {}, "First");
  const view = await api("dicom/view", {
    patient_id: 1,
    instance_id: r.id,
    file_sha256: r.image.file_sha256,
    center: 1024,
    width: 1500,
    label: "Low range",
    invert: false,
    confirm: true,
    request_id: "image-view-first-range",
  });
  const second = await store(api, { uid: 12, shade: 64 }, "Second");
  const third = await store(api, { uid: 13, series: 2, shade: 100 }, "Third");
  await page.evaluate(() => load());
  await click("Imaging");
  await click("DICOM studies");
  return { first: r, second, third, view };
}
test("arrange selected series and windows, then swap any positions and sign the reviewed layout", async ({
  page,
  practice,
}) => {
  const { api, click, fill, save, modal, button, shot } = practice;
  const { first, second, third, view } = await study(page, practice);
  await click("Arrange study");
  const groups = modal.locator("[data-study-group]");
  await expect(groups).toHaveCount(2);
  await button("Clear series", groups.last()).click();
  await expect(modal.locator("#is-count")).toContainText("2 of 3");
  await modal.locator("[data-is-display]").first().selectOption(String(view.display_id));
  await expect(modal.locator(".is-item img").first()).toHaveAttribute(
    "data-enamel-image",
    String(view.display_id),
  );
  await button("Select series", groups.last()).click();
  await modal.locator(".is-mount").selectOption({ label: "Two views · 2 positions" });
  await click("Review arrangement");
  await expect(modal.locator("#form-error")).toContainText("enough positions");
  await modal.locator(".is-mount").selectOption({ label: "Four bitewings · 4 positions" });
  await shot("dicom-arrange");
  await click("Review arrangement");
  const slots = modal.locator(".im-slot");
  await expect(slots).toHaveCount(4);
  await expect(slots.first().locator("select")).toHaveValue(String(view.display_id));
  await button("Rotate", slots.first()).click();
  await modal.getByLabel(/I reviewed the displayed/).check();
  await click("Pick up · Right posterior");
  await click("Place here · Left posterior");
  await expect(modal.getByLabel(/I reviewed the displayed/)).not.toBeChecked();
  await expect(slots.last()).toContainText("90°");

  await slots.nth(1).locator(".im-scene").dragTo(slots.nth(2).locator(".im-scene"));
  await expect(slots.nth(2).locator("select")).toHaveValue(String(second.display_id));
  await shot("dicom-mount");
  await fill("Provider", "Demo Dentist");
  await fill("Findings and report", "Synthetic grayscale views.");
  await fill("Explanation for unfilled positions", "Three views in this example.");
  await modal.getByLabel(/I reviewed the displayed/).check();
  await save("Sign and lock");
  const [s] = (await api("state")).image_series;
  expect(s.slots.map((slot) => slot.document_id)).toEqual([
    null,
    third.display_id,
    second.display_id,
    view.display_id,
  ]);
  expect(s.slots.at(-1)).toMatchObject({ rotation: 90, label: "Left posterior" });
  await click("Copy image files");
  await expect(page.locator("[data-copy-file]:checked")).toHaveCount(3);
  await expect(page.locator(`[data-copy-file="${first.original_id}"]`)).not.toBeChecked();
  await expect(page.locator("[data-copy-kind]:checked")).toHaveCount(0);
});
test("review only selected study displays and separately authorized originals before releasing a ZIP", async ({
  page,
  practice,
}) => {
  const { click, api, modal, save, fill } = practice;
  const { first, second } = await study(page, practice);
  await click("Copy study files");
  await expect(modal.locator("[data-is-raw]:checked")).toHaveCount(0);
  await modal.locator("[data-is-raw]").nth(1).check();
  await click("Clear all");
  await expect(modal.locator("[data-is-raw]:checked")).toHaveCount(0);
  await modal.locator("[data-is-take]").first().check();
  await modal.locator("[data-is-raw]").first().check();
  await click("Review selected files");
  await expect(page.locator("[data-copy-file]:checked")).toHaveCount(2);
  await expect(page.locator(`[data-copy-file="${first.display_id}"]`)).toBeChecked();
  await expect(page.locator(`[data-copy-file="${first.original_id}"]`)).toBeChecked();
  await expect(page.locator(`[data-copy-file="${second.display_id}"]`)).not.toBeChecked();
  await fill("Intended recipient", "Fictional Office");
  await fill("Reason for copy", "Selected study review");
  await click("Preview selected records");
  await expect(page.locator("#copy-review")).toContainText("Original files · 2");
  await click("Review approval");
  await modal.getByRole("checkbox").check();
  await save("Approve copy");
  const wait = page.waitForEvent("download");
  await click("Download ZIP");
  const zip = await readFile(await (await wait).path());
  expect(zip.includes(dicom())).toBe(true);
  expect(zip.includes(dicom({ uid: 12, shade: 64 }))).toBe(false);
  expect(zip.includes(Buffer.from(".dcm"))).toBe(true);
  expect(zip.includes(Buffer.from("Third"))).toBe(false);
  const [receipt] = (await api("state")).patient_copies;
  expect(receipt.sections).toEqual(["originals"]);
});
