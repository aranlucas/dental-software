"use strict";
const { test, expect } = require("./practice.cjs");
const { join } = require("node:path");
async function batch(page, practice, address = "12 Cedar & Ash") {
  const { api, click } = practice;
  for (const id of [1, 4])
    await api(
      "patients/" + id,
      {
        address: id === 1 ? address : "24 Sample Lane",
        address2: "Unit <B>",
        city: "Portland",
        region: "OR",
        postal_code: "97231",
      },
      "PUT",
    );
  const query = {
    patient_ids: [1, 4],
    draft: {
      method: "mail",
      subject: "Private appointment for {name}",
      purpose: "general",
      body: "Hello {name},\nA & B < C. Thank you.\n\nÉlodie 梁",
    },
  };
  const { ready } = await api("letters/preview", query);
  expect(ready).toHaveLength(2);
  await api("letters/prepare", {
    query,
    selected: ready.map(({ patient_id, digest }) => ({ patient_id, digest })),
    request_id: "fictional-letter-test-save",
    confirm: true,
  });
  await page.evaluate(() => load());
  await click("Inbox");
  await click("Correspondence");
  await click("Select prepared");
}
async function preview(practice, slot) {
  const { click, modal } = practice;
  await click("Mailing labels");
  await modal.getByLabel("First unused position").selectOption(String(slot));
  await modal.getByRole("checkbox").check();
  await click("Preview labels");
}
test("download a reviewed Word merge, resume a label sheet at 30 and catch a changed address at print time", async ({
  page,
  practice,
}) => {
  const { api, click, shot } = practice;
  await batch(page, practice);
  const [doc] = await Promise.all([page.waitForEvent("download"), click("Word file")]);
  expect(doc.suggestedFilename()).toBe("enamel-correspondence.docx");
  if (process.env.ENAMEL_EVIDENCE)
    await doc.saveAs(join(process.env.ENAMEL_EVIDENCE, "mail-letters.docx"));
  expect(await doc.failure()).toBeNull();
  await preview(practice, 30);
  const paper = page.locator("#work-paper"),
    sheets = paper.locator(".mail-sheet");
  await expect(sheets).toHaveCount(2);
  await expect(sheets.first().locator(".mail-cell")).toHaveCount(30);
  const last = sheets.first().locator(".mail-cell").last();
  const order = await page
    .locator("#corr-board [data-corr-select]")
    .evaluateAll((els) => els.map((el) => el.labels[0].textContent.trim()));
  expect(order).toEqual(["Select Jamie Chen #4", "Select Alex Rivera #1"]);
  await expect(last).toContainText("Jamie Chen");
  await expect(last).toContainText("Unit <B>");
  await expect(sheets.last().locator(".mail-cell").first()).toContainText("Alex Rivera");
  await expect(paper).not.toContainText("Private appointment");
  await expect(paper).not.toContainText("Élodie");
  await expect(paper.getByRole("button", { name: "Print", exact: true })).toBeEnabled();
  const size = await last.boundingBox();
  expect(size.width).toBe(252);
  expect(size.height).toBe(96);
  await last.scrollIntoViewIfNeeded();
  await shot("mailing-sheets");
  const bytes = await page.pdf({
    preferCSSPageSize: true,
    ...(process.env.ENAMEL_EVIDENCE
      ? { path: join(process.env.ENAMEL_EVIDENCE, "mailing-labels.pdf") }
      : {}),
  });
  const pdf = bytes.toString("latin1");
  expect(pdf.match(/\/Type\s*\/Page\b/g)).toHaveLength(2);
  expect(pdf.match(/\/MediaBox\s*\[0 0 612 792\]/g)).toHaveLength(2);
  await page.evaluate(() => {
    window.printCount = 0;
    window.print = () => ++window.printCount;
  });
  await click("Print");
  await expect.poll(() => page.evaluate(() => window.printCount)).toBe(1);
  await api("patients/4", { address: "New destination" }, "PUT");
  await click("Print");
  await expect(paper).toBeHidden();
  await expect(page.locator("#notice")).toContainText("destination");
  expect(await page.evaluate(() => window.printCount)).toBe(1);
  await click("Word file");
  await expect(page.locator("#notice")).toContainText("destination");
  expect((await api("state")).communications).toHaveLength(0);
});
test("an oversized address cannot be printed and a deselected destination stays off the page", async ({
  page,
  practice,
}) => {
  const { click, shot } = practice;
  await batch(page, practice, "Extremely long fictional address ".repeat(5));
  await preview(practice, 1);
  const paper = page.locator("#work-paper");
  await expect(paper).toContainText("does not fit");
  await expect(paper.getByRole("button", { name: "Print", exact: true })).toBeDisabled();
  await shot("mailing-warning");
  await click("Close preview");
  await page.locator("#corr-board").getByLabel("Select Alex Rivera #1").uncheck();
  await preview(practice, 2);
  await expect(paper.locator(".mail-cell")).toHaveCount(2);
  await expect(paper).not.toContainText("Alex Rivera");
  await expect(paper).toContainText("Jamie Chen");
  await expect(paper.getByRole("button", { name: "Print", exact: true })).toBeEnabled();
  await click("Close preview");
});
