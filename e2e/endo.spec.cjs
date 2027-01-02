const { test, expect } = require("./practice.cjs");
async function initial({ click, modal, fill }) {
  await click("Chart");
  await click("Endodontics");
  await click("Start assessment");
  await modal.getByLabel("Case tooth").selectOption("14");
  await fill("Provider", "Dr. Morgan");
  await modal.getByLabel("Case stage").selectOption("planned");
  await fill("Chief complaint", "Fictional sensitivity");
  await fill("Reported pain (0–10)", "0");
  await fill("Pulpal assessment", "Example impression");
  await fill("Apical assessment", "Example assessment");
  await fill("Plan and next steps", "Discuss observations");
}
test("compare target and adjacent teeth, follow the evidence links and correct a signed assessment", async ({
  page,
  practice,
}) => {
  const { click, modal, fill, api, shot, save } = practice;
  await initial(practice);
  await click("Add comparison tooth");
  await modal.getByLabel("Comparison tooth 1").selectOption("15");
  await fill("Target cold", "Lingering");
  await fill("Target electric pulp test", "20");
  await fill("Comparison 1 cold", "Short response");
  await fill("Target bite", "<example> finding");
  await click("Add comparison tooth");
  await click("Remove comparison 2");
  await modal.locator("#endo-columns").evaluate((el) => el.scrollIntoView({ block: "center" }));
  await shot("endo-matrix");
  await modal.getByText("Link care and imaging").click();
  await modal.getByLabel("Same-day visit").selectOption("2");
  await modal.getByRole("combobox", { name: "Procedure", exact: true }).selectOption("3");
  await modal.getByLabel(/I reviewed the chart/).check();
  await save("Sign assessment");
  const card = page.locator(".endo-case");
  await expect(card).toContainText("Discuss observations");
  await card.getByText(/Signed history/).click();
  await expect(card).toContainText("<example> finding");
  await expect(card).toContainText("DEMO-EXAM");
  await expect(card).toContainText("Pain · 0/10");
  await expect(card.getByRole("row", { name: "Cold Lingering Short response" })).toBeVisible();
  await click("Correct entry");
  await expect(modal.getByLabel("Target electric pulp test")).toHaveValue("20");
  await expect(modal.getByLabel("Comparison 1 cold")).toHaveValue("Short response");
  await fill("Target electric pulp test", "21");
  await fill("Reason for correction", "Transposed reading");
  await modal.getByLabel(/I reviewed the chart/).check();
  await save("Sign correction");
  await card.getByText(/Signed history/).click();
  await expect(card).toContainText("Replaced by #");
  await expect(card.locator(".endo-signed[open]")).toContainText("21");
  await card.locator(".endo-brief").evaluate((el) => el.scrollIntoView());
  await shot("endo-case");
  await click("Print case");
  const print = page.locator("#work-paper");
  await expect(print).toContainText("Transposed reading");
  await expect(print).toContainText("Replaced by #");
  await expect(print).not.toContainText("$85");
  await click("Close preview");
  const st = await api("state");
  expect(st.endo_events).toHaveLength(2);
  expect(st.endo_events[0].assessment.tests[0].electric).toBe("20");
  expect(st.endo_events[1].assessment.tests[0].electric).toBe("21");
  const h = await api("patients/1/clinical-history/print?kind=endo_events&q=transposed");
  expect(h.total).toBe(1);
  await page.locator("#patient-select").selectOption("4");
  await expect(page.locator("#content")).not.toContainText("Fictional sensitivity");
  await expect(page.locator("#content")).toContainText("No endodontic case");
});
test("use a phone to record an exam with no testing, void it and relaunch from the tooth chart", async ({
  page,
  practice,
}) => {
  const { click, fill, modal, save, shot } = practice;
  await page.setViewportSize({ width: 385, height: 830 });
  await click("Menu");
  await initial(practice);
  await modal.getByLabel("Tests omitted").check();
  await fill("Reason for omitting tests", "Patient declined testing");
  await expect(modal.locator(".endo-test").first()).toBeHidden();
  await expect(modal.evaluate((e) => e.scrollWidth <= e.clientWidth + 1)).resolves.toBeTruthy();
  await modal.getByLabel(/I reviewed the chart/).check();
  await save("Sign assessment");
  await page.getByText(/Signed history/).click();
  await expect(page.locator(".endo-case")).toContainText("Patient declined testing");
  await page.locator(".endo-case").evaluate((e) => e.scrollIntoView());
  await shot("endo-mobile");
  expect(await page.evaluate(() => document.body.scrollWidth <= innerWidth)).toBeTruthy();
  await click("Void entry");
  await fill("Reason for voiding", "Incorrect tooth chosen");
  await modal.getByLabel(/I reviewed the case/).check();
  await save("Sign void");
  await expect(page.locator(".endo-case")).toContainText("Voided");
  await click("Chart & history");
  await page.locator('[data-chart-tooth="14"]').first().press("Enter");
  await click("Assess tooth #14");
  await expect(modal.getByLabel("Case tooth")).toHaveValue("14");
});
test("retain the clinician’s draft when another user updates this tooth", async ({
  practice,
  page,
}) => {
  const { api, save, modal, click, fill } = practice;
  await initial(practice);
  await fill("Target heat", "Example");
  await modal.getByLabel(/I reviewed the chart/).check();
  await save("Sign assessment");
  const state = await api("state"),
    c = state.endo_cases[0];
  await click("New assessment");
  await fill("Target cold", "Initial result");
  await fill("Chief complaint", "Unsent example");
  await fill("Pulpal assessment", "New impression");
  await fill("Apical assessment", "New assessment");
  await fill("Plan and next steps", "Review");
  await modal.getByLabel(/I reviewed the chart/).check();
  await api("endo/record", {
    patient_id: 1,
    case_id: c.id,
    revision: c.revision,
    action: "assessment",
    tooth: c.tooth,
    service_date: c.service_date,
    stage: "monitor",
    provider: c.provider,
    plan: "Outside update",
    series_ids: [],
    assessment: state.endo_events[0].assessment,
    request_id: "parallel-exam-attempt",
    confirm: true,
  });
  await click("Sign assessment");
  await expect(page.locator("#form-error")).not.toBeEmpty();
  await expect(modal.getByLabel("Chief complaint")).toHaveValue("Unsent example");
  expect((await api("state")).endo_events).toHaveLength(2);
});
