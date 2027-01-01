"use strict";
const { test, expect } = require("./practice.cjs");
test("review a previous restoration, mark it on the tooth, and replace it without a charge", async ({
  page,
  practice,
}) => {
  const { api, click, fill, modal, save, shot } = practice;
  await click("Chart");
  await click("Prior care");
  await click("Record prior care");
  await fill("Date of care", "2020-06-11");
  await fill("Source office or informant", "Example <dental> office");
  await fill("Description", "Old restoration");
  await fill("Universal tooth", "14");
  await fill("Original procedure code", "DEMO-OUTSIDE");
  await fill("Reported surfaces", "MO");
  await fill("Historical text", "From prior chart\nSecond line");
  await modal.getByRole("checkbox").check();
  await save("Save prior record");
  const marks = page.locator('[data-chart-tooth="14"] [data-procedure-layer="existing"]');
  await click("Chart");
  await expect(marks).toHaveCount(0);
  await click("Prior care");
  await click("Review record");
  await expect(modal).toContainText("Example <dental> office");
  await modal.getByLabel("Display as existing work on tooth 14").check();
  await fill("Review note", "Reviewed source and image");
  await modal.getByLabel(/I checked the source/).check();
  await expect(page.locator("#dialog-title")).toBeInViewport();
  await shot("prior-review");
  await save("Save review");
  await click("Chart");
  await expect(marks.first()).toBeAttached();
  await expect(page.locator('[data-chart-tooth="14"]').first()).toHaveAttribute(
    "aria-label",
    /existing procedure DEMO-OUTSIDE/,
  );
  await page.locator("#patient-select").selectOption("4");
  await expect(marks).toHaveCount(0);
  await page.locator("#patient-select").selectOption("1");
  await expect(marks.first()).toBeAttached();
  await click("Prior care");
  await click("Correct record");
  await fill("Universal tooth", "15");
  await fill("Correction reason", "Previous tooth was recorded incorrectly");
  await modal.getByRole("checkbox").check();
  await save("Save replacement");
  await expect(page.locator(".prior-record")).toHaveCount(2);
  await click("Print prior care");
  await expect(page.locator("#work-paper")).toContainText(
    "Previous tooth was recorded incorrectly",
  );
  await click("Close preview");
  await click("Chart");
  await expect(marks).toHaveCount(0);
  await expect(
    page.locator('[data-chart-tooth="15"] [data-procedure-layer="existing"]'),
  ).toHaveCount(0);
  const state = await api("state");
  expect(state.ledger).toHaveLength(0);
  expect(state.procedures).toHaveLength(4);
  expect(state.prior_reviews[1].status).toBe("superseded");
});
test("load a fictional history file and open a pending note on the linked patient", async ({
  page,
  practice,
}) => {
  const { click, modal, save, api } = practice;
  const roster = {
    source: "Example practice",
    rows: [{ external_id: "001", name: "Mina Sketch", dob: "1988-11-09" }],
  };
  const scan = await api("migration/scan", roster),
    plan = { ...roster, digest: scan.digest, decisions: [{ action: "create" }] };
  const { digest } = await api("migration/preview", plan);
  const batch = await api("migration/apply", {
    plan,
    digest,
    confirm: true,
    request_id: "history-e2e-roster-001",
  });
  await page.evaluate(() => load());
  await click("Manage");
  await click("History import");
  const csv =
    'external_id,record_id,record_type,service_date,source,description,body\n001,NT3,note,2021-03-10,Example Practice,Previous entry,"First line\nNext <line>"';
  await page
    .locator("#prior-file")
    .setInputFiles({ name: "history.csv", mimeType: "text/csv", buffer: Buffer.from(csv) });
  await click("Review history file");
  await modal.getByText("View note", { exact: true }).click();
  await expect(modal).toContainText("Next <line>");
  await modal.getByRole("checkbox").check();
  await save("Import history");
  await click("Open review queue");
  await click("Open records");
  await expect(page.locator("#patient-select")).toHaveValue(String(batch.items[0].patient_id));
  await click("Review record");
  await expect(modal).toContainText("Next <line>");
  await expect(modal.getByRole("checkbox")).toHaveCount(1);
});
