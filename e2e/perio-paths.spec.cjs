"use strict";
const { test, expect } = require("./practice.cjs");
async function start(p) {
  await p.click("Chart");
  await p.click("Periodontal");
  await p.click("New exam");
  await p.fill("Provider", "Fictional perio");
  await p.modal.getByLabel(/enter gingival margins/).check();
  await p.save("Start chart");
}
async function guide(p, name, from, to) {
  await p.click("Entry path");
  await p.modal.locator('select[name="path"]').selectOption({ label: name });
  await p.fill("Lowest tooth", String(from));
  await p.fill("Highest tooth", String(to));
}
async function accept(p, title = "Start path") {
  await p.button(title, p.modal).click();
  await expect(p.modal).toBeHidden();
}
async function command(p, text) {
  const q = p.modal.getByLabel("Chart command");
  await q.fill(text);
  await q.press("Enter");
}
test("save an ordered personal path, pair readings, revisit gaps and preserve draft readings across navigation", async ({
  page,
  practice: p,
}) => {
  await start(p);
  const bar = page.locator(".pp-bar");
  const active = async (address) =>
    expect(p.button("Tooth " + address)).toHaveAttribute("aria-pressed", "true");
  await p.click("Tooth 2 B Depth");
  await page.keyboard.press("0");
  await guide(p, "Depth and margin", 1, 2);
  await p.modal.locator('[name="mode"]').selectOption("save");
  await p.fill("Path name", "Paired reverse test");
  await p.button("Reverse Upper buccal", p.modal).click();
  await p.modal.getByRole("checkbox", { name: /Include Upper lingual/ }).uncheck();
  await p.modal.locator('select[name="sites"]').selectOption("center");
  await expect(p.modal.locator(".pp-preview")).toContainText("3 steps");
  await expect(p.modal.locator(".pp-preview")).toContainText("#2 B · Margin");
  await p.shot("perio-path-editor");
  await accept(p, "Save and start");
  await active("2 B Margin");
  const saved = (await p.api("state")).my_perio_paths;
  expect(saved.paths).toHaveLength(1);
  expect(saved.paths[0].passes).toEqual(["ub-", "lb+", "ll-"]);
  expect(saved.paths[0]).not.toHaveProperty("from");
  expect(saved.paths[0]).not.toHaveProperty("patient_id");
  expect((await p.api("state")).perio_exams[0].teeth).toHaveLength(0);
  await expect(p.button("Tooth 2 B Margin")).toBeFocused();
  await page.keyboard.press("-");
  await page.keyboard.press("1");
  await active("1 B Depth");
  await page.keyboard.press("ArrowRight");
  await active("1 B Margin");
  await page.keyboard.press("0");
  await expect(bar).toContainText("End of path");
  await expect(bar).toContainText("1 blank");
  await page.keyboard.press("6");
  await expect(p.button("Tooth 1 B Margin")).toHaveText("0");
  await p.click("First blank");
  await active("1 B Depth");
  await page.keyboard.press("4");
  await expect(bar).toContainText("0 blank");
  await expect(p.button("First blank")).toHaveCount(0);
  await p.click("Undo");
  await active("1 B Depth");
  await p.click("Redo");
  await expect(bar).toContainText("0 blank");
  await p.click("Review path");
  await expect(p.modal.locator(".pp-table tbody tr")).toHaveCount(4);
  await expect(p.modal.locator(".pp-table tbody tr").first().locator("td").last()).toHaveText("0");
  await p.modal.locator('[name="target"]').selectOption("1");
  await accept(p, "Go to step");
  await expect(p.button("Tooth 2 B Margin")).toBeFocused();
  await active("2 B Margin");
  await p.click("Save draft");
  await expect(page.locator("#notice")).toContainText("Draft saved");
  await expect(bar).toContainText("Paired reverse test");
  await p.click("Leave path");
  await expect(bar).toHaveCount(0);
  await guide(p, "Mine · Paired reverse test", 1, 2);
  await p.button("Start path", p.modal).click();
  await expect(p.modal.locator("#form-error")).toContainText("All readings");
  await p.modal.getByLabel("Skip recorded readings").uncheck();
  await accept(p);
  await active("2 B Depth");
  await p.click("Leave path");
  await guide(p, "Mine · Paired reverse test", 1, 32);
  await p.modal.locator('[name="mode"]').selectOption("forget");
  await accept(p, "Remove saved path");
  const after = await p.api("state");
  expect(after.my_perio_paths.paths).toHaveLength(0);
  expect(after.perio_exams[0].teeth).toHaveLength(2);
});
test("use a custom path on the phone, stage paired command readings and stop on the final step", async ({
  page,
  practice: p,
}) => {
  await start(p);
  await page.setViewportSize({ width: 390, height: 844 });
  await guide(p, "Depth and margin", 16, 17);
  await p.modal.locator('select[name="sites"]').selectOption("center");
  await p.button("Move Margin up", p.modal).click();
  await p.modal.getByRole("checkbox", { name: /Include Upper lingual/ }).uncheck();
  await p.modal.getByRole("checkbox", { name: /Include Lower lingual/ }).uncheck();
  await expect(p.modal.locator(".pp-preview")).toContainText("4 steps");
  await expect(p.modal.locator(".pp-preview")).toContainText("#16 B · Margin");
  await p.shot("perio-path-phone");
  await accept(p);
  await p.click("Voice & commands");
  await expect(p.modal.locator("#pp-next")).toContainText("#16 B Margin");
  await command(p, "values minus one three two four five");
  await expect(p.modal.locator(".vc-feedback")).toContainText("Rejected");
  await expect(p.modal.locator(".vc-queue tbody tr")).toHaveCount(0);
  await p.click("Dismiss rejected phrase");
  await command(p, "values minus one three two four");
  await expect(p.modal.locator("#pp-next")).toContainText("End of path");
  await p.modal.getByLabel(/checked every proposed/).check();
  await accept(p, "Apply readings to draft");
  await expect(page.locator(".pp-bar")).toContainText("0 blank");
  await expect(p.button("Tooth 17 B Depth")).toHaveText("4");
  await p.click("Undo");
  await expect(page.locator(".pp-bar")).toContainText("4 blank");
  await p.click("Redo");
  await p.click("Back");
  await expect(p.button("Tooth 17 B Depth")).toBeFocused();
  await page.locator(".pp-bar").evaluate((el) => el.scrollIntoView({ block: "start" }));
  await p.shot("perio-guided");
  const cell = page.locator(".pd-cell[aria-pressed=true]");
  expect(
    await cell.evaluate(
      (el) =>
        el.getBoundingClientRect().left >=
        el.closest(".pd-grid-row").firstElementChild.getBoundingClientRect().right,
    ),
  ).toBe(true);
  await expect(p.button("MGJ")).toBeDisabled();
  await expect(p.button("Tooth 18")).toBeDisabled();
  await expect(p.button("Tooth 17 MB Depth")).toBeDisabled();
  await page.locator("#patient-select").selectOption("4");
  await expect(page.locator(".pp-bar")).toHaveCount(0);
  await expect(page.locator("#pd-chart")).toHaveCount(0);
});
test("reject stale personal settings without moving the cursor, saving measurements or replacing the newer path", async ({
  page,
  practice: p,
}) => {
  await start(p);
  await guide(p, "Depths", 5, 6);
  await p.modal.locator('[name="mode"]').selectOption("save");
  const rows = [
    {
      name: "Concurrent update",
      keys: ["probing_depth_mm"],
      passes: ["ub+"],
      sites: "all",
      group: "site",
      skip_filled: false,
      exclude_implants: false,
    },
  ];
  await p.api("perio-exams/paths", {
    last_id: null,
    confirm: true,
    request_id: "fixture-concurrent-perio-path",
    paths: rows,
  });
  await p.button("Save and start", p.modal).click();
  await expect(p.modal.locator("#form-error")).toContainText("paths changed");
  await expect(page.locator(".pp-bar")).toHaveCount(0);
  const state = await p.api("state");
  expect(state.my_perio_paths.paths).toEqual(rows);
  expect(state.perio_exams[0].teeth).toHaveLength(0);
});
