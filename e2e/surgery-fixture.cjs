async function surgeryCase(practice, page, options = {}) {
  const { api, click } = practice;
  let a = (await api("state")).appointments[0];
  const date = await page.evaluate((d) => dayOffset(d, -2), a.start.slice(0, 10));
  const at = (time) => date + "T" + time;
  await api("appointments/2/edit", {
    expected_appointment: a,
    start: at("09:00"),
    end: at("10:00"),
  });
  a = (await api("state")).appointments[0];
  if (options.attended !== false) {
    await api("appointments/2/edit", { expected_appointment: a, status: "completed" });
    a = (await api("state")).appointments[0];
  }
  const identity = { name: "Alex Rivera", dob: "1990-04-12" };
  const prep = {
    patient_id: 1,
    identity,
    revision: 0,
    action: "evaluate",
    stage: options.stage || "evaluation",
    service_date: date,
    appointment_id: a.id,
    confirm: true,
    request_id: "evaluating-a-surgical-visit",
    procedure_ids: [],
    form_ids: [],
    visit: {
      id: a.id,
      provider: a.provider,
      operatory: a.operatory,
      office_id: a.office_id ?? null,
      start: a.start,
      end: a.end,
      procedure_ids: a.procedure_ids ?? null,
    },
    evaluation: {
      procedure: "Fictional procedure",
      site: "Upper left",
      teeth: ["14"],
      surgeon: a.provider,
      method: "local",
      history: "Fictional observations",
      consent: "External form",
      assessment: "Fictional assessment",
    },
  };
  const e = await api("surgery/evaluation", prep);
  const base = { patient_id: 1, identity, evaluation_id: e.id, case_id: e.case_id, confirm: true };
  const time = async (revision, action, t, extra = {}) =>
    api("surgery/time", {
      ...base,
      revision,
      action,
      at: at(t),
      request_id: `logged-entry-${action}-${revision}`,
      notes: "Fictional note",
      ...extra,
    });
  const start = () =>
    time(1, "timeout", "09:00", {
      team: { surgeon: a.provider, witness: "Recorded team", reviewed: true },
    });
  if (options.started) await start();
  await page.evaluate(() => load());
  await click("Chart");
  await click("Surgery");
  return { date, at, a, e, prep, base, time, start };
}
module.exports = { surgeryCase };
