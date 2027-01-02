"use strict";
const { test, expect } = require("./practice.cjs");
async function setup(page, p) {
  const day = await page.evaluate(() => localDate());
  await p.api("tooth_findings", {
    patient_id: 1,
    tooth: "8",
    finding: "caries",
    surfaces: "F",
    observed_date: day,
    note: "Fictional illustration",
  });
  const add = (tooth, surfaces, description) =>
    p.api("procedures", {
      patient_id: 1,
      tooth,
      surfaces,
      code: "EX-" + tooth,
      description,
      fee_cents: 3400,
    });
  const first = await add("8", "F", "Example front treatment");
  await add("19", "O", "Lower arch choice");
  await page.evaluate(() => load());
  await p.click("Chart");
  await p.click("3D chart");
  await p.click("Front");
  return first;
}
test("compare isolated care, file the same reviewed pixels and reopen the original or its view without touching treatment", async ({
  page,
  practice: p,
}) => {
  const first = await setup(page, p);
  const rail = page.locator("#mc-rail");
  await p.click("Tooth 8");
  await p.click("Isolate tooth");
  await expect(p.button("Show full arch")).toBeVisible();
  await expect(page.locator("#mp-summary")).toContainText("1 of 1");
  await p.click("Show full arch");
  await page.getByRole("combobox", { name: "Presentation", exact: true }).selectOption("care");
  await page.getByRole("combobox", { name: "Open treatment", exact: true }).selectOption("pick");
  await p.click("Present chart");
  await expect(page.locator("#notice")).toContainText("Choose at least one");
  await page
    .locator("#mp-care")
    .getByLabel(/Example front treatment/)
    .check();
  await p.click("Show roots");
  await expect(page.locator("#mp-scope")).toHaveValue("pick");
  await expect(page.locator("#mp-care").getByLabel(/Example front treatment/)).toBeChecked();
  await p.click("Show roots");
  await p.click("Present chart");
  const handout = page.locator("#work-paper");
  await expect(handout).toBeVisible();
  await expect(handout).toContainText("Example front treatment");
  await expect(handout).not.toContainText("Lower arch choice");
  const canvas = handout.locator("canvas");
  await expect(canvas).toHaveAttribute("width", "1280");
  const sample = (canvas) => canvas.evaluate((c) => c.toDataURL());
  const expected = await sample(canvas);
  await p.shot("ap-compare");
  await p.click("Close preview");
  await p.click("Save to Imaging");
  await expect(p.modal).toBeVisible();
  const proof = p.modal.locator("#mp-proof canvas");
  expect((await sample(proof)) === expected).toBeTruthy();
  await p.modal.getByLabel("Review note").fill("Patient questions reviewed <fictional>");
  await p.modal.locator("[name=confirm]").check();
  await p.shot("ap-review");
  await p.save("File illustration");
  const entry = page.locator(".mp-row");
  await expect(entry).toContainText("Patient questions reviewed <fictional>");
  await p.click("Lower arch");
  await p.click("Use view");
  await expect(p.button("Tooth 8", rail)).toHaveAttribute("aria-pressed", "true");
  await expect(page.locator(".mc-orientation")).toContainText("Both arches");
  await p.click("View original");
  const original = handout.locator("img");
  await expect(original).toBeVisible();
  expect(
    await original.evaluate(async (img) => {
      await img.decode();
      return [img.naturalWidth, img.naturalHeight];
    }),
  ).toEqual([1280, 800]);
  expect(
    await original.evaluate((img, expected) => {
      const c = document.createElement("canvas");
      c.width = img.naturalWidth;
      c.height = img.naturalHeight;
      c.getContext("2d").drawImage(img, 0, 0);
      return c.toDataURL() === expected;
    }, expected),
  ).toBeTruthy();
  await p.click("Close preview");
  const after = await p.api("state");
  expect(after.arch_presentations).toHaveLength(1);
  expect(after.arch_presentations[0].frame.procedure_ids).toEqual([first.id]);
  expect(after.procedures.find((r) => r.id === first.id).status).toBe("planned");
  await p.click("Imaging");
  await expect(page.locator("#content")).toContainText("Chart schematic");
  await p.click("Chart");
  await p.click("3D chart");
  await page.locator("#patient-select").selectOption("4");
  await expect(page.locator(".mp-row")).toHaveCount(0);
});
test("a stale chart during filing stops the capture, then a fresh review can be prepared on a phone", async ({
  page,
  practice: p,
}) => {
  await setup(page, p);
  await p.click("Tooth 8");
  await p.click("Save to Imaging");
  await expect(p.modal).toBeVisible();
  await p.api("tooth-visibility/change", {
    patient_id: 1,
    tooth: "8",
    revision: 0,
    hidden: true,
    reason: "Changed during review",
  });
  await p.modal.getByLabel("Review note").fill("Earlier display");
  await p.modal.locator("[name=confirm]").check();
  await p.click("File illustration");
  await expect(p.modal.locator("#form-error")).toContainText("chart changed");
  expect((await p.api("state")).documents).toHaveLength(0);
  await p.click("Cancel");
  await p.click("Save to Imaging");
  await expect(page.locator("#notice")).toContainText("chart changed");
  await page.evaluate(() => load());
  await page.setViewportSize({ width: 390, height: 844 });
  await p.click("Tooth 19");
  await p.click("Isolate tooth");
  await p.click("Show roots");
  await page.getByRole("combobox", { name: "Presentation", exact: true }).selectOption("movement");
  await p.click("Save to Imaging");
  await expect(p.modal).toBeVisible();
  expect(await p.modal.evaluate((d) => d.scrollWidth <= d.clientWidth + 1)).toBeTruthy();
  await p.click("Enlarge image");
  await expect(p.modal.locator("#mp-proof")).toHaveClass(/mp-large/);
  expect(await p.modal.locator("#mp-proof").evaluate((d) => d.scrollWidth)).toBe(1280);
  await p.click("Fit image");
  await p.shot("ap-phone");
  await p.modal.getByLabel("Review note").fill("Check standard position");
  await p.modal.locator("[name=confirm]").check();
  await p.save("File illustration");
  await expect(page.locator(".mp-row")).toContainText("Check standard position");
  expect((await p.api("state")).arch_presentations[0].frame.isolated).toBe(true);
});
test("select a facial surface directly on the model and stage it in Quick chart", async ({
  page,
  practice: p,
}) => {
  await setup(page, p);
  const canvas = page.locator(".mc-scene canvas");
  const box = await canvas.boundingBox();
  await page.mouse.click(box.x + box.width * 0.47, box.y + box.height * 0.36);
  await p.click("Chart facial surface");
  await expect(p.button("Remove tooth 8")).toContainText("#8 · F");
  await expect(p.button("Facial")).toHaveAttribute("aria-pressed", "true");
  const s = await p.api("state");
  expect(s.tooth_findings).toHaveLength(1);
  expect(s.documents).toHaveLength(0);
});
