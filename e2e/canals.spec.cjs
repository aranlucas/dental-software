const { test, expect } = require("./practice.cjs");
const { endoCase } = require("./endo-fixture.cjs");
async function editTreatment(page, practice) {
  const { modal, click, fill } = practice;
  await click("Record treatment");
  await modal.getByLabel("Treatment type").selectOption("initial");
  await fill("Care at this visit", "Example progress narrative");
  await fill("Plan and next steps", "Review next visit");
}
async function sign(practice) {
  await practice.modal.getByLabel(/I reviewed the chart/).check();
  await practice.save("Sign treatment");
}
test("record two canals, carry only a selected length and print obturation history", async ({
  practice,
  page,
}) => {
  const { modal, click, fill, shot, api } = practice;
  const { last } = await endoCase(practice, page);
  await page.evaluate(() => load());
  await click("Chart");
  await click("Endodontics");
  await editTreatment(page, practice);
  await fill("Service date", last);
  await modal.getByText(/Access, isolation/).click();
  await fill("Isolation", "Example barrier");
  await click("Add new canal");
  await fill("Canal name", "MB1");
  await modal.getByLabel("Canal status").selectOption("measured");
  await fill("Working length (mm)", "20.25");
  await fill("Reference point", "Example cusp");
  await fill("Measurement method", "Device A");
  await fill("Measuring file", "File A");
  await click("Add new canal");
  const other = modal.locator(".canal-editor").nth(1);
  await other.getByLabel("Canal name").fill("DB");
  await other.getByLabel("Canal status").selectOption("located");
  await sign(practice);
  await expect(page.locator(".canal-current")).toContainText("20.25 mm");
  await editTreatment(page, practice);
  await click("Record MB1");
  await expect(modal.getByLabel("Working length (mm)")).toHaveValue("");
  await click("Use prior measurement");
  await expect(modal.getByLabel("Working length (mm)")).toHaveValue("20.25");
  await modal.getByLabel("Canal status").selectOption("filled");
  await fill("Instrument or system", "Fictional instrument");
  await fill("Final size", "Sample size");
  await fill("Obturation material", "Sample material");
  await fill("Obturation length (mm)", "20.1");
  await fill("Sealer", "Example sealer");
  await fill("Obturation technique", "Example technique");
  await modal.locator(".canal-reference").evaluate((e) => e.scrollIntoView());
  await shot("canal-carry");
  await sign(practice);
  const current = page.locator(".canal-current");
  await expect(current).toContainText("DB");
  await expect(current).toContainText("Example sealer");
  await expect(current).toContainText("20.1 mm");
  await current.evaluate((e) => e.scrollIntoView({ block: "center" }));
  await shot("canal-visit");
  expect(
    await current.locator(".table-wrap").evaluate((el) => el.scrollWidth <= el.clientWidth + 1),
  ).toBeTruthy();
  await click("Print case");
  const p = page.locator("#work-paper");
  await expect(p).toContainText("Measurements carried from");
  await expect(p).toContainText("Example barrier");
  await expect(p).toContainText("Example technique");
  await click("Close preview");
  const s = await api("state");
  const [, first, second] = s.endo_events;
  expect(second.treatment.canals[0]).toMatchObject({
    name: "MB1",
    previous_id: first.id,
    carried: true,
    working_length: "20.25",
  });
  expect(second.treatment.canals).toHaveLength(1);
  expect(s.endo_cases[0].canals).toHaveLength(2);
  expect(s.procedures[0].status).toBe("planned");
});
test("record a new value on a phone and make a later source correction visible without silently replacing it", async ({
  practice,
  page,
}) => {
  const { api, modal, fill, click, shot } = practice;
  const { request } = await endoCase(practice, page);
  const source = await api("endo/record", request);
  await page.evaluate(() => load());
  await click("Chart");
  await click("Endodontics");
  await page.setViewportSize({ width: 385, height: 845 });
  await editTreatment(page, practice);
  await click("Record DB");
  await click("Remove from this visit");
  await click("Record MB1");
  await click("Use prior measurement");
  await fill("Working length (mm)", "20.50");
  await expect(modal.locator("[data-measuring]")).toBeEmpty();
  await modal.getByLabel("Canal status").selectOption("prepared");
  await fill("Final size", "Example size");
  expect(await modal.evaluate((e) => e.scrollWidth <= e.clientWidth + 1)).toBeTruthy();
  await sign(practice);
  const s = await api("state");
  expect(s.endo_events[2].treatment.canals[0].carried).toBe(false);
  request.treatment.canals[0].working_length = "21.25";
  await api("endo/record", {
    ...request,
    supersedes_id: source.id,
    revision: 3,
    reason: "Corrected measurement",
    request_id: "endo-canal-correction-2",
  });
  await page.evaluate(() => load());
  const summary = page.locator(".canal-current");
  await expect(summary).toContainText("Earlier records changed for MB1");
  await expect(summary).toContainText("20.50 mm");
  await summary.evaluate((el) => el.scrollIntoView());
  await shot("canal-phone");
  expect(await page.evaluate(() => document.body.scrollWidth <= innerWidth)).toBeTruthy();
  await page.getByText("Signed history", { exact: false }).click();
  await page.locator(".endo-signed").nth(1).getByRole("button", { name: "Correct entry" }).click();
  await expect(modal).toContainText("Original source");
  await expect(modal.getByLabel("Working length (mm)")).toHaveValue("20.50");
  await expect(modal.locator(".canal-reference")).toContainText("21.25 mm");
  await fill("Reason for correction", "Reviewed revised previous entry");
  await modal.getByLabel(/I reviewed the chart/).check();
  await practice.save("Sign correction");
  await expect(summary).not.toContainText("Earlier records changed");
  await expect(summary).toContainText("20.50 mm");
});
