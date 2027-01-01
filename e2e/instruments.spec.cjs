"use strict";
const { test, expect } = require("./practice.cjs");
const { readFile } = require("node:fs/promises");
async function define(p, kind, name, code, extra = async () => {}) {
  await p.click("Add " + kind);
  await p.fill("Name", name);
  await p.fill("Directory code", code);
  await extra();
  await p.fill("Directory note", "Fictional office setup");
  await p.modal.locator("[name=confirm]").check();
  await p.save("Save entry");
}
async function directory(p) {
  await p.click("Supplies");
  await p.click("Instrument setup");
  await define(p, "machine", "West unit", "UNIT-1", () =>
    p.fill("Machine serial", "Fictional 123"),
  );
  await define(p, "cycle type", "Office log", "LOG");
  await define(p, "instrument", "Mirror", "MIR");
  await define(p, "pack type", "Exam kit", "EX", () => p.fill("MIR · Mirror", "2"));
}
async function decision(p, status) {
  await p.click("Record decision");
  await p.modal.locator("[name=status]").selectOption(status);
  await p.fill("Evidence reference", "Demo paper log");
  await p.fill("Decision note", "Fictional review");
  await p.modal.locator("[name=confirm]").check();
  await p.save("Sign decision");
}
test("set up instruments and record, release and hold a labeled load with preserved contents", async ({
  page,
  practice: p,
}) => {
  const { click, modal, fill, save, shot } = p;
  await directory(p);
  await expect(page.locator(".inst")).toContainText("2 × MIR");
  await shot("equipment");
  await click("View loads");
  await click("Record load");
  await fill("Load reference", "L-0701");
  await modal.getByRole("combobox", { name: "Pack type" }).selectOption({ label: "EX · Exam kit" });
  await fill("Number of packs", "2");
  await fill("Label codes · one per pack, one per line", "cx001\ncx002");
  await fill("Staff note", "Local check for a practice record");
  await click("Add pack row");
  await modal
    .getByRole("combobox", { name: "Pack type" })
    .last()
    .selectOption({ label: "EX · Exam kit" });
  await modal.locator("[name=confirm]").check();
  await save("Save pending load");
  await expect(page.locator(".inst")).toContainText("Pending review");
  await expect(page.locator(".inst")).toContainText("CX001");
  await expect(page.locator(".inst")).toContainText("PK-");
  await decision(p, "released");
  await expect(page.locator(".inst")).toContainText("Released");
  await shot("load-record");
  await click("Print record");
  await expect(page.locator("#work-paper")).toContainText("CX002");
  await expect(page.locator("#work-paper")).toContainText("Demo paper log");
  await click("Close preview");
  await decision(p, "held");
  await click("Load register");
  await expect(page.locator(".inst")).toContainText("On hold");
  await fill("Load, pack or operator", "cx002");
  await click("Apply filters");
  const [csv] = await Promise.all([page.waitForEvent("download"), click("Export packs")]);
  const text = await readFile(await csv.path(), "utf8");
  expect(text.trim().split(/\r?\n/)).toHaveLength(4);
  expect(text).toMatch(/CX002.+2 x MIR/);
  expect(text).not.toMatch(/Alex|Jamie|Demo paper log/);
  await click("Equipment");
  await page
    .getByRole("row")
    .filter({ hasText: "MIR · Instrument" })
    .getByRole("button", { name: "Edit" })
    .click();
  await fill("Name", "New mirror");
  await fill("Directory note", "Updated part");
  await modal.locator("[name=confirm]").check();
  await save("Save entry");
  await expect(page.locator(".inst")).toContainText("Review contents");
  await click("View loads");
  await click("Open");
  await expect(page.locator(".inst")).not.toContainText("New mirror");
  await page.setViewportSize({ width: 375, height: 810 });
  await shot("load-phone");
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(375);
});
test("record a device check without packs and reject a stale decision", async ({
  page,
  practice: p,
}) => {
  await p.click("Supplies");
  await p.click("Instrument setup");
  await define(p, "machine", "West device", "A1", () => p.fill("Machine serial", "Fictional 123"));
  await define(p, "cycle type", "Device check", "TEST", () =>
    p.modal.locator("[name=test]").check(),
  );
  await p.click("View loads");
  await p.click("Record load");
  await expect(p.modal.locator("#inst-pack-list")).not.toBeVisible();
  await p.fill("Load reference", "check-02");
  await p.modal.locator("[name=confirm]").check();
  await p.save("Save pending load");
  await expect(page.locator(".inst")).not.toContainText("Individual packs");
  await p.click("Record decision");
  const load = (await p.api("state")).instrument_loads[0];
  await p.api("instruments/decision", {
    load_id: load.id,
    previous_id: null,
    status: "held",
    note: "Concurrent hold",
    reference: "Log",
    confirm: true,
    request_id: "another-reviewer-held",
  });
  await p.modal.locator("[name=status]").selectOption("passed");
  await p.fill("Evidence reference", "Other terminal");
  await p.fill("Decision note", "Review");
  await p.modal.locator("[name=confirm]").check();
  await p.click("Sign decision");
  await expect(page.locator("#form-error")).toContainText("This load changed");
  expect((await p.api("state")).instrument_decisions).toHaveLength(1);
});
