const { test, expect } = require("./practice.cjs");
test("map a fictional household in either order, link an existing chart and skip invalid dates", async ({
  page,
  practice,
}) => {
  const { click, fill, modal, shot, api, save } = practice;
  await click("Manage");
  await click("Patient import");
  const d = page.waitForEvent("download");
  await click("Download template");
  expect((await d).suggestedFilename()).toBe("enamel-patient-template.csv");
  await fill("Source system", "Demo office");
  const roster =
    "Chart No,Pat name,DOB,Guarantor,Phone,Zip,consent_text\n002,Kelly Clay,2014-09-09,001,,00117,yes\n001,Cory Clay,1988-09-09,,,,yes\n003,Alex Rivera,1990-04-12,,5555550145,,yes\n004,Invalid Row,2004-14-17,,,,yes";
  await page
    .locator("#migration-file")
    .setInputFiles({ name: "roster.csv", mimeType: "text/csv", buffer: Buffer.from(roster) });
  await click("Map fields");
  await page.getByRole("combobox", { name: "Pat name", exact: true }).selectOption("name");
  await expect(page.getByRole("combobox", { name: "consent_text", exact: true })).toHaveValue("");
  await click("Check patients");
  await expect(page.locator("#migration-remaining")).toContainText("1 decision");
  await expect(page.getByLabel("Action for 004")).toHaveValue("skip");
  await click("Preview import");
  await expect(page.locator("#notice")).toContainText("003");
  await page.getByLabel("View rows").selectOption("review");
  await page.getByLabel("Action for 003").selectOption("link:1");
  await fill("Reason for 003", "Checked paper chart");
  await shot("migration-link");
  await click("Preview import");
  await expect(modal).toContainText("1 dependent");
  expect((await api("state")).patients).toHaveLength(4);
  await modal.getByRole("checkbox").check();
  await save("Import patients");
  const state = await api("state");
  expect(state.patients).toHaveLength(6);
  const head = state.patients.find((p) => p.name === "Cory Clay");
  expect(state.patients.find((p) => p.name === "Kelly Clay")).toMatchObject({
    guarantor_id: head.id,
    postal_code: "00117",
    consent_text: "unknown",
  });
  expect(state.patients.find((p) => p.id === 1).phone).not.toBe("5555550145");
  expect(state.ledger).toHaveLength(0);
  await click("View import");
  await expect(page.locator("#work-paper")).toContainText("Checked paper chart");
  await click("Close preview");
  await page.setViewportSize({ width: 390, height: 844 });
  await shot("migration-mobile");
  const overflow = await page.evaluate(
    () => document.documentElement.scrollWidth > window.innerWidth + 1,
  );
  expect(overflow).toBe(false);
});
