const { surgeryCase } = require("./surgery-fixture.cjs");
async function ready(practice, page) {
  const { base, at, ...rest } = await surgeryCase(practice, page, { started: true });
  await practice.api("surgery/disposition", {
    ...base,
    revision: 2,
    action: "disposition",
    at: at("10:00"),
    outcome: "discharged",
    clinician: "Dr. Morgan",
    condition: "Recorded condition",
    decision: "Recorded decision",
    destination: "Fictional destination",
    escort: "Escort",
    instructions: "Reviewed with patient",
    follow_up: "Return to clinic",
    exception: "No recovery summary supplied",
    request_id: "signed-departure-surgery-1",
  });
  await page.evaluate(() => load());
  return { base, at, ...rest };
}
const description = {
  actual: "Example procedure",
  indication: "Example indication",
  findings: "Fictional finding",
  method: "Recorded anesthetic",
  procedure: "Fictional operative narrative",
  specimens: "Example specimen",
  complications: "Documented events",
  course: "Recorded condition",
  plan: "Plan for follow-up",
};
async function finalize(practice, page) {
  const ctx = await ready(practice, page);
  const { patient_id, case_id, evaluation_id, identity } = ctx.base;
  const query = {
    patient_id,
    case_id,
    evaluation_id,
    identity,
    revision: 3,
    narrative: description,
  };
  const p = await practice.api("surgery/report/preview", query);
  const report = await practice.api("surgery/report/lock", {
    query,
    digest: p.digest,
    acknowledge_gaps: true,
    request_id: "signed-operative-report-fixture",
    confirm: true,
  });
  await page.evaluate(() => load());
  return { ...ctx, report };
}
module.exports = { description, ready, finalize };
