const { test, expect } = require("./practice.cjs");
const { ready, description } = require("./surgery-report-fixture.cjs");
async function edit(p) {
  await p.click("Finalize report");
  for (const [key, value] of Object.entries(description))
    await p.modal.locator(`[name=${key}]`).fill(value);
  await p.click("Preview report");
  const view = p.modal.locator(".operative-report");
  await expect(view).toContainText("Fictional operative narrative");
  await expect(view).toContainText("No linked recovery review.");
  return view;
}
test("preview, sign and lock the timeline before appending dated statements and printing the original", async ({
  page,
  practice: p,
}) => {
  const { modal, click, save, shot, fill, button } = p;
  await ready(p, page);
  const view = await edit(p);
  await shot("operative-report");
  await fill("Operative findings", "Reviewed details");
  await expect(view).toHaveCount(0);
  await click("Preview report");
  await expect(view).toContainText("Reviewed details");
  await modal.locator("[name=gaps]").check();
  await modal.locator("[name=confirm]").check();
  await save("Sign and lock");
  await expect(page.locator(".surgery-stage")).toHaveText("Report signed and locked");
  for (const b of [
    "Log event",
    "Retract",
    "Record administration",
    "Finalize report",
    "Correct disposition",
    "Record measurements",
  ])
    await expect(button(b)).toHaveCount(0);
  await click("Add report addendum");
  await modal.getByLabel("Addendum type").selectOption("clarification");
  await modal.locator("[name=entry_id]").selectOption({ index: 1 });
  await fill("Reason for addendum", "Details received");
  await fill("Addendum", "Fictional later clarification");
  await modal.locator("[name=confirm]").check();
  await save("Sign addendum");
  await expect(page.locator(".operative-signature")).toContainText("Signed addenda · 1");
  await click("View signed report");
  const paper = page.locator("#work-paper");
  for (const word of [
    "Locked by Practice Admin",
    "Fictional later clarification",
    "Reviewed details",
    "Fictional destination",
    "Team time out",
    "Fictional operative narrative",
  ])
    await expect(paper).toContainText(word);
  if (process.env.ENAMEL_EVIDENCE)
    await page.pdf({
      path: require("node:path").join(process.env.ENAMEL_EVIDENCE, "operative-report.pdf"),
      format: "Letter",
      printBackground: true,
    });
  await shot("operative-locked");
  await click("Close preview");
  await click("Print surgical record");
  await expect(paper).toContainText("Fictional later clarification");
});
test("a concurrent change invalidates sign-off without dropping the narrative on a phone", async ({
  practice: p,
  page,
}) => {
  const ctx = await ready(p, page);
  await page.setViewportSize({ width: 390, height: 844 });
  const view = await edit(p);
  await p.shot("phone-operative-report");
  expect(await view.evaluate((el) => el.scrollWidth <= el.clientWidth + 1)).toBeTruthy();
  await ctx.time(3, "note", "09:32");
  await p.modal.locator("[name=gaps]").check();
  await p.modal.locator("[name=confirm]").check();
  await p.click("Sign and lock");
  await expect(page.locator("#form-error")).toContainText("changed");
  await expect(p.modal.locator("[name=procedure]")).toHaveValue(description.procedure);
  expect((await p.api("state")).surgery_cases[0].stage).toBe("procedure");
});
