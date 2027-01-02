"use strict";
const { test, expect } = require("./practice.cjs");
async function describe(p, title) {
  await p.fill("Note title", title);
  await p.fill("Provider", "Dr. Example");
  await p.fill("Additional provider", "Hygienist Lane");
  await p.fill("Note text", "Fictional observation, no treatment.");
}
async function sign(p) {
  await p.click("Review & sign");
  await p.modal.getByLabel(/Sign as Practice Admin/).check();
  await p.save("Sign and lock");
}
test("create a multi-tooth observation from the primary and permanent chart, amend the draft, sign, print and filter", async ({
  practice: p,
  page,
}) => {
  await p.click("Chart");
  await p.click("Dentition");
  for (const t of ["3", "G"]) await p.click(`Tooth ${t} · Unrecorded`);
  await p.click("Note on selection");
  const numbers = p.modal.locator("#pn-teeth");
  await expect(numbers).toHaveValue("3, G");
  await describe(p, "Record for mixed teeth");
  await p.click("Choose teeth");
  await p.click("Include tooth 52");
  await expect(numbers).toHaveValue("3, G, 52");
  await expect(p.button("Include tooth G")).toHaveAttribute("aria-pressed", "true");
  await p.shot("note-teeth");
  await p.save("Save draft");
  const list = page.locator("#content");
  await expect(list).toContainText("Teeth · 3, G, 52");
  await p.click("Edit draft");
  await numbers.fill("3-5, G, 52");
  await p.save("Save draft");
  await p.click("Review & sign");
  await expect(p.modal).toContainText("3, 4, 5, G, 52");
  await expect(p.modal).toContainText("Hygienist Lane");
  await p.modal.getByLabel(/Sign as Practice Admin/).check();
  await p.save("Sign and lock");
  const s = await p.api("state");
  expect(s.signed_notes[0]).toMatchObject({
    tooth_numbers: ["3", "4", "5", "G", "52"],
    secondary_provider: "Hygienist Lane",
    provider: "Dr. Example",
    procedure_ids: [],
  });
  expect(s.note_drafts[0].events[0].prior.tooth_numbers).toEqual(["3", "G", "52"]);
  expect(s.procedures).toHaveLength(4);
  expect(s.ledger).toEqual([]);
  await p.click("Print note");
  await expect(page.locator("#work-paper")).toContainText("Teeth · 3, 4, 5, G, 52");
  await expect(page.locator("#work-paper")).toContainText("Additional provider · Hygienist Lane");
  await p.click("Close preview");
  await page.getByLabel("Filter by teeth").fill("13");
  await p.click("Filter notes");
  await expect(list).not.toContainText("Record for mixed teeth");
  await page.getByLabel("Filter by teeth").fill("G");
  await page
    .getByRole("combobox", { name: "Treating provider", exact: true })
    .selectOption("Hygienist Lane");
  await p.click("Today’s notes");
  await expect(list).toContainText("Record for mixed teeth");
  await p.click("Chart & history");
  await page.evaluate(() => act("tooth-select:3"));
  await p.click("Notes for 3");
  await expect(list).toContainText("Record for mixed teeth");
  await expect(page.getByLabel("Filter by teeth")).toHaveValue("3");
  await page.locator("#patient-select").selectOption("4");
  await expect(list).not.toContainText("Record for mixed teeth");
  await expect(page.getByLabel("Filter by teeth")).toHaveValue("");
});
test("enter ranges from a phone, retain all fields on invalid links, and use a tooth inspector shortcut", async ({
  page,
  practice: p,
}) => {
  await p.click("Chart");
  await page.evaluate(() => act("tooth-select:8"));
  await p.click("Note on 8");
  await page.setViewportSize({ width: 390, height: 844 });
  await describe(p, "Standalone for tooth eight");
  const field = p.modal.locator("#pn-teeth");
  await expect(field).toHaveValue("8");
  await field.fill("8 53-A");
  await p.click("Save draft");
  await expect(p.modal).toBeVisible();
  await expect(p.modal.locator("#pn-site-result")).toContainText("Check 53-A");
  await expect(p.modal.getByLabel("Note text")).toHaveValue("Fictional observation, no treatment.");
  await field.fill("8, 53, AS-BS");
  await p.click("Choose teeth");
  await p.modal.locator("#pn-tooth-grid").scrollIntoViewIfNeeded();
  await p.shot("note-teeth-phone");
  expect(await p.modal.evaluate((x) => x.scrollWidth <= x.clientWidth + 1)).toBe(true);
  await p.save("Save draft");
  await sign(p);
  await expect(page.locator("#content")).toContainText("Teeth · 8, 53, AS, BS");
  await p.click("New progress note");
  await describe(p, "Another general note");
  await p.save("Save draft");
  await expect(page.locator("#content")).not.toContainText("Another general note");
  await page.getByLabel(/Include general notes/).check();
  await p.click("Filter notes");
  await expect(page.locator("#content")).toContainText("Another general note");
  await p.click("Reset filters");
  await expect(page.getByLabel("Filter by teeth")).toHaveValue("");
});
test("find a note by a linked procedure alone and optionally copy its teeth into a draft", async ({
  page,
  practice: p,
}) => {
  const procedure = await p.api("procedures", {
    patient_id: 1,
    code: "DEMO-SITE",
    description: "Fictional tooth detail",
    fee_cents: 2100,
    tooth: "17",
  });
  await page.evaluate(() => load());
  await p.click("Chart");
  await p.click("Progress notes");
  await p.click("New progress note");
  await describe(p, "Review for linked care");
  await p.click("Use procedure teeth");
  await expect(p.modal.locator("#form-error")).toContainText(
    "Select at least one linked procedure",
  );
  await p.modal.locator("summary").click();
  await p.modal.getByLabel(/DEMO-SITE/).check();
  await p.click("Use procedure teeth");
  await expect(p.modal.locator("#pn-teeth")).toHaveValue("17");
  await p.modal.locator("#pn-teeth").fill("");
  await p.save("Save draft");
  await sign(p);
  const n = (await p.api("state")).signed_notes[0];
  expect(n.tooth_numbers).toEqual([]);
  expect(n.procedure_ids).toEqual([procedure.id]);
  await page.getByLabel("Filter by teeth").fill("7");
  await p.click("Filter notes");
  await expect(page.locator("#content")).not.toContainText("Review for linked care");
  await page.getByLabel("Filter by teeth").fill("17");
  await p.click("Filter notes");
  await expect(page.locator("#content")).toContainText("Review for linked care");
  await expect(page.locator("#content")).toContainText("Tooth 17");
  await p.shot("note-filter");
});
