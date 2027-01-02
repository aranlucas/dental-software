const { test, expect } = require("./practice.cjs");
const { register, dispatch } = require("./pathology-fixture.cjs");
async function chart(p, page) {
  const days = await page.evaluate(() =>
    Array.from({ length: 5 }, (_, i) => dayOffset(localDate(), i - 3)),
  );
  const finding = {
    name: "Observed color",
    region: "right_buccal",
    scope: "spot",
    point: { x: 170, y: 245 },
    length: "4.5",
    width: "2",
    detail: "Fictional right cheek",
    location: "Near mark",
  };
  const original = {
    action: "exam",
    patient_id: 1,
    identity: { name: "Alex Rivera", dob: "1990-04-12" },
    provider: "Dr. Morgan",
    service_date: days[0],
    reviewed: ["upper_lip"],
    photos: [],
    findings: [finding],
    notes: "First clinical review",
    plan: "Return for review",
    next_date: days[3],
    request_id: "first-soft-tissue-check",
    confirm: true,
  };
  const first = await p.api("tissue/sign", original);
  await page.evaluate(() => load());
  await p.click("Chart");
  await p.click("Soft tissue");
  return { original, first, days, finding };
}
const sign = async (p, message, label = "Sign follow-up") => {
  await p.modal.locator("[name=note]").fill(message);
  await p.modal.locator("[name=confirm]").check();
  if (await p.modal.locator("[name=complete]").count())
    await p.modal.locator("[name=complete]").check();
  await p.save(label);
};
test("track a finding on later exams, distinguish the clear region, compare the print copy and sign an outcome", async ({
  practice: p,
  page,
}) => {
  const { modal, api, click, shot, button } = p;
  const { original, first, days, finding } = await chart(p, page);
  await click("Review list");
  const work = page.locator("#ts-work");
  await expect(work).toContainText("Unassigned");
  await click("Open exam");
  await click("Start tracking");
  await modal.locator("[name=observation]").selectOption(`${first.id}.1`);
  await expect(modal.locator("#ts-evidence")).toContainText("Fictional right cheek");
  await modal.locator("[name=priority]").selectOption("priority");
  await sign(p, "Review the right cheek");
  await click("Review list");
  await expect(work).toContainText("Right buccal mucosa");
  await expect(work).not.toContainText("Unassigned");
  await page.locator("#ts-filters input[type=search]").fill("Other site");
  await expect(work).toContainText("No examinations");
  await click("Reset");
  await click("Print review list");
  await expect(page.locator("#work-paper")).toContainText("Alex Rivera");
  await click("Close preview");
  await click("Open tracking");
  const follow = await api("tissue/sign", {
    ...original,
    service_date: days[1],
    next_date: "",
    notes: "Second clinical review",
    findings: [{ ...finding, length: "3.1" }],
    request_id: "second-soft-tissue-check",
  });
  const omit = await api("tissue/sign", {
    ...original,
    service_date: days[2],
    findings: [],
    next_date: "",
    notes: "Only upper lip reviewed",
    request_id: "third-soft-tissue-check",
  });
  const clear = await api("tissue/sign", {
    ...original,
    service_date: days[3],
    next_date: "",
    reviewed: ["right_buccal"],
    findings: [],
    notes: "Record clear region",
    request_id: "fourth-soft-tissue-check",
  });
  await page.evaluate(() => load());
  await click("Review another exam");
  const choices = modal.locator("[name=observation]");
  await expect(choices.locator(`option[value="${omit.id}.0"]`)).toHaveCount(0);
  await choices.selectOption(`${follow.id}.1`);
  await expect(modal.locator("#ts-evidence")).toContainText("L 3.1 mm");
  await sign(p, "Reviewed a later photo-free observation");
  await click("Compare tracked exams");
  await expect(modal.locator("#ts-pair .tissue-map")).toHaveCount(2);
  await expect(modal.locator("#ts-pair")).toContainText("L 4.5 mm");
  await expect(modal.locator("#ts-pair")).toContainText("L 3.1 mm");
  await shot("tissue-pair");
  await click("Print comparison");
  const paper = page.locator("#work-paper");
  await expect(paper.locator(".tissue-print")).toHaveCount(2);
  await expect(paper).toContainText("Second clinical review");
  if (process.env.ENAMEL_EVIDENCE)
    await page.pdf({
      path: process.env.ENAMEL_EVIDENCE + "/exam-comparison.pdf",
      format: "Letter",
      printBackground: true,
    });
  await click("Close preview");
  await click("Review another exam");
  await choices.selectOption(`${clear.id}.0`);
  await expect(modal.locator("#ts-evidence")).toContainText("Examined without a finding");
  await sign(p, "Confirmed the selected area");
  await click("Complete review");
  await sign(p, "Finished the requested review", "Sign completion");
  await expect(button("Reopen review")).toBeVisible();
  await click("Reopen review");
  await sign(p, "Reopened by clinician");
  await click("Retire tracking");
  await sign(p, "Tracking entered in error", "Retire tracking");
  await expect(page.locator("#content")).toContainText("Retired · 1");
  const log = (await api("state")).tissue_followups;
  expect(log.map((e) => e.action)).toEqual([
    "start",
    "review",
    "review",
    "close",
    "reopen",
    "void",
  ]);
  expect(log[2].source.area).toEqual("Right buccal mucosa");
});
test("keep one named specimen and block a stale plan without discarding a mobile draft", async ({
  practice: p,
  page,
}) => {
  const ctx = await register(p, page);
  const { click, modal, api, shot, button } = p;
  const { first } = await chart(p, page);
  await click("Start tracking");
  await modal.locator("[name=observation]").selectOption(`${first.id}.1`);
  await modal.locator("[name=specimen]").selectOption({ index: 2 });
  await sign(p, "Check named site");
  const r = (await api("state")).tissue_followups[0];
  expect(r.links.specimen.site).toBe("Right site");
  await expect(button("Complete review")).toHaveCount(0);
  await click("Pathology request");
  await dispatch(p, ctx);
  await click("Chart");
  await click("Soft tissue");
  await expect(page.locator(".tissue-review")).toContainText("Pathology updated");
  await page.setViewportSize({ width: 390, height: 844 });
  await click("Update plan");
  await expect(modal).toContainText("Pathology updated");
  await sign(p, "Specimen delivered");
  await click("Update plan");
  expect(await modal.evaluate((el) => el.scrollWidth <= el.clientWidth + 2)).toBeTruthy();
  await shot("tissue-follow-phone");
  await modal.locator("[name=note]").fill("Plan still in progress");
  await modal.locator("[name=confirm]").check();
  const changed = (await api("state")).tissue_followups.at(-1);
  await api("tissue/follow", {
    action: "plan",
    identity: first.identity,
    patient_id: 1,
    previous_id: changed.id,
    thread_id: r.id,
    exam_id: first.id,
    number: 1,
    owner_id: r.owner.id,
    priority: "priority",
    next_date: changed.next_date,
    links: changed.links,
    note: "Newer instructions",
    request_id: "update-plan-from-another-screen",
    confirm: true,
  });
  await click("Sign follow-up");
  await expect(page.locator("#form-error")).toContainText("latest tracking entry");
  await expect(modal.locator("[name=note]")).toHaveValue("Plan still in progress");
  await click("Cancel");
  await page.evaluate(() => load());
  await expect(page.locator(".tissue-review")).toContainText("Newer instructions");
});
