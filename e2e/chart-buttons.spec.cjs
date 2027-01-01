const { test, expect } = require("./practice.cjs");
test("update a multi-code favorite from a new catalog revision and use it for mixed chart areas", async ({
  page,
  practice,
}) => {
  const { api, click, fill, modal, save, shot } = practice;
  const initial = {
    code: "X-FIX",
    description: "Demo service",
    active: true,
    time_pattern: "/XXX/",
    reason: "Example case",
  };
  const code = await api("procedure-catalog", initial);
  await page.evaluate(() => load());
  await click("Manage");
  await click("Chart buttons");
  await click("New button");
  await fill("Button name", "Two areas");
  await fill("Category", "Example");
  await page.getByRole("checkbox", { name: "Practice favorite" }).check();
  await click("Add finding");
  await modal.getByRole("combobox", { name: "Finding", exact: true }).selectOption("fracture");
  await click("Save entry");
  const add = async (placement, price) => {
    await click("Add procedure");
    const combo = (name) => modal.getByRole("combobox", { name, exact: true });
    if (placement === "tooth") await combo("Catalog entry").selectOption(String(code.id));
    else {
      await fill("Procedure code", "X-ALL");
      await fill("Description", "Whole mouth example");
    }
    await combo("Where to apply").selectOption(placement);
    await fill("Default fee ($)", price);
    await click("Save entry");
  };
  await add("tooth", "41.50");
  await add("mouth", "10.00");
  await click("Move entry 3 up");
  await shot("button-editor");
  await click("Review button");
  await modal.getByRole("checkbox").check();
  await save("Save button");
  const revised = await api("procedure-catalog", {
    ...initial,
    expected_version_id: code.id,
    description: "Revised service",
  });
  await page.evaluate(() => load());
  await click("Open Quick chart");
  await click("Two areas · Update");
  await expect(page.locator(".cb-issue")).toContainText("Revised service");
  await expect(practice.button("Review button")).toBeDisabled();
  await click("Use current code");
  await click("Review button");
  await fill("Reason for change", "Reviewed current wording");
  await modal.getByRole("checkbox").check();
  await save("Save revision");
  await click("History");
  await expect(page.locator("#work-paper")).toContainText("Demo service");
  await expect(page.locator("#work-paper")).toContainText("Revised service");
  await click("Close preview");
  await click("Open Quick chart");
  await click("Favorites");
  await click("Tooth 5");
  await click("Tooth 6");
  await click("Two areas");
  await expect(page.locator("#quick-chart")).toContainText("5 entries · $93.00");
  await click("Review group");
  await modal.getByRole("checkbox").check();
  await save("Save chart group");
  const state = await api("state");
  expect(state.chart_buttons[0].revision).toBe(2);
  expect(state.chart_buttons[0].lines[2].catalog_version_id).toBe(revised.id);
  const lines = state.chart_sessions[0].entries;
  expect(lines).toHaveLength(5);
  expect(lines[2].finding_id).toBe(lines[0].id);
  expect(lines[4].finding_id).toBe(lines[3].id);
  expect(state.procedures.filter((r) => r.code === "X-ALL")).toHaveLength(1);
  expect(state.ledger).toHaveLength(0);
  await click("Manage buttons");
  await click("Archive");
  await fill("Reason for archiving", "Replaced");
  await modal.getByRole("checkbox").check();
  await save("Archive button");
  await page.getByRole("combobox", { name: "Show", exact: true }).selectOption("archived");
  await click("Restore");
  await click("Review button");
  await fill("Reason for change", "Reviewed for use");
  await modal.getByRole("checkbox").check();
  await save("Restore button");
  await expect(page.locator("#cb-directory")).toContainText("Two areas");
  await page.setViewportSize({ width: 390, height: 844 });
  await shot("button-mobile");
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
});
test("prepare selected catalog services together without saving a patient procedure", async ({
  page,
  practice,
}) => {
  const { click, fill, save, modal, api } = practice;
  for (const code of ["FW-X", "FW-Y"])
    await api("procedure-catalog", {
      code,
      description: "Example " + code,
      category: "Office",
      active: true,
      time_pattern: "XX",
      reason: "Exercise",
    });
  await page.evaluate(() => load());
  await click("Manage");
  await click("Procedure codes");
  await click("Select matches");
  await click("Make chart button");
  await fill("Button name", "Pair");
  await modal.locator('[name="fee_0"]').fill("12.35");
  await modal.locator('[name="fee_1"]').fill("0");
  await modal.getByRole("combobox", { name: "Where to apply", exact: true }).selectOption("mouth");
  await click("Open editor");
  await expect(page.locator(".cb-fees")).toContainText("Whole mouth · $12.35");
  await click("Review button");
  await modal.getByRole("checkbox").check();
  await save("Save button");
  const stored = await api("state");
  expect(stored.chart_buttons[0]).toMatchObject({ category: "Office", favorite: true });
  expect(stored.chart_buttons[0].lines.map((l) => l.fee_cents)).toEqual([1235, 0]);
  expect(stored.procedures).toHaveLength(4);
});
