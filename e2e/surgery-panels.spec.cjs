const { test, expect } = require("./practice.cjs");
const { surgeryCase } = require("./surgery-fixture.cjs");
async function publish(p, page) {
  const { click, fill, modal, save } = p;
  await click("Manage");
  await click("Surgical panels");
  await click("New surgical panel");
  await fill("Panel name", "Practice list");
  await fill("Agent name", "Agent A");
  await fill("Formulation or concentration", "Example preparation");
  await fill("Route", "Demonstration");
  await modal.getByLabel("Recorded unit").selectOption("mg");
  await click("Add agent");
  const second = modal.locator("fieldset").nth(1);
  await second.getByLabel("Category").selectOption("gas");
  await second.getByLabel("Agent name").fill("Gas B");
  await second.getByLabel("Route").fill("Example");
  await second.getByLabel("Recorded unit").selectOption("%");
  await second.getByRole("button", { name: "Move up" }).click();
  await expect(modal.locator("fieldset").first().getByLabel("Agent name")).toHaveValue("Gas B");
  await modal.locator("[name=confirm]").check();
  await save("Publish panel");
  await expect(page.locator("#content")).toContainText("Practice list");
}
async function selectItem(p, at) {
  const { click, fill, modal } = p;
  await click("Choose from panel");
  await modal
    .getByRole("row")
    .filter({ hasText: "Agent A" })
    .getByRole("button", { name: "Use details" })
    .click();
  await expect(modal.getByLabel("Recorded unit")).toHaveValue("mg");
  await expect(modal.getByLabel("Recorded unit")).toBeDisabled();
  await expect(modal.getByLabel("Agent as recorded")).toHaveAttribute("readonly", "");
  await expect(modal.getByLabel("Amount or setting")).toBeEmpty();
  await fill("Amount or setting", "0.5");
  await fill("Administered by", "Dr. Example");
  await fill("Administration time", at("09:12"));
  await modal.locator("[name=confirm]").check();
}
test("publish and order identification shortcuts then retire and restore the panel without changing the signed visit", async ({
  practice,
  page,
}) => {
  const { api, click, fill, modal, save, shot } = practice;
  await publish(practice, page);
  await shot("operative-panels");
  const { at } = await surgeryCase(practice, page, { started: true });
  await selectItem(practice, at);
  await save("Sign administration");
  const log = page.locator(".surgery-log");
  await expect(log).toContainText("Practice list · v1");
  await click("Manage");
  await click("Surgical panels");
  await click("Retire");
  await fill("Reason", "List review");
  await modal.locator("[name=confirm]").check();
  await save("Retire");
  await click("Chart");
  await click("Surgery");
  await expect(log).toContainText("Practice list · v1");
  await expect(practice.button("Choose from panel")).toHaveCount(0);
  await click("Manage");
  await click("Surgical panels");
  await click("Restore");
  await fill("Reason", "Reviewed");
  await modal.locator("[name=confirm]").check();
  await save("Restore");
  const history = (await api("state")).surgery_panel_versions;
  expect(history.map((r) => r.active)).toEqual([true, false, true]);
  expect(history[2].rows[0].name).toBe("Gas B");
  for (const v of history) for (const r of v.rows) expect(r).not.toHaveProperty("amount");
});
test("a panel edited while documenting an administration requires review and a fresh selection", async ({
  practice,
  page,
}) => {
  const { api, click } = practice;
  await publish(practice, page);
  const { at } = await surgeryCase(practice, page, { started: true });
  const original = (await api("state")).surgery_panel_versions[0];
  await selectItem(practice, at);
  await api("surgery/panels", {
    action: "publish",
    previous_id: original.id,
    title: "Renamed",
    rows: original.rows,
    reason: "Review",
    request_id: "panel-change-open-form",
    confirm: true,
  });
  await click("Sign administration");
  await expect(page.locator("#form-error")).toContainText("panel changed");
  expect((await api("state")).surgery_events).toHaveLength(2);
});
