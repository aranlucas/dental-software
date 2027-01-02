"use strict";
const { test, expect } = require("./practice.cjs");
async function observations(page, p) {
  const today = await page.evaluate(() => localDate());
  for (const [tooth, finding, surfaces] of [
    ["8", "restoration", "F"],
    ["3", "caries", "O"],
    ["31", "missing", ""],
    ["13", "implant", ""],
    ["A", "unerupted", ""],
  ]) {
    await p.api("tooth_findings", {
      patient_id: 1,
      tooth,
      observed_date: today,
      finding,
      surfaces,
      note: "Fictional test",
    });
  }
  await p.api("procedures", {
    patient_id: 1,
    tooth: "3",
    surfaces: "MO",
    code: "DEMO-3",
    description: "Test <b>service</b>",
    fee_cents: 7200,
  });
  await page.evaluate(() => load());
}
test("explore the 3D model, select an exposed surface, filter colors, and open the matching clinical chart", async ({
  page,
  practice: p,
}) => {
  await observations(page, p);
  await p.click("Chart");
  await p.click("Open 3D model");
  const chart = page.locator("#mc-model"),
    canvas = chart.locator("canvas"),
    detail = page.locator("#mc-detail"),
    rail = page.locator("#mc-rail");
  await expect(chart).toContainText("Alex Rivera");
  await expect(rail.getByRole("button")).toHaveCount(32);
  await expect(chart.locator(".mc-legend")).toContainText("Caries");
  await expect(chart.locator(".mc-legend")).toContainText("Planned");
  await p.click("Front");
  const r = await canvas.boundingBox();
  await page.mouse.move(r.x + r.width * 0.47, r.y + r.height * 0.36);
  await expect(chart.locator(".mc-hover")).toContainText("#8 · Facial");
  await page.mouse.down();
  await page.mouse.up();
  await expect(detail).toContainText("Upper right central incisor");
  await expect(detail).toContainText("Facial");
  await expect(detail).toContainText("restoration F");
  await expect(p.button("Tooth 8", rail)).toHaveAttribute("aria-pressed", "true");
  await expect(p.button("Sign out")).toBeInViewport();
  await p.button("Sign out").click({ trial: true });
  await p.shot("am-front");
  await canvas.press("ArrowRight");
  await expect(chart.locator(".mc-orientation")).toContainText("12°");
  await canvas.press("+");
  await expect(chart.locator(".mc-scale")).toContainText("125%");
  await p.click("Fit");
  await p.click("Upper arch");
  await p.click("Tooth 3");
  await expect(detail).toContainText("caries O");
  await expect(detail).toContainText("Test <b>service</b>");
  await expect(detail.locator("b").filter({ hasText: "service" })).toHaveCount(0);
  await p.shot("am-upper");
  await p.button("Findings", chart).click();
  await expect(chart.locator(".mc-legend")).not.toContainText("Caries");
  await expect(detail).toContainText("caries O");
  await p.click("Tooth 31");
  await expect(detail).toContainText("Marked missing");
  await expect(chart.locator(".mc-orientation")).toContainText("Both arches");
  await p.click("Show roots");
  await p.click("Tooth 13");
  await expect(detail).toContainText("Implant site");
  await p.shot("am-roots");
  await p.click("Open tooth");
  await expect(page.locator(".tooth-inspector")).toContainText("Upper left second premolar");
  await p.click("Open 3D model");
  await expect(detail).toContainText("Implant site");
  await p.click("Add to quick chart");
  await expect(p.button("Remove tooth 13")).toBeVisible();
});
test("rotate with a drag, inspect the primary arch on a phone, reset and isolate the view by patient", async ({
  page,
  practice: p,
}) => {
  await observations(page, p);
  await p.click("Chart");
  await p.click("3D chart");
  await page.setViewportSize({ width: 390, height: 844 });
  const canvas = page.locator(".mc-scene canvas"),
    detail = page.locator("#mc-detail");
  await p.click("Primary");
  await expect(page.locator("#mc-rail button")).toHaveCount(20);
  await p.click("Tooth A");
  await expect(detail).toContainText("Unerupted");
  await p.button("Tooth A").press("ArrowDown");
  await expect(p.button("Tooth T")).toBeFocused();
  await p.click("Front");
  await canvas.scrollIntoViewIfNeeded();
  const r = await canvas.boundingBox();
  await page.mouse.move(r.x + r.width * 0.33, r.y + r.height * 0.56);
  await page.mouse.down();
  await page.mouse.move(r.x + r.width * 0.55, r.y + r.height * 0.62, { steps: 4 });
  await page.mouse.up();
  await expect(page.locator(".mc-orientation")).not.toContainText("0° / 0°");
  await expect(detail).toContainText("Unerupted");
  await page.evaluate(() => scrollTo(0, 0));
  await p.shot("am-phone");
  await canvas.scrollIntoViewIfNeeded();
  await p.shot("am-phone-model");
  expect(
    await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth + 1),
  ).toBeTruthy();
  await p.click("Reset view");
  await expect(detail).toContainText("Choose a tooth");
  await p.click("Tooth A");
  await page.setViewportSize({ width: 1280, height: 780 });
  await page.locator("#patient-select").selectOption("4");
  await expect(page.locator("#mc-model")).toContainText("Jamie Chen");
  await expect(detail).toContainText("Choose a tooth");
  await expect(page.locator(".mc-legend")).not.toContainText("Caries");
  await p.click("Sign out");
  await expect(canvas).toHaveCount(0);
});
test("a read-only observer can use FDI on a hidden tooth without changing anatomy or staging care", async ({
  page,
  practice: p,
}) => {
  await p.api("tooth-visibility/change", {
    patient_id: 1,
    tooth: "8",
    hidden: true,
    revision: 0,
    reason: "Fictional view preference.",
  });
  const credentials = { username: "chart-observer", password: "Fictional-chart-observer-password" };
  await p.api("staff", { ...credentials, display_name: "Chart observer", role: "read_only" });
  await p.click("Sign out");
  await p.fill("Username", credentials.username);
  await p.fill("Password", credentials.password);
  await p.click("Sign in");
  await p.click("Chart");
  await p.click("Labels · Universal");
  await p.modal.getByLabel("Display system").selectOption("fdi");
  await p.modal.getByLabel(/I checked the examples/).check();
  await p.click("Apply labels");
  await p.click("3D chart");
  await p.click("FDI 11 · Universal 8");
  const detail = page.locator("#mc-detail");
  await expect(detail).toContainText("FDI 11 (Universal 8)");
  await expect(detail).toContainText("Anatomy hidden");
  await expect(p.button("Add to quick chart")).toHaveCount(0);
  await p.click("History for 8");
  await expect(page.locator("#clinical-history-results")).toBeVisible();
  await p.click("3D chart");
  await p.click("FDI 11 · Universal 8");
  await p.click("Open tooth");
  await expect(page.locator(".tooth-inspector")).toContainText("Upper right central incisor");
  const state = await page.evaluate(() => api("state", undefined, "GET"));
  expect(state.tooth_visibility).toHaveLength(1);
  expect(state.tooth_findings).toHaveLength(0);
});
