const { test, expect } = require("./practice.cjs");
const { register, sign, dispatch } = require("./pathology-fixture.cjs");
test("register from a signed surgery and trace two specimens to an outside accession", async ({
  page,
  practice: p,
}) => {
  const ctx = await register(p, page, true);
  const { click, modal, fill, api, shot } = p;
  const chart = page.locator("#content");
  await expect(chart).toContainText("CASE-002");
  await click("Requisition");
  const paper = page.locator("#work-paper");
  await expect(paper).toContainText("Fictional report request");
  await expect(paper).toContainText("Right site");
  await expect(paper).not.toContainText("Fictional operative narrative");
  await click("Close preview");
  await click("Flag issue");
  await sign(p, ctx.at("09:30"), "Private question");
  await expect(p.button("Record dispatch")).toHaveCount(0);
  await click("Resolve issue");
  await sign(p, ctx.at("09:35"), "Resolved outside");
  await dispatch(p, ctx);
  await expect(chart).toContainText("LAB-0043");
  await shot("pathology-track");
  await click("Practice tracker");
  await fill("Find requests", "unknown item");
  await expect(chart).toContainText("No requests match");
  await fill("Find requests", "lab-004");
  await page.locator("#pathology-filter [name=due]").selectOption("overdue");
  await expect(chart).toContainText("LAB-0043");
  await page.setViewportSize({ width: 390, height: 844 });
  await shot("pathology-tracker-phone");
  expect(await page.evaluate(() => document.body.scrollWidth <= innerWidth)).toBeTruthy();
  await click("Print worklist");
  await expect(paper).toContainText("LAB-0043");
  await expect(paper).not.toContainText("Private");
  await click("Close preview");
  await click("Open request");
  await click("Retract receipt");
  await sign(p, ctx.at("10:15"), "Correction to lab number", "Sign change");
  await expect(chart).toContainText("Awaiting receipt");
  await click("Surgical case");
  await expect(chart).toContainText("CASE-002");
  await expect(modal).toBeHidden();
  const state = await api("state");
  expect(state.surgery_cases[0].stage).toBe("signed");
  expect(state.pathology_cases[0].surgery.id).toBe(ctx.report.case_id);
});
test("changing a request while its requisition is open blocks printing the stale copy", async ({
  page,
  practice: p,
}) => {
  const ctx = await register(p, page);
  const { api, click } = p;
  const s = await api("state");
  const c = s.pathology_cases[0];
  await page.evaluate(() => {
    window.print = () => {
      window.wasPrinted = true;
    };
  });
  await click("Requisition");
  await expect(page.locator("#work-paper")).toContainText("CASE-002");
  await api("pathology/update", {
    patient_id: c.patient_id,
    identity: s.pathology_events[0].identity,
    revision: c.revision,
    case_id: c.id,
    order_id: c.order_id,
    action: "issue",
    at: ctx.at("09:41"),
    data: { due_date: c.due_date },
    notes: "A second team member raised a concern",
    request_id: "concurrent-pathology-issue",
    confirm: true,
  });
  await page.locator("#work-paper [data-work=print]").click();
  await expect(page.locator("#work-paper")).toBeHidden();
  await expect(page.locator("#notice")).toContainText("unblocked");
  expect(await page.evaluate(() => window.wasPrinted)).toBeFalsy();
});
