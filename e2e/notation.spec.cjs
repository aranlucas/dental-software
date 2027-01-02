"use strict";
const { test, expect } = require("./practice.cjs");
async function set(p, was, to, save = false) {
  await p.click("Labels · " + was);
  await p.modal.getByLabel("Display system").selectOption(to);
  if (save) await p.modal.getByLabel("Remember this choice").selectOption("staff");
  await p.modal.getByLabel(/I checked the examples/).check();
  if (save) await p.save("Apply labels");
  else {
    await p.click("Apply labels");
    await expect(p.modal).toBeHidden();
  }
}
test("use FDI on the live chart, verify the source explicitly and keep the original Universal finding in Quick chart", async ({
  page,
  practice: p,
}) => {
  await p.click("Chart");
  const label = (id) => page.locator(`[data-chart-tooth="${id}"] .tooth-label text`);
  await expect(label("8")).toHaveText("8");
  await set(p, "Universal", "fdi", true);
  await expect(label("8")).toHaveText("11");
  await expect(label("11")).toHaveText("23");
  await p.click("Look up tooth");
  const m = p.modal;
  await m.getByLabel("Tooth code").fill("51");
  await expect(m.locator("#nt-result")).toContainText("Upper right primary central incisor");
  await expect(m.locator("#nt-result")).toContainText("URA");
  await m.locator("[name=confirm]").check();
  await m.getByLabel("Numbering used by the source").selectOption("universal");
  await expect(m.getByLabel("Tooth code")).toHaveValue("");
  await expect(m.locator("[name=confirm]")).not.toBeChecked();
  await m.getByLabel("Tooth code").fill("51");
  await expect(m.locator("#nt-result")).toContainText("Supernumerary 51");
  await m.getByLabel("Numbering used by the source").selectOption("fdi");
  await m.getByLabel("Tooth code").fill("59");
  await expect(m.locator("[name=confirm]")).toBeDisabled();
  await m.getByLabel("Tooth code").fill("51");
  await m.locator("[name=confirm]").check();
  await p.shot("nt-lookup");
  await p.click("Show on chart");
  await expect(page.locator('[data-chart-tooth="E"]')).toHaveAttribute("aria-pressed", "true");
  await expect(label("E")).toHaveText("51");
  await expect(page.locator(".nt-current")).toContainText("Universal");
  await expect(page.locator("[data-chart-tooth]")).toHaveCount(52);
  await p.click("Tooth rows");
  await expect(label("E")).toHaveText("51");
  await expect(page.locator(".chart-guides .side-hint")).toContainText("FDI");
  await expect(page.locator(".inspector-succession")).toContainText("FDI 11 · Universal 8");
  await page.locator("#chart-workspace").scrollIntoViewIfNeeded();
  await p.shot("nt-mixed");
  await p.click("Quick chart");
  await p.click("FDI 11 · Universal 8");
  await p.click("Add finding");
  await p.modal.getByLabel("Finding").selectOption("fracture");
  await p.modal.getByLabel("Observation note").fill("Test on an upper incisor");
  await p.click("Add to draft");
  await p.click("Review group");
  await expect(p.modal).toContainText("FDI 11 (Universal 8)");
  await p.modal.locator("[name=confirm]").check();
  await p.save("Save chart group");
  const state = await p.api("state");
  expect(state.tooth_findings[0].tooth).toBe("8");
  expect(state.my_tooth_numbering.system).toBe("fdi");
  expect(state.ledger).toHaveLength(0);
  await p.click("Periodontal");
  await p.click("New exam");
  await p.fill("Provider", "Dr. Example");
  await p.modal.getByLabel(/enter gingival margins/).check();
  await p.save("Start chart");
  await p.click("Tooth 8 · FDI 11");
  await expect(page.locator(".pd-read").first()).toContainText("Tooth 8 · FDI 11");
  await expect(p.button("Tooth 8 DB Depth")).toHaveCount(1);
  expect(
    await page
      .locator(".pd-nav:has(.nt-ref)")
      .first()
      .evaluate((el) => getComputedStyle(el).flexDirection),
  ).toBe("column");
  await p.shot("nt-perio");
});
test("staff display choices survive a sign-in, temporary labels end on logout, and the key remains usable on a phone", async ({
  page,
  practice: p,
}) => {
  await p.click("Chart");
  await set(p, "Universal", "palmer", true);
  const labels = page.locator(".tooth-label text");
  await expect(labels.first()).toHaveText("UR8");
  await page.setViewportSize({ width: 390, height: 844 });
  await p.click("Primary");
  await expect(labels.first()).toHaveText("URE");
  await set(p, "Palmer", "haderup");
  await expect(labels.first()).toHaveText("05+");
  await p.click("Numbering key");
  const key = page.locator("#work-paper");
  await expect(key.locator("tbody tr")).toHaveCount(52);
  await expect(key).toContainText("−05");
  expect(
    await key
      .locator(".nt-key .table-wrap")
      .first()
      .evaluate((el) => el.scrollWidth <= el.clientWidth + 1),
  ).toBe(true);
  expect(
    await key
      .locator("tbody td")
      .first()
      .evaluate((el) => el.clientWidth),
  ).toBeGreaterThan(250);
  await p.shot("nt-key-phone");
  await p.click("Close preview");
  await page.setViewportSize({ width: 1280, height: 780 });
  await p.click("Sign out");
  await p.fill("Username", "admin");
  await p.fill("Password", "Fictional-only-passphrase");
  await p.click("Sign in");
  await p.click("Chart");
  await expect(labels.first()).toHaveText("UR8");
  await p.click("Labels · Palmer");
  await p.modal.getByLabel("Display system").selectOption("fdi");
  await p.modal.getByLabel("Remember this choice").selectOption("staff");
  await p.modal.locator("[name=confirm]").check();
  await page.evaluate(() =>
    api("tooth-numbering", {
      system: "haderup",
      last_id: state.my_tooth_numbering.id,
      confirm: true,
      request_id: "another-window-changed-the-labels",
    }),
  );
  await p.click("Apply labels");
  await expect(p.modal.locator("#form-error")).toContainText("another window");
});
