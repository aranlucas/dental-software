const { finalize } = require("./surgery-report-fixture.cjs");
async function register(p, page, review = false) {
  const lab = await p.api("laboratories", { name: "Example pathology", active: true });
  const ctx = await finalize(p, page);
  const { click, modal, save, fill, shot } = p;
  await click("Register specimen");
  await fill("Collection time", ctx.at("09:22"));
  await fill("Request reference", "case-002");
  await modal
    .getByRole("combobox", { name: "Laboratory", exact: true })
    .selectOption(String(lab.id));
  await fill("Label", "A");
  await fill("Site", "Left site");
  await fill("Tooth (optional)", "14");
  await click("Add specimen");
  const second = modal.locator("fieldset").last();
  await second.getByLabel("Label").fill("B");
  await second.getByLabel("Site").fill("Right site");
  await fill("Request to laboratory", "Fictional report request");
  await fill("Clinical context for laboratory", "Context for two specimens");
  await fill("Report due", ctx.date);
  await modal.locator("[name=confirm]").check();
  if (review) await shot("pathology-order");
  await save("Sign request");
  return ctx;
}
async function sign(p, at, notes, button = "Sign update") {
  const { modal, fill, save } = p;
  await fill("Activity time", at);
  await modal.locator("[name=notes]").fill(notes);
  await modal.locator("[name=confirm]").check();
  await save(button);
}
async function dispatch(p, ctx) {
  await p.click("Record dispatch");
  await p.fill("Handoff method", "Example courier");
  await p.fill("Tracking or receipt reference", "DEL-22");
  await p.fill("Expected by", ctx.date);
  await sign(p, ctx.at("10:00"), "Outside handoff");
  await p.click("Confirm receipt");
  await p.fill("Lab accession", "lab-0043");
  await p.fill("Receipt confirmed by", "Example desk");
  await p.fill("Expected by", ctx.date);
  await sign(p, ctx.at("10:10"), "Private follow-up");
}
async function enter(p, ctx, amend = false) {
  const { modal, fill, save, click } = p;
  await click(amend ? "Amend report" : "Enter report");
  await fill("Received at practice", ctx.at(amend ? "12:30" : "11:15"));
  await fill("Report issued", ctx.at(amend ? "12:25" : "11:00"));
  await fill("Outside report author", "Dr. Path");
  if (amend) await fill("Reason for amendment", "Correction from laboratory");
  await fill("Report for A · Left site · #14", amend ? "Updated outside report" : "Original text");
  await fill("Report for B · Right site", "Report for right site");
  await fill("Receipt note", "Internal receipt details");
  await fill("Review due", ctx.date);
  await modal.locator("[name=matched]").check();
  await modal.locator("[name=confirm]").check();
  await save(amend ? "Sign amended report" : "Sign receipt");
}

async function reviewed(p, page) {
  const ctx = await register(p, page);
  await dispatch(p, ctx);
  await enter(p, ctx);
  await p.click("Review report");
  await p.fill("Review time", ctx.at("11:30"));
  await p.fill("Clinical review", "Private review");
  await p.fill("Follow-up plan", "Contact patient");
  await p.modal.locator("[name=confirm]").check();
  await p.save("Sign review");
  return ctx;
}
module.exports = { register, dispatch, sign, enter, reviewed };
