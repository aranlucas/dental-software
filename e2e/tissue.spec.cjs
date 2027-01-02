const { test, expect } = require("./practice.cjs");
const open = async (p) => {
  await p.click("Chart");
  await p.click("Soft tissue");
};
async function image(p, page) {
  const data = await page.evaluate(() => {
    const c = document.createElement("canvas");
    c.width = 300;
    c.height = 180;
    const ctx = c.getContext("2d");
    ctx.fillStyle = "#b4cec8";
    ctx.fillRect(0, 0, 300, 180);
    ctx.fillStyle = "#155749";
    ctx.font = "bold 24px Arial";
    ctx.fillText("Fictional exam photo", 24, 96);
    return c.toDataURL().split(",")[1];
  });
  return p.api("documents", {
    patient_id: 1,
    name: "Fictional exam.png",
    category: "Photo",
    note: "Private file note",
    media_type: "image/png",
    content_base64: data,
  });
}
test("mark a spot by keyboard, review a clear region, sign with one photo and print a corrected exam", async ({
  page,
  practice: p,
}) => {
  const { click, modal, fill, save, api, shot } = p;
  const photo = await image(p, page);
  await open(p);
  await click("Finding terms");
  await click("Add finding term");
  await fill("Term name", "Example color change");
  await fill("Description", "Fictional term from the practice list");
  await modal.locator("[name=confirm]").check();
  await save("Add term");
  const term = (await api("state")).tissue_term_versions[0];
  await open(p);
  await click("New exam");
  await fill("Examiner", "Dr. Morgan");
  await click("Examined, no finding");
  const controls = modal.locator("#ts-graphic");
  await controls.getByRole("button", { name: "Upper lip", exact: true }).press("Enter");
  await expect(modal.locator("#ts-count")).toContainText("1 area without");
  await click("Finding");
  const right = controls.getByRole("button", { name: "Right buccal mucosa" });
  await right.press("Enter");
  await page.keyboard.press("ArrowRight");
  await expect(modal.locator("#ts-point")).toContainText("177, 251");
  await modal.locator("[name=ts_term]").selectOption(String(term.id));
  await expect(modal.locator("[name=ts_name]")).toHaveValue("Example color change");
  await fill("Length (mm)", "4.5");
  await fill("Width (mm)", "3");
  await fill("Angle (°)", "110");
  await fill("Observed details", "Fictional localized change");
  await modal.locator("[name=ts_photo]").selectOption(String(photo.id));
  await expect(modal.locator("#ts-sample img")).toBeVisible();
  await click("Add finding");
  await modal.evaluate((d) => d.scrollTo(0, 0));
  await shot("tissue-editor");
  await fill("Exam note", "Review of the recorded area");
  await fill("Follow-up plan", "Review the prior finding");
  await modal.locator("[name=confirm]").check();
  await save("Sign exam");
  const exam = (await api("state")).tissue_exams[0];
  expect(exam.reviewed).toEqual(["upper_lip"]);
  expect(exam.findings[0].point).toEqual({ x: 177, y: 251 });
  expect(exam.findings[0].photo_id).toBe(photo.id);
  await expect(page.locator("#content .tissue-images img")).toBeVisible();
  await click("Correct exam");
  await click("Edit finding");
  await modal.locator("[name=ts_detail]").fill("Corrected observation");
  await click("Update finding");
  await fill("Reason for correction", "Clarified the finding");
  await modal.locator("[name=confirm]").check();
  await save("Sign correction");
  await expect(page.locator("#content")).toContainText("Superseded by");
  await click("Print exam");
  const paper = page.locator("#work-paper");
  await expect(paper).toContainText("Corrected observation");
  await expect(paper).not.toContainText("Private file note");
  await expect(paper.locator(".tissue-map")).toBeVisible();
  await expect.poll(() => paper.locator("img").evaluate((n) => n.naturalWidth)).toBe(300);
  await shot("tissue-print");
  if (process.env.ENAMEL_EVIDENCE)
    await page.pdf({
      path: process.env.ENAMEL_EVIDENCE + "/tissue-report.pdf",
      format: "Letter",
      printBackground: true,
    });
  await click("Close preview");
});
test("mark the whole area on a phone and preserve an open draft after a conflicting sign-off", async ({
  page,
  practice: p,
}) => {
  const { click, fill, save, api, modal, shot } = p;
  await open(p);
  await page.setViewportSize({ width: 390, height: 844 });
  await click("New exam");
  await fill("Examiner", "Dr. North");
  await click("Choose area");
  await modal.locator("[name=ts_region]").selectOption("dorsum");
  await modal.locator("[name=ts_scope]").selectOption("region");
  await fill("Finding name", "Observation");
  await fill("Observed details", "Fictional dorsal finding");
  await click("Zoom to area");
  await shot("tissue-phone");
  expect(await modal.evaluate((d) => d.scrollWidth <= d.clientWidth + 2)).toBeTruthy();
  await fill("Exam note", "Whole region entry");
  await modal.locator("[name=confirm]").check();
  await click("Sign exam");
  await expect(page.locator("#form-error")).toContainText("Add or discard");
  await click("Add finding");
  await save("Sign exam");
  const entry = (await api("state")).tissue_exams[0];
  expect(entry.findings[0].point).toBeNull();
  await click("Correct exam");
  await fill("Reason for correction", "Edit in progress");
  await modal.locator("[name=confirm]").check();
  await api("tissue/sign", {
    patient_id: 1,
    identity: entry.identity,
    action: "retract",
    service_date: entry.service_date,
    supersedes_id: entry.id,
    reason: "Earlier record corrected",
    request_id: "concurrent-tissue-retraction",
    confirm: true,
  });
  await click("Sign correction");
  await expect(page.locator("#form-error")).toContainText("exam changed");
  await expect(modal.locator("[name=reason]")).toHaveValue("Edit in progress");
  await click("Cancel");
  await page.evaluate(() => load());
  await expect(page.locator("#content")).toContainText("Retracted");
});
test("a pointer click identifies the patient side and an unchanged clear examination has no markers", async ({
  page,
  practice: p,
}) => {
  const { click, fill, modal, save, api } = p;
  await open(p);
  await click("New exam");
  await fill("Examiner", "Dr. North");
  const region = modal.locator('[data-region="left_buccal"] polygon');
  const box = await region.boundingBox();
  await region.click({ position: { x: box.width * 0.5, y: box.height * 0.5 } });
  await expect(modal.locator("[name=ts_region]")).toHaveValue("left_buccal");
  await click("Discard entry");
  await click("Review areas");
  await modal.locator('[data-ts-clear="left_buccal"]').check();
  await fill("Exam note", "Fictional focused review");
  await modal.locator("[name=confirm]").check();
  await save("Sign exam");
  const item = (await api("state")).tissue_exams[0];
  expect(item.reviewed).toEqual(["left_buccal"]);
  expect(item.findings).toEqual([]);
});
