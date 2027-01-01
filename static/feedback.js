"use strict";
(() => {
  const {
    role,
    action,
    section,
    go,
    button: b,
    actions,
    records,
    byId,
    dialog,
    select,
    notice,
    note,
    confirm,
    check,
    summary,
    requestId,
    remote,
    paper,
    download,
  } = workspace;
  const model = surveyModel,
    versions = "survey_versions",
    forms = "Patient surveys",
    desk = "Survey passes",
    report = "Survey results";
  const admin = () => role("admin"),
    front = () => role("admin", "receptionist"),
    index = () => [...new Map(records(versions).map((f) => [f.survey_id || f.id, f])).values()];
  let active = 0,
    work = null;
  const preset = () => [
    { prompt: "How satisfied were you with your visit?", kind: "rating", required: true },
    { prompt: "How likely are you to recommend this practice?", kind: "recommend", required: true },
    {
      prompt: "Which parts of the visit went well?",
      kind: "multiple",
      required: false,
      options: [
        "Making an appointment",
        "Welcome and check-in",
        "Time with the care team",
        "Checkout",
      ],
    },
    {
      prompt: "Is there anything you would like the team to know?",
      kind: "comment",
      required: false,
    },
  ];
  const version = (f) => `${f.name} · v${f.number}`;
  const info = (f) =>
    `<div class="sv-intro"><b>${esc(f.name)}</b><p>${esc(f.intro)}</p><small>${esc(model.modes[f.mode])}</small></div>`;
  const description = (f) =>
    `<strong>${esc(f.name)}</strong><small>Version ${f.number} · ${f.questions.length} questions</small>`;
  const templateRows = (list, current) =>
    list.length
      ? table(
          ["Survey", "Storage", "Status", "Reviewed", "Options"],
          list.map((f) =>
            row([
              description(f),
              esc(model.modes[f.mode]),
              badge(f.status),
              `${esc(f.recorded_by.name)}<small>${esc(new Date(f.created_at).toLocaleString())}</small><p>${esc(f.note)}</p>`,
              actions(
                b("Preview", "sv-preview:" + f.id),
                b("Duplicate", "sv-copy:" + f.id),
                current ? b(f.status === "retired" ? "Restore" : "Edit", "sv-edit:" + f.id) : "",
                current && f.status !== "retired" ? b("Retire", "sv-retire:" + f.id) : "",
                f.status === "published" ? b("Results", "sv-results:" + f.id) : "",
              ),
            ]),
          ),
        )
      : notice("Create your first survey or use a starter.");
  function templates() {
    const current = index(),
      past = records(versions)
        .filter((r) => !current.some((f) => f.id === r.id))
        .reverse();
    return `<div class="sv">${toolbar(forms, "Choose visit-linked feedback or aggregate counts without a chart link.", actions(b("Invitation rules", "si-open"), b("Survey passes", "sv-release"), b("Use visit starter", "sv-starter"), b("New survey", "sv-new", "")))}
  ${panel("Current versions", templateRows(current, true))}
  ${past.length ? `<details class="sv-prior"><summary>Earlier versions · ${past.length}</summary>${templateRows(past, false)}</details>` : ""}</div>`;
  }
  section("Manage", "Practice setup", forms, templates, admin);
  function fieldRow(q, i, n) {
    const choice = ["multiple", "choice"].includes(q.kind);
    return `<fieldset class="sv-q" data-kind="${i}"><legend>Question ${i + 1}</legend>
  <div class="sv-edit">${field("prompt_" + i, "Question " + (i + 1), "text", q.prompt, "required maxlength=300")}
  ${select("kind_" + i, "Answer type", Object.entries(model.kinds), q.kind)}
  <label class="sv-choices" ${choice ? "" : "hidden"}>Choices · one per line<textarea name="options_${i}" rows="4" ${choice ? "required" : "disabled"}>${esc(q.options?.join("\n") || "")}</textarea></label></div>
  <div class="sv-q-footer">${check("required_" + i, "Required", q.required ? "checked" : "")}${actions(i ? b("Move up", "sv-swap:" + i + ":-1") : "", i < n - 1 ? b("Move down", "sv-swap:" + i + ":1") : "", n > 1 ? b("Remove", "sv-remove:" + i) : "")}</div></fieldset>`;
  }
  const readQuestions = () =>
    Array.from(document.querySelectorAll("#sv-builder .sv-q"), (node, i) => {
      const val = (k) => node.querySelector(`[name="${k}_${i}"]`);
      const kind = val("kind").value;
      return {
        prompt: val("prompt").value,
        kind,
        required: val("required").checked,
        ...(["choice", "multiple"].includes(kind)
          ? {
              options: val("options")
                .value.split(/\r?\n/)
                .map((s) => s.trim())
                .filter(Boolean),
            }
          : {}),
      };
    });
  function questions(list, focus = -1) {
    const host = $("#sv-builder");
    host.innerHTML = list.map((q, i) => fieldRow(q, i, list.length)).join("");
    $("#sv-add").hidden = list.length >= 15;
    if (focus >= 0) host.querySelector(`[name=prompt_${focus}]`).focus();
  }
  const blank = () => ({ prompt: "", kind: "rating", required: true });
  function editor(f, copy = false, start = false) {
    const prior = f && !copy ? f : null,
      req = requestId(),
      name = start ? "Visit feedback" : copy ? "" : f?.name;
    const q = start ? preset() : f?.questions || [blank()];
    dialog(
      prior ? "Revise survey" : copy ? "Duplicate survey" : "New survey",
      field("name", "Survey name", "text", name || "", "required maxlength=100") +
        (prior
          ? note(model.modes[f.mode])
          : select("mode", "Response storage", Object.entries(model.modes), f?.mode || "visit")) +
        note(
          "Linked feedback includes the patient's identity and completed visit. Aggregate surveys store counts only and cannot include comments. Use fictional details. Storage cannot change between versions.",
        ) +
        field("intro", "Introduction", "textarea", f?.intro || "", "maxlength=1200") +
        `<div id="sv-builder" class="wide"></div><div class="wide actions">${b("Add question", "sv-add", "secondary", 'id="sv-add"')}${b("Preview questions", "sv-check")}</div><div id="sv-preview" class="wide" hidden></div>` +
        select(
          "status",
          "Save as",
          [
            ...(!prior || prior.status === "draft" ? [["draft", "Draft"]] : []),
            ["published", "Published"],
          ],
          prior?.status === "draft" ? "draft" : "published",
        ) +
        field("note", "Internal version note", "text", "", "required") +
        confirm("I checked the form. Saving a revision ends open passes for the earlier version."),
      (values) =>
        api("feedback/edition", {
          last_id: prior?.id || null,
          name: values.name,
          mode: prior?.mode || values.mode,
          intro: values.intro,
          questions: readQuestions(),
          status: values.status,
          note: values.note,
          request_id: req,
          confirm: !!values.confirm,
        }),
      "Save survey",
      true,
    );
    questions(q);
  }
  function update() {
    const p = $("#sv-preview");
    if (p) {
      p.hidden = true;
      p.replaceChildren();
    }
  }
  document.addEventListener("input", (e) => {
    if (e.target.closest("#sv-builder")) update();
  });
  document.addEventListener("change", (e) => {
    const area = e.target.closest("#sv-builder .sv-q");
    if (!area || !e.target.name.startsWith("kind_")) return;
    const box = area.querySelector(".sv-choices");
    const selected = ["choice", "multiple"].includes(e.target.value);
    box.hidden = !selected;
    box.querySelector("textarea").disabled = !selected;
    box.querySelector("textarea").required = selected;
  });
  action("sv-check", () => {
    const el = $("#sv-preview");
    el.innerHTML = model.fields({ questions: readQuestions() }, true);
    el.hidden = false;
    el.scrollIntoView({ block: "nearest" });
  });
  action("sv-add", () => {
    const q = readQuestions();
    if (q.length >= 15) return;
    update();
    questions([...q, blank()], q.length);
  });
  action("sv-remove", (i) => {
    const q = readQuestions();
    q.splice(+i, 1);
    update();
    questions(q, Math.min(+i, q.length - 1));
  });
  action("sv-swap", (i, n) => {
    const q = readQuestions();
    const j = +i + Number(n);
    [q[i], q[j]] = [q[j], q[i]];
    update();
    questions(q, j);
  });
  action("sv-new", () => editor());
  action("sv-starter", () => editor(null, false, true));
  action("sv-copy", (id) => editor(byId(versions, id), true));
  action("sv-edit", (id) => editor(byId(versions, id)));
  action("sv-preview", (id) => {
    const f = byId(versions, id);
    dialog(
      "Survey preview",
      `<div class="wide sv-preview">${info(f)}${model.fields(f, true)}</div>`,
      () => ({ skipReload: true }),
      "Done",
      true,
    );
  });
  action("sv-retire", (id) => {
    const f = byId(versions, id),
      req = requestId();
    dialog(
      "Retire survey",
      note(version(f)) +
        field("note", "Reason", "textarea", "", "required") +
        confirm("Retire this survey and end its active passes."),
      (d) =>
        api("feedback/edition", {
          last_id: f.id,
          name: f.name,
          mode: f.mode,
          intro: f.intro,
          questions: f.questions,
          status: "retired",
          note: d.note,
          request_id: req,
          confirm: !!d.confirm,
        }),
      "Retire survey",
    );
  });
  action("sv-release", () => go("Inbox", desk));
  action("sv-manage", () => go("Manage", forms));
  action("sv-results", (id) => {
    query = emptyFilters();
    active = +id || 0;
    go("Reports", report);
  });
  function appointments(f, s) {
    return records("appointments")
      .filter(
        (a) =>
          a.status === "completed" &&
          !s.stopped.includes(a.patient_id) &&
          a.start.slice(0, 10) <= localDate() &&
          ["active", "prospective"].includes(patient(a.patient_id)?.status) &&
          !s.answered.some((x) => x.survey_id === f.survey_id && a.id === x.appointment_id) &&
          !s.passes.some((x) => x.edition_id === f.edition_id && a.id === x.appointment_id),
      )
      .sort(
        (a, b) =>
          Number(b.patient_id === patientId) - Number(a.patient_id === patientId) ||
          b.start.localeCompare(a.start),
      );
  }
  const visitName = (a) =>
    `${patient(a.patient_id)?.name} · ${a.start.slice(0, 16).replace("T", " ")} · ${a.provider} · ${a.operatory}`;
  function handoff(s) {
    work = s;
    const offers = s.surveys.map((f) => {
      const linked = f.mode === "visit",
        n = linked ? appointments(f, s).length : 0;
      return row([
        description(f),
        esc(model.modes[f.mode]),
        linked ? `${n} eligible visit${n === 1 ? "" : "s"}` : "A single response per pass",
        !linked || n
          ? b("Issue survey pass", "sv-issue:" + f.edition_id, "")
          : badge("No visits available"),
      ]);
    });
    const open = s.passes.map((p) => {
      const f = s.surveys.find((q) => p.edition_id === q.edition_id),
        a = byId("appointments", p.appointment_id);
      return row([
        esc(f ? version(f) : "Expired version"),
        a ? esc(visitName(a)) : "Aggregate only",
        badge(p.active ? "In progress" : "Unused"),
        esc(new Date(p.expires * 1000).toLocaleTimeString()),
        admin() || p.issued_by === window.enamelStaff.id
          ? b("End pass", "sv-end:" + p.reference)
          : "Issuer only",
      ]);
    });
    return (
      panel(
        "Published surveys",
        offers.length
          ? table(["Survey", "Response storage", "Availability", "Pass"], offers)
          : notice("An administrator can publish a questionnaire in Manage → Patient surveys."),
      ) +
      panel(
        "Open survey passes",
        open.length
          ? table(["Survey", "Visit", "Status", "Expires", "Access"], open)
          : notice("No passes are waiting or in use."),
      )
    );
  }
  function deskView() {
    return `<div class="sv">${toolbar(desk, "Offer voluntary feedback at checkout. The pass opens one survey for up to 15 minutes.", actions(admin() ? b("Invitation rules", "si-open") : "", admin() ? b("Manage surveys", "sv-manage") : "", admin() ? b("View results", "sv-results") : "", b("Reload passes", "sv-release")))}${remote("feedback/work", handoff)}</div>`;
  }
  section("Inbox", "Team tasks", desk, deskView, front);
  action("sv-issue", (id) => {
    const f = work?.surveys.find((r) => r.edition_id === +id);
    if (!f) throw Error("Refresh the survey passes.");
    const linked = f.mode === "visit",
      list = linked ? appointments(f, work) : [];
    const epoch = window.enamelSessionEpoch;
    dialog(
      "Issue survey pass",
      `<div class="wide">${info(f)}</div>` +
        (linked
          ? `<div class="wide">${select("appointment_id", "Completed visit", [["", "Choose a completed visit"], ...list.map((a) => [a.id, visitName(a)])], "", "required")}</div>`
          : "") +
        note(
          linked
            ? "Only administrators see responses. One answer is allowed per visit across versions of this survey."
            : "The practice stores option counts only. Small numbers or timing could still reveal an answer.",
        ) +
        `<details class="wide sv-preview"><summary>Review questions</summary>${model.fields(f, true)}</details>` +
        confirm(
          linked
            ? "I verified the visit and explained that answers will be linked to this patient."
            : "I explained that the survey only keeps counts and is voluntary.",
        ),
      async (d) => {
        const a = list.find((r) => r.id === +d.appointment_id);
        if (linked && !a) throw Error("Choose a completed visit.");
        const result = await api("feedback/issue", {
          edition_id: f.edition_id,
          confirm: !!d.confirm,
          ...(a
            ? {
                appointment_id: a.id,
                patient_id: a.patient_id,
                start: a.start,
                name: patient(a.patient_id).name,
              }
            : {}),
        });
        if (epoch === window.enamelSessionEpoch && $("#dialog").open) {
          $("#dialog").close();
          window.enamelPresentPass({
            ...result,
            feedback: true,
            label: version(f),
            expires_at: result.expires * 1000,
          });
        }
      },
      "Create pass",
      true,
    );
  });
  action("sv-end", (reference) =>
    dialog(
      "End survey pass",
      note(
        "Ending this pass removes access, including a survey in progress. Submitted feedback stays on file.",
      ) + confirm("End this pass now."),
      (d) => api("feedback/end", { reference, confirm: !!d.confirm }),
      "End survey pass",
    ),
  );
  window.enamelFeedbackPass = (
    result,
  ) => `<div class="body"><h2 id="pass-heading">Survey pass</h2><p>${esc(result.label)} · Enter by ${esc(new Date(result.expires_at).toLocaleTimeString())}</p>
 <label>One-time survey pass<input readonly autocomplete="off" value="${esc(result.pass)}"></label><p id="pass-help" role="status">Copy the pass and sign out before handing over the device. Use fictional feedback only.</p>${actions(b("Copy pass", "copy-pass", ""), b("Sign out & open survey", "open-kiosk:feedback"), b("Done", "close-pass"))}</div>`;
  const emptyFilters = () => ({ from: "", through: "", provider: "", follow: false });
  let query = emptyFilters();
  const score = (x) => (x === null ? "—" : Number(x.toFixed(1)).toLocaleString());
  const percent = (x) => (x === null ? "—" : score(x) + "%");
  const linkedResponses = (f) => records("visit_feedback").filter((r) => r.edition_id === f.id);
  function read(f) {
    const entries = linkedResponses(f)
      .filter(
        (r) =>
          (!query.from || r.visit_date >= query.from) &&
          (!query.through || r.visit_date <= query.through) &&
          (!query.provider || r.provider === query.provider) &&
          (!query.follow || r.followup),
      )
      .reverse();
    const tally = records("unlinked_feedback").find((r) => r.edition_id === f.id);
    return { entries, ...model.analyze(f, entries, tally) };
  }
  function reportBody(f, parts, print = false) {
    const { entries, rows, total, ratings, satisfaction, recommendations, nps } = parts,
      isVisit = f.mode === "visit";
    const detail = rows
      .map((r, i) => {
        const { q, answered, counts } = r,
          labels = model.options(q);
        const extra =
          q.kind === "recommend"
            ? ` · Promoters ${r.promoters} · Passives ${r.passives} · Detractors ${r.detractors}`
            : q.kind === "rating"
              ? ` · ${r.satisfied} satisfied`
              : "";
        const labelsList = counts
          .map(
            (c, j) =>
              `<div class="sv-bar"><span>${esc(labels[j])}</span><meter max="${answered || 1}" min="0" value="${c}" aria-label="${esc(labels[j])}"></meter><span>${c} · ${percent(answered ? (c * 100) / answered : null)}</span></div>`,
          )
          .join("");
        return `<div class="sv-result"><h3>${i + 1}. ${esc(q.prompt)}</h3><p>${answered} answered · ${total - answered} skipped${extra}</p>
     ${q.kind === "multiple" ? "<small>More than one choice allowed</small>" : ""}${labelsList}</div>`;
      })
      .join("");
    const header = summary([
      ["Responses", total, isVisit ? "Completed visits" : "Aggregate only"],
      [
        "Satisfied",
        percent(satisfaction),
        `${ratings} ${ratings === 1 ? "rating" : "ratings"} · 4 or 5`,
      ],
      [
        "Net Promoter Score",
        score(nps),
        `${recommendations} ${recommendations === 1 ? "answer" : "answers"}`,
      ],
      isVisit
        ? ["Follow-up requested", entries.filter((r) => r.followup).length, "Responses"]
        : ["Questions", rows.length, "No individual records"],
    ]);
    const foot = `<p class="sv-caption">Satisfaction counts ratings of 4 or 5 out of all answered 1–5 ratings. Net Promoter Score is the percentage choosing 9–10 minus the percentage choosing 0–6 on the recommendation question. A dash means no answers.</p>`;
    const charts = `<div class="sv-charts">${detail}</div>`;
    if (print)
      return `<article class="sv"><h1>${esc(version(f))}</h1><p>${esc(scope(f))}</p>${header}${charts}${foot}</article>`;
    const responses = isVisit
      ? panel(
          "Visit responses",
          entries.length
            ? table(
                ["Visit date", "Patient", "Provider", "Follow-up", "Answers"],
                entries.map((r) =>
                  row([
                    esc(r.visit_date),
                    person(patient(r.patient_id)),
                    esc(r.provider),
                    r.followup ? badge("Requested") : "—",
                    b("Read response", "sv-show:" + r.id),
                  ]),
                ),
              )
            : notice("No responses for these filters."),
          entries.length ? b("Export visit responses", "sv-extract") : "",
        )
      : "";
    return `${header}${charts}${foot}${responses}`;
  }
  const scope = (f) =>
    f.mode === "visit"
      ? `${query.from || "First visit"} through ${query.through || "today"} · ${query.provider || "All providers"} · ${query.follow ? "Follow-up requested" : "All responses"}`
      : "All-time counts for this version · No visit or chart link";
  const published = () =>
    records(versions)
      .filter((r) => r.status === "published")
      .reverse();
  const chosen = () => published().find((r) => r.id === active) || published()[0];
  function results() {
    const f = chosen();
    const head = toolbar(
      report,
      "Each version is reported separately. Summary printouts and counts omit names and individual responses.",
      actions(
        b("Review requests", "fr-open"),
        b("Manage surveys", "sv-manage"),
        b("Survey passes", "sv-release"),
      ),
    );
    if (!f) return head + notice("Publish a survey to begin.");
    const providers = [...new Set(linkedResponses(f).map((r) => r.provider))].sort();
    const filters =
      select(
        "sv_version",
        "Survey version",
        published().map((item) => [item.id, version(item)]),
        f.id,
      ) +
      (f.mode === "visit"
        ? field("sv_from", "Visit from", "date", query.from) +
          field("sv_through", "Through", "date", query.through) +
          select("sv_provider", "Provider", [["", "All providers"], ...providers], query.provider) +
          check("sv_follow", "Only follow-up requests", query.follow ? "checked" : "")
        : "");
    return `<div class="sv">${head}<div class="rcm-filters" id="sv-filter">${filters}${b("Apply filters", "sv-apply", "")}${b("Reset filters", "sv-reset")}</div>
    ${toolbar(esc(version(f)), esc(scope(f)), actions(b("Print summary", "sv-print"), b("Export counts", "sv-download")))}${reportBody(f, read(f))}</div>`;
  }
  section("Reports", "Practice reports", report, results, admin);
  function filter(reset) {
    const get = (k) => document.querySelector('#sv-filter [name="sv_' + k + '"]');
    const form = +get("version").value;
    const updated =
      reset || form !== chosen().id || !get("from")
        ? emptyFilters()
        : {
            from: get("from").value,
            through: get("through").value,
            provider: get("provider").value,
            follow: get("follow").checked,
          };
    if (updated.from && updated.through && updated.from > updated.through)
      throw Error("Enter an ordered visit date range.");
    active = form;
    query = updated;
    render();
  }
  document.addEventListener("change", (e) => {
    if (e.target.matches('#sv-filter [name="sv_version"]')) filter(true);
  });
  action("sv-apply", () => filter(false));
  action("sv-reset", () => filter(true));
  action("sv-print", () => {
    const f = chosen();
    paper("Survey summary", reportBody(f, read(f), true));
  });
  action("sv-extract", () => {
    const f = chosen();
    window.enamelFeedbackReview.release(f, read(f).entries);
  });
  action("sv-download", () => {
    const f = chosen(),
      r = read(f);
    const lines = r.rows.flatMap(({ q, counts, answered }) =>
      q.kind === "comment"
        ? [[q.prompt, "Comment count", answered, answered]]
        : model.options(q).map((label, j) => [q.prompt, label, counts[j], answered]),
    );
    return download(
      "survey-" + f.id,
      [
        [
          "Survey",
          "Scope",
          "Responses",
          "Satisfied percent",
          "Net Promoter Score",
          "Question",
          "Answer",
          "Count",
          "Answered",
        ],
        ...lines.map((line) => [version(f), scope(f), r.total, r.satisfaction, r.nps, ...line]),
      ],
      "csv",
    );
  });
  function response(r) {
    const f = byId(versions, r.edition_id);
    return (
      `<div class="wide sv-answer"><h3>${esc(version(f))}</h3><p>${esc(patient(r.patient_id)?.name)} · ${esc(r.visit_date)} · ${esc(r.provider)}</p><p>${r.followup ? "Follow-up requested" : "No follow-up requested"}</p>` +
      f.questions
        .map(
          (q, i) =>
            `<div><strong>${esc(q.prompt)}</strong><p>${esc(model.display(q, r.answers[i]))}</p></div>`,
        )
        .join("") +
      "</div>"
    );
  }
  action("sv-show", (id) =>
    dialog(
      "Visit feedback",
      response(byId("visit_feedback", id)),
      () => ({ skipReload: true }),
      "Done",
      true,
    ),
  );
  window.addEventListener("enamel-logout", () => {
    work = null;
    active = 0;
    query = emptyFilters();
  });
  window.enamelFeedback = { version, response, info, forms, desk, report };
})();
