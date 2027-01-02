const { test, expect } = require("./practice.cjs");
async function seed(p, page) {
  const raw = await p.api("state");
  const me = raw.team.find((u) => u.role === "admin").id;
  const [before, today, later] = await page.evaluate(() =>
    [-2, 0, 3].map((offset) => dayOffset(localDate(), offset)),
  );
  const visit = await p.api("tasks", {
    title: "Call about Thursday",
    due_date: before,
    assignee_id: me,
    patient_id: 1,
    details: "Private internal instructions",
    priority: "urgent",
  });
  const exam = await p.api("tissue/sign", {
    action: "exam",
    patient_id: 1,
    identity: { name: "Alex Rivera", dob: "1990-04-12" },
    provider: "Dr. Morgan",
    service_date: before,
    reviewed: ["upper_lip"],
    findings: [],
    photos: [],
    notes: "Clinical material",
    plan: "Follow example",
    next_date: today,
    request_id: "workday-tissue-exam",
    confirm: true,
  });
  await p.api("tasks", { patient_id: 4, title: "Confirm next visit", due_date: later });
  await page.evaluate(() => load());
  return { visit, exam, me, today };
}
test("move from the daily worklist into the right chart and edit a task without advancing the clinical record", async ({
  practice: p,
  page,
}) => {
  const { click, api, button, modal, save, shot } = p;
  const { visit, exam } = await seed(p, page);
  await click("Inbox");
  await click("My work");
  const result = page.locator("#wd-result");
  await expect(result).toContainText("Call about Thursday");
  await expect(result).toContainText("Exam follow-up");
  await expect(result).not.toContainText("Confirm next visit");
  await expect(page.locator("#wd-area")).not.toContainText("Unable to load");
  await expect(result).not.toContainText("Clinical material");
  await shot("workday");
  await click("Mine or followed · 1");
  await expect(result).not.toContainText("Exam follow-up");
  await click("Edit task");
  await modal.locator("[name=status]").selectOption("done");
  await save("Save task");
  await expect(result).not.toContainText("Call about Thursday");
  expect((await api("state")).tasks.find((x) => x.id === visit.id).status).toBe("done");
  await click("Reset");
  await page.locator("#wd-filters [name=channel]").selectOption("Clinical");
  await expect(result).toContainText("Exam follow-up");
  await button("Review", result).click();
  await expect(page.locator("#content")).toContainText(`Exam · ${exam.service_date} · #${exam.id}`);
  await expect(page.locator("#content")).toContainText("Clinical material");
  await click("Inbox");
  await click("Daily work");
  await page.locator("#wd-filters [name=source]").selectOption("tissue");
  await click("Print worklist");
  const paper = page.locator("#work-paper");
  await expect(paper).toContainText("Alex Rivera");
  await expect(paper).not.toContainText("Clinical material");
  await api("tasks", { title: "Newer task" });
  await button("Print", paper).click();
  await expect(paper).toBeHidden();
  await expect(page.locator("#notice")).toContainText("Work has changed");
});
test("a reception user can follow a prospective patient and never sees clinical or finance work in a daily list", async ({
  practice: p,
  page,
}) => {
  const { api, click, fill, modal, save, button, shot } = p;
  await seed(p, page);
  const credentials = { username: "frontdesk", password: "Fictional-frontdesk-login" };
  await api("staff", { ...credentials, display_name: "Desk User", role: "receptionist" });
  await click("Sign out");
  await fill("Username", credentials.username);
  await fill("Password", credentials.password);
  await click("Sign in");
  await click("Inbox");
  await click("Inquiries");
  await click("New inquiry");
  await fill("Full name", "Fictional Newcomer");
  await fill("Date of birth", "1979-12-02");
  await fill("Phone", "202-555-0199");
  await modal.locator("select[name=callback]").selectOption("phone");
  await modal.getByLabel(/This person requested/).check();
  await fill("What are they looking for?", "First visit");
  await fill("Preferred times", "Late mornings");
  await modal.getByLabel(/I verified these contact/).check();
  await save("Save inquiry");
  await click("My work");
  await expect(page.locator("#wd-area")).not.toContainText("Unable to load");
  await expect(page.locator("#wd-area")).not.toContainText("Exam follow-up");
  await expect(page.locator("#wd-filters [name=channel] option[value=Clinical]")).toHaveCount(0);
  await expect(page.locator("#wd-filters [name=channel] option[value=Billing]")).toHaveCount(0);
  await page.setViewportSize({ width: 390, height: 844 });
  await page.locator("#wd-filters [name=search]").fill("Newcomer");
  const results = page.locator("#wd-result");
  await expect(results).toContainText("Fictional Newcomer");
  expect(await page.evaluate(() => document.body.scrollWidth <= innerWidth + 2)).toBeTruthy();
  await results.scrollIntoViewIfNeeded();
  await shot("workday-phone");
  await button("Review", results).click();
  await expect(page.locator("#content")).toContainText("Inquiry details");
});
test("a billing user can investigate a request and an estimate across patient switches without seeing draft notes", async ({
  page,
  practice: p,
}) => {
  const { click, api, fill, save, modal, button } = p;
  const plan = await api("insurance_plans", {
    carrier: "Example Benefits",
    plan_name: "North PPO",
  });
  await api("enrollments", {
    patient_id: 1,
    plan_id: plan.id,
    subscriber_name: "Alex Rivera",
    subscriber_id: "P-123",
    effective_date: "2020-01-01",
  });
  const today = await page.evaluate(() => localDate());
  await api("care/drafts", {
    patient_id: 1,
    request_id: "workday-patient-note-test",
    content: {
      title: "Check visit",
      body: "Private draft",
      provider: "Dr. Morgan",
      appointment_id: 2,
      service_date: today,
      procedure_ids: [3],
      answers: [],
    },
  });
  const account = { username: "billing", password: "Private-practice-example" };
  await api("staff", { ...account, role: "billing", display_name: "Claims Reviewer" });
  await page.evaluate(() => load());
  await click("Inbox");
  await click("My work");
  const results = page.locator("#wd-result");
  await expect(results).toContainText("Unsigned progress note");
  await expect(results).not.toContainText("Private draft");
  await button("Review", results).click();
  await expect(page.locator("#content")).toContainText("Private draft");
  await click("Sign out");
  await fill("Username", account.username);
  await fill("Password", account.password);
  await click("Sign in");
  await click("Claims");
  await click("Preauthorizations");
  await click("Request preauthorization");
  await modal.getByRole("checkbox", { name: /DEMO-EXAM/ }).check();
  await fill("Narrative", "Review planned examination at check-in.");
  await save("Save request");
  await click("Predeterminations");
  await click("Request estimate");
  await modal.getByLabel(/DEMO-EXAM/).check();
  await fill("Request narrative", "Trial request for care.");
  await modal.getByLabel(/checked the treatment/).check();
  await save("Save estimate request");
  const open = async () => {
    await page.locator("#patient-select").selectOption("4");
    await click("Inbox");
    await click("My work");
    await expect(page.locator("#wd-area")).not.toContainText("Unable to load");
    await expect(page.locator("#wd-filters option[value=notes]")).toHaveCount(0);
    await page.locator("#wd-filters [name=channel]").selectOption("Billing");
    await page.locator('#wd-counters [data-work="wd-when:all"]').click();
    await expect(results).toContainText("Pending authorization");
    await expect(results).toContainText("Estimate ·");
  };
  await open();
  await button(
    "Review",
    results.getByRole("row").filter({ hasText: "Pending authorization" }),
  ).click();
  await expect(page.locator("#patient-select")).toHaveValue("1");
  await expect(page.locator(".prior-request details[open]")).toContainText(
    "Review planned examination",
  );
  await open();
  await button("Review", results.getByRole("row").filter({ hasText: "Estimate ·" })).click();
  await expect(page.locator("#patient-select")).toHaveValue("1");
  await expect(page.locator(".pde-entry[open]")).toContainText("Trial request for care.");
});
test("read-only staff may inspect existing tasks and print their filtered list without write controls", async ({
  practice: p,
  page,
}) => {
  const { api, click, fill, button } = p;
  const credentials = { username: "observer", password: "Fictional-observer-login" };
  await api("staff", { ...credentials, display_name: "Observation User", role: "read_only" });
  await api("tasks", {
    title: "Verify delivery <em>later</em>",
    details: "Internal detail only",
    patient_id: 1,
  });
  await click("Sign out");
  await fill("Username", credentials.username);
  await fill("Password", credentials.password);
  await click("Sign in");
  await click("Inbox");
  await click("My work");
  await expect(button("New task")).toHaveCount(0);
  await expect(button("Edit task")).toHaveCount(0);
  await page.locator("#wd-filters [name=patient]").selectOption("1");
  await expect(page.locator("#wd-result")).toContainText("Verify delivery <em>later</em>");
  await expect(page.locator("#wd-result em")).toHaveCount(0);
  await click("View");
  const paper = page.locator("#work-paper");
  await expect(paper).toContainText("Internal detail only");
  await click("Close preview");
  await click("Print worklist");
  await expect(paper).toContainText("Alex Rivera");
  await expect(paper).not.toContainText("Internal detail only");
  await expect(paper).not.toContainText("tomorrow");
  await page.evaluate(() => {
    window.print = () => {
      document.body.dataset.printed = "yes";
    };
  });
  await button("Print", paper).click();
  await expect(page.locator("body")).toHaveAttribute("data-printed", "yes");
});
