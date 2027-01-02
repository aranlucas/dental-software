const { test, expect } = require("./practice.cjs");
const approve = async (p, label = "Sign callback") => {
  await p.modal.locator("[name=confirm]").check();
  await p.save(label);
};
async function show(page, p, view) {
  await page.locator("#callback-filter [name=view]").selectOption(view);
  await p.click("Apply filters");
}
test("flag a visit in Chair view, record a prior-day call and keep signed clinical notes off the worklist print", async ({
  page,
  practice: p,
}) => {
  const { click, api, modal, fill, shot } = p;
  const a = (await api("state")).appointments[0];
  await click("Chair view");
  await page.locator('[data-work="chair-open:2"]').click();
  await click("Flag callback");
  await fill("Reason or outcome", "Check on patient");
  await approve(p);
  const day = await page.evaluate((date) => dayOffset(date, -1), a.start.slice(0, 10));
  await api("appointments/2/edit", {
    expected_appointment: a,
    start: day + "T09:00",
    end: day + "T09:45",
  });
  await page.evaluate(() => load());
  await click("Inbox");
  await click("Visit callbacks");
  await show(page, p, "changed");
  await expect(page.locator(".callback-board")).toContainText("Visit changed");
  await click("Record contact");
  await modal.getByRole("combobox", { name: "Callback action" }).selectOption("reached");
  await fill("Contact time", day + "T14:05");
  await modal.getByRole("combobox", { name: "Channel" }).selectOption("phone");
  await modal.locator("[name=verified]").check();
  await modal.locator("[name=resolved]").check();
  await fill("Reason or outcome", "Confidential review of patient request");
  await shot("visit-callback-dialog");
  await approve(p);
  await show(page, p, "closed");
  const board = page.locator(".callback-board");
  await board.locator("summary").click();
  await expect(board).toContainText("Confidential review");
  await click("Print worklist");
  const print = page.locator("#work-paper");
  await expect(print).toContainText("Alex Rivera");
  await expect(print).not.toContainText("Confidential review");
  await click("Close preview");
  await click("Add note");
  await fill("Additional note or correction", "Later correction");
  await approve(p);
  const s = await api("state");
  expect(s.visit_callbacks.map((r) => r.action)).toEqual(["flag", "reached", "addendum"]);
  expect(s.visit_callbacks.at(-1).closed).toBe(true);
});
test("publish a visit type rule, include a missed visit and record a reviewed batch removal", async ({
  page,
  practice: p,
}) => {
  const { click, fill, api, shot } = p;
  const type = await api("office/types", {
    name: "Example assessment",
    active: true,
    reason: "Review",
    minutes: 30,
    color: "teal",
    priority: "normal",
    provider: "",
    room: "",
  });
  const s = await api("state");
  for (const a of s.appointments.slice(0, 2))
    await api(`appointments/${a.id}/edit`, {
      expected_appointment: a,
      visit_type_id: type.id,
      ...(a.id === 2 ? { status: "broken" } : {}),
    });
  await page.evaluate(() => load());
  await click("Manage");
  await click("Callback rules");
  await click("Set rule");
  await fill("Callback instruction", "Document follow-up");
  await approve(p, "Publish rule");
  await click("Open callbacks");
  await show(page, p, "missed");
  await expect(page.locator(".callback-board")).toContainText("Alex Rivera");
  await show(page, p, "open");
  await click("Select shown");
  await expect(page.locator("#callback-selection")).toHaveText("2 selected");
  await shot("visit-callback-batch");
  await click("Remove from list");
  await fill("Shared explanation", "Reviewed on separate register");
  await approve(p, "Confirm changes");
  await show(page, p, "closed");
  const rows = (await api("state")).visit_callbacks;
  expect(rows.map((r) => r.appointment_id).sort()).toEqual([2, 5]);
  expect(rows.every((r) => r.closed && r.action === "dismiss")).toBeTruthy();
});
