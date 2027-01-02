"use strict";
(() => {
  const { find, timeline } = window.enamelSurgery;
  const { effective, editable, base, revision, timeField, nowButton, time, fmt, extensions } =
    timeline;
  const {
    dialog,
    select,
    button: b,
    action,
    note,
    confirm,
    facts,
    records,
    requestId,
    role,
    notice,
  } = workspace;
  const all = () => records("surgery_question_versions");
  const currentPolicy = () => all().at(-1);
  const name = "Disposition questions";
  const prompts = (policy) =>
    policy?.questions.length
      ? `<ol>${policy.questions.map((q) => `<li>${esc(q)}</li>`).join("")}</ol>`
      : "<p>There are no additional practice questions.</p>";
  function setup() {
    const last = currentPolicy();
    return panel(
      name + (last ? ` · v${last.version}` : ""),
      `<div class="body">${prompts(last)}
 ${
   last
     ? `<details class="work-details"><summary>Question history · ${all().length}</summary>${all()
         .slice()
         .reverse()
         .map(
           (p) =>
             `<div class="surgery-entry"><b>Version ${p.version} · ${esc(p.recorded_by.name)} · ${esc(new Date(p.created_at).toLocaleDateString())}</b><p>${esc(p.reason)}</p>${prompts(p)}</div>`,
         )
         .join("")}</details>`
     : ""
 }</div>`,
      role("admin") ? b(last ? "Revise questions" : "Set questions", "surgery-questions") : "",
    );
  }
  action("surgery-questions", () => {
    if (!role("admin")) return;
    const prev = currentPolicy(),
      key = requestId();
    dialog(
      name,
      note(
        "Add up to 15 questions to every new disposition. Staff provide a response for each one. Leave the list empty to turn them off. Past records keep their original wording.",
      ) +
        field(
          "prompts",
          "One question per line",
          "textarea",
          prev?.questions.join("\n") || "",
          "maxlength=3050 rows=8",
        ) +
        (prev ? field("reason", "Reason for change", "text", "", "required maxlength=600") : "") +
        confirm("Publish these practice questions."),
      async (d) =>
        api("surgery/questions", {
          previous_id: prev?.id ?? null,
          questions: d.prompts
            .split(/\r?\n/)
            .map((q) => q.trim())
            .filter(Boolean),
          reason: d.reason || "",
          request_id: key,
          confirm: !!d.confirm,
        }),
      "Publish questions",
      true,
    );
  });
  const outcomes = {
    discharged: "Discharged",
    transferred: "Transferred to another provider",
    left: "Left before planned departure",
    other: "Other disposition",
  };
  const labels = [
    ["clinician", "Responsible clinician", 150],
    ["destination", "Destination", 300],
    ["condition", "Condition at departure", 1500],
    ["decision", "Decision and basis", 2000],
    ["escort", "Escort or transport", 500],
    ["handoff", "Handoff and recipient", 1000],
    ["instructions", "Instructions and recipient", 1500],
    ["follow_up", "Follow-up plan", 1000],
  ];
  function edit(c, old) {
    if (!c || !editable(c)) return;
    const q = base(c, old);
    const review = effective(c)
      .filter((r) => r.action === "recovery_review")
      .at(-1);
    const latest = currentPolicy();
    const questions = latest?.questions || [];
    const match = old?.questionnaire?.version_id === latest?.id;
    const t = c.timing;
    const open =
      t.agents?.open_gases ||
      (t.surgery_start && !t.surgery_end) ||
      (t.anesthesia_start && !t.anesthesia_end);
    const letters = related("aftercare_letters").filter(
      (l) =>
        l.service_date === c.visit_date &&
        l.status === "signed" &&
        l.patient_name === current().name,
    );
    const currentLetter = letters.find((l) => l.id === old?.handout_id);
    dialog(
      old ? "Correct disposition" : "Record disposition",
      note(
        `${current().name} · ${c.procedure} · Document what happened. This signature does not authorize discharge, check out a patient or send instructions.`,
      ) +
        (review
          ? `<details class="wide surgery-selection"><summary>Latest recovery review · ${esc(time(c, review.at))} · #${review.id}</summary>${timeline.detail(review)}</details>`
          : note("No recovery review is on file. Document what is missing.")) +
        (open
          ? note(
              "The timeline has an unfinished interval. Supply an explanation or record the end time first.",
            )
          : "") +
        timeField(c, "at", "Departure time", old?.at) +
        select(
          "outcome",
          "Disposition",
          [["", "Choose outcome"], ...Object.entries(outcomes)],
          old?.outcome || "",
          "required",
        ) +
        nowButton(c, "at") +
        labels
          .map(([k, title, max]) =>
            field(
              k,
              title,
              ["condition", "decision", "instructions"].includes(k) ? "textarea" : "text",
              old?.[k] || "",
              `maxlength=${max} ${k === "handoff" ? "" : "required"}`,
            ),
          )
          .join("") +
        field(
          "follow_up_date",
          "Follow-up date",
          "date",
          old?.follow_up_date || "",
          `min="${c.visit_date}"`,
        ) +
        (letters.length
          ? select(
              "handout_id",
              "Signed visit instructions",
              [
                ["", "No linked copy"],
                ...letters.map((l) => [l.id, `${l.title} · ${l.language} · #${l.id}`]),
              ],
              currentLetter?.id || "",
            )
          : "") +
        (old?.handout_id && !currentLetter
          ? note(
              "The original instructions changed. Review the current copy before selecting a replacement.",
            )
          : "") +
        (questions.length
          ? `<fieldset class="wide surgery-panel-field surgery-prompts"><legend>Practice questions · v${latest.version}</legend>${questions.map((q, i) => field(`reply_${i}`, esc(q), "text", match ? old?.questionnaire?.answers[i]?.response || "" : "", "required maxlength=500")).join("")}</fieldset>`
          : "") +
        field(
          "exception",
          "Documentation gaps",
          "textarea",
          old?.exception || "",
          `maxlength=1500 ${open || !review ? "required" : ""}`,
        ) +
        revision(old) +
        confirm(
          "I reviewed the timeline, decision, handoff and recorded next steps. Sign this disposition.",
        ),
      async (d) =>
        api("surgery/disposition", {
          ...q,
          action: "disposition",
          at: d.at,
          outcome: d.outcome,
          review_id: review?.id ?? null,
          ...Object.fromEntries(labels.map(([k]) => [k, d[k]])),
          follow_up_date: d.follow_up_date,
          handout_id: Number(d.handout_id) || null,
          question_id: latest?.id ?? null,
          answers: questions.map((question, i) => ({ question, response: d[`reply_${i}`] })),
          exception: d.exception,
          reason: d.reason || "",
          confirm: !!d.confirm,
        }),
      old ? "Sign correction" : "Sign disposition",
      true,
    );
    const f = $("#form").elements;
    const refresh = () => {
      f.handoff.required = f.outcome.value === "transferred";
      f.follow_up_date.min = f.at.value.slice(0, 10) || c.visit_date;
    };
    for (const el of [f.outcome, f.at]) el.addEventListener("change", refresh);
    refresh();
  }
  function line(c, r, print) {
    return `<div class="surgery-disposition">
 ${facts({ "Recovery review": r.review_id ? `#${r.review_id}` : "", ...Object.fromEntries(labels.map(([k, title]) => [title, r[k]])), "Follow-up date": r.follow_up_date, "Signed instructions": r.handout ? `#${r.handout.id} · ${r.handout.title} · ${r.handout.language}` : "", "Documentation gaps": r.exception })}
 ${r.questionnaire?.answers?.length ? `<p><b>Practice questions · v${r.questionnaire.version}</b></p>` + r.questionnaire.answers.map((a) => `<p>${esc(a.question)}<br><strong>${esc(a.response)}</strong></p>`).join("") : ""}
 ${!print && r.handout_id && !related("aftercare_letters").some((l) => l.id === r.handout_id && l.status === "signed" && l.patient_name === current().name) ? notice("The linked instructions changed. Review the current handout.") : ""}</div>`;
  }
  function summary(c, list) {
    const d = list.find((r) => r.action === "disposition");
    if (!d) return "";
    return `<section class="surgery-selection"><strong>${esc(outcomes[d.outcome])} · ${esc(fmt(d.at))} · ${esc(d.clinician)}</strong>${facts({ Destination: d.destination, "Follow-up": d.follow_up, "Follow-up date": d.follow_up_date, "Documentation gaps": d.exception })}</section>`;
  }
  action("surgery-disposition", (id, key) => {
    const c = find(id);
    if (!c) return;
    const d = effective(c).find((r) => r.action === "disposition");
    if ((key && d?.id === Number(key)) || (!key && !d)) edit(c, d);
  });
  extensions.disposition = {
    setup,
    line,
    summary,
    button: (c, r) => b("Correct disposition", `surgery-disposition:${c.id}:${r.id}`),
    tools: (c) =>
      c.timing.departure ? "" : b("Record disposition", `surgery-disposition:${c.id}`),
  };
})();
