"use strict";
(() => {
  const {
    role,
    section,
    button: b,
    action,
    dialog,
    select,
    notice,
    note,
    check,
    confirm,
    actions,
    byId: get,
    records: rows,
    facts,
    summary,
    requestId,
    paper,
    go,
  } = workspace;
  const T = "aftercare_templates",
    Q = "aftercare_prompts",
    L = "aftercare_letters",
    path = "aftercare/";
  const write = () => role("admin", "clinician"),
    read = () => write() || role("read_only");
  const root = (x) => x.root_id || x.id;
  const library = () => new Map(rows(T).map((t) => [root(t), t]));
  const live = () => [...library().values()].filter((x) => x.active);
  const myServices = () =>
    related("procedures")
      .filter((p) => p.status === "completed" && state.completion_days?.[p.id])
      .sort((a, z) => z.completed_at.localeCompare(a.completed_at));
  const pending = (q) => q.status === "pending";
  const follow = (x) => x.status === "signed" && x.follow_up && !x.followed_at;
  const currentLetter = (x) =>
    x.status === "signed" && x.patient_name === patient(x.patient_id)?.name;
  const caption = (p) =>
    [p.code, p.description, p.tooth ? `Tooth ${p.tooth}` : "", p.surfaces]
      .filter(Boolean)
      .join(" · ");
  const line = (main, sub) => `<strong>${esc(main)}</strong><small>${esc(sub)}</small>`;
  const onPatient = (k, id) => {
    const item = get(k, id);
    if (!item || item.patient_id !== patientId)
      throw Error("Check the selected chart and refresh.");
    return item;
  };
  function words(x) {
    return (
      field("title", "Handout title", "text", x?.title || "", "required maxlength=120") +
      field("language", "Language", "text", x?.language || "English", "required maxlength=48") +
      field(
        "body",
        "Patient instructions",
        "textarea",
        x?.body || "",
        "required maxlength=12000 rows=8",
      )
    );
  }
  const textBlock = (x) => `<div class="ac-text" dir="auto">${esc(x)}</div>`;
  function libraryEntry(t) {
    const versions = rows(T)
      .filter((v) => root(v) === root(t))
      .toReversed();
    return `<div class="ac-card"><div class="ac-heading"><div>${line(t.title, `${t.language} · Version ${t.version} · ${t.recorded_by.name}`)}</div>${badge(t.active ? "active" : "retired")}</div>
   <p>${t.codes.length ? esc(t.codes.join(" · ")) : "Manual selection only"}</p>
   <details class="ac-versions"><summary>Read wording & history (${versions.length})</summary>${versions.map((v) => `<h4>${esc(v.title)} · v${v.version}</h4><small>${esc([v.language, v.recorded_by.name, date(v.created_at), v.active ? "Published" : "Retired", v.codes.join(", ")].filter(Boolean).join(" · "))}</small>${textBlock(v.body)}`).join("")}</details>
   ${write() ? actions(b(t.active ? "Edit template" : "Restore template", `ac-template:${t.id}`), b("Copy for another language", `ac-template:${t.id}:copy`), t.active ? b("Retire", `ac-retire:${t.id}`) : "") : ""}</div>`;
  }
  function templates() {
    const items = [...library().values()].sort(
      (a, z) => Number(z.active) - Number(a.active) || a.title.localeCompare(z.title),
    );
    return `<div class="ac-page">${toolbar("Instruction templates", "Choose which completed procedures need a handout review.", actions(b("Open patient chart", "ac-chart"), write() ? b("New template", "ac-template", "") : ""))}
   ${panel("Practice handouts", `<div class="body">${notice("Use practice-approved wording and fictional data. Code matches create an item in Aftercare review. A clinician chooses what to sign and share.")}${items.length ? `<div class="ac-library">${items.map(libraryEntry).join("")}</div>` : `<p class="muted">No templates yet. You can also write individual instructions from the chart.</p>`}</div>`)}</div>`;
  }
  section("Manage", "Practice setup", "Instruction templates", templates, read);
  action("ac-chart", (id) => go("Chart", "Patient instructions", Number(id) || patientId));
  action("ac-templates", () => go("Manage", "Instruction templates"));
  action("ac-inbox", () => go("Inbox", "Aftercare review"));
  action("ac-template", (id, copy) => {
    const prev = get(T, id),
      source = copy ? null : prev,
      key = requestId();
    dialog(
      copy ? "Prepare a translation" : prev ? "Revise handout" : "New handout template",
      note(
        copy
          ? "Enter the translated text and its language, then review it with the practice before publishing."
          : "Use reusable text without patient names or other personal details. Changes apply to future copies.",
      ) +
        words(copy ? { title: prev.title, language: "", body: "" } : prev) +
        (copy
          ? `<details class="wide"><summary>Read original · ${esc(prev.language)}</summary>${textBlock(prev.body)}</details>`
          : "") +
        `<div class="wide">${field("codes", "Procedure codes (optional)", "text", (prev?.codes || []).join(", "), "maxlength=3150")}<small>Separate codes with commas. Leave blank for manual use.</small></div>` +
        confirm("I reviewed the wording, language and procedure codes for practice use."),
      (d) =>
        api(path + "templates", {
          title: d.title,
          language: d.language,
          body: d.body,
          codes: d.codes
            .split(",")
            .map((c) => c.trim())
            .filter(Boolean),
          root_id: source ? root(source) : null,
          prior_id: source?.id ?? null,
          active: true,
          request_id: key,
          confirm: !!d.confirm,
        }),
      "Publish template",
      true,
    );
  });
  action("ac-retire", (id) => {
    const t = get(T, id),
      key = requestId();
    dialog(
      "Retire template",
      note(
        `Retire “${t.title}” in ${t.language}. Signed copies stay in the chart. Review open items before dismissing them.`,
      ) + confirm("Retire this template for future visits."),
      (d) =>
        api(path + "templates", {
          title: t.title,
          language: t.language,
          body: t.body,
          codes: t.codes,
          active: false,
          root_id: root(t),
          prior_id: t.id,
          request_id: key,
          confirm: !!d.confirm,
        }),
      "Retire template",
    );
  });
  function reviewRow(q, all, versions) {
    const t = versions.get(q.root_id),
      service = get("procedures", q.procedure_id);
    return row([
      all ? line(patient(q.patient_id)?.name, q.service_date) : esc(q.service_date),
      line(q.code, service?.description || ""),
      line(
        t.title,
        `${t.language} · ${t.active ? `Version ${t.version}${t.id === q.template_id ? "" : " · Revised since visit"}` : "Retired"}`,
      ),
      all
        ? b("Open chart", `ac-chart:${q.patient_id}`)
        : write()
          ? actions(
              t.active ? b("Review & sign", `ac-compose:${q.id}`, "") : "",
              b("Dismiss", `ac-dismiss:${q.id}`),
            )
          : "Awaiting review",
    ]);
  }
  function reviewTable(list, all = false) {
    const versions = library();
    return list.length
      ? table(
          [all ? "Patient · date" : "Service date", "Procedure", "Suggested handout", "Review"],
          list.map((q) => reviewRow(q, all, versions)),
        )
      : `<div class="body muted">All matched procedures have been reviewed.</div>`;
  }
  function log(x) {
    const labels = {
      corrected: "Corrected",
      withdrawn: "Withdrawn",
      acknowledged: "Receipt confirmed",
      followed: "Follow-up recorded",
      handed: "Given in person",
      dismissed: "Dismissed",
    };
    return x.events
      .map(
        (e) =>
          `<div class="ac-event">${line(labels[e.action || e.status] || e.status, `${date(e.recorded_at)} · ${e.recorded_by.name}`)}${e.note ? `<p>${esc(e.note)}</p>` : ""}</div>`,
      )
      .join("");
  }
  const progress = (x) =>
    [
      x.handed_at ? "Given in person" : "",
      x.acknowledged_at ? "Receipt confirmed" : "",
      x.followed_at ? "Followed up" : follow(x) ? `Follow-up ${x.follow_up}` : "",
    ]
      .filter(Boolean)
      .join(" · ") || "No delivery recorded";
  function history(x) {
    const active = x.status === "signed",
      available = currentLetter(x),
      t = get(T, x.template_id);
    return `<div class="ac-card ac-letter">
    <div class="ac-heading"><div>${line(`${x.title} · #${x.id}`, `${x.service_date} · ${x.language} · ${x.provider}`)}</div>${badge(x.status)}</div>
    <p class="ac-progress">${esc(progress(x))}</p>
    ${active && !available ? notice("Patient name changed. Review before issuing a corrected copy.") : ""}
    <details><summary>Read signed text & activity</summary>${textBlock(x.body)}
    ${facts({ Signed: date(x.created_at), "Original name": x.patient_name, Template: t ? `${t.title} · v${t.version}` : "", Corrects: x.previous_id ? `#${x.previous_id}` : "", Replacement: x.replacement_id ? `#${x.replacement_id}` : "", Reason: x.reason, "Follow-up": x.follow_up })}
    ${x.services.map((p) => `<p>#${p.procedure_id} · ${esc(caption(p))}</p>`).join("")}${log(x)}</details>
    ${write() && active ? actions(available ? b("Print handout", `ac-print:${x.id}`) : "", available ? b("Share by pass", `make-pass:::${x.id}`) : "", available ? b("Record handoff", `ac-event:${x.id}:handed`) : "", follow(x) ? b("Record follow-up", `ac-event:${x.id}:followed`, "") : "", b("Correct", `ac-correct:${x.id}`), b("Withdraw", `ac-event:${x.id}:withdrawn`)) : ""}</div>`;
  }
  function chart() {
    const p = current();
    if (!p) return notice("Choose a patient.");
    const items = related(L).toReversed(),
      q = related(Q).toReversed(),
      open = q.filter(pending),
      dismissed = q.filter((x) => x.status === "dismissed"),
      visits = myServices();
    return `<div class="ac-page">${toolbar("Patient instructions", `${esc(p.name)} · Completed care`, actions(b("All reviews", "ac-inbox"), b("Templates", "ac-templates"), write() && visits.length ? b("Write instructions", "ac-compose", "") : ""))}
    ${!visits.length ? notice("Completed procedures will appear here. Templates can suggest a handout for review.") : ""}
    ${open.length ? panel(`Review suggested handouts · ${open.length}`, reviewTable(open)) : ""}
    ${panel("Signed instructions", `<div class="body">${items.map(history).join("") || `<p class="muted">No signed handouts for this patient.</p>`}</div>`)}
    ${dismissed.length ? panel("Dismissed suggestions", `<div class="body">${dismissed.map((x) => `<h4>${esc(`${x.service_date} · ${x.code} · ${get(T, x.template_id).title}`)}</h4>${log(x)}`).join("")}</div>`) : ""}</div>`;
  }
  section("Chart", "Chart & history", "Patient instructions", chart, read);
  function inbox() {
    const open = rows(Q).filter(pending),
      ordered = rows(L)
        .filter(follow)
        .sort((a, z) => a.follow_up.localeCompare(z.follow_up)),
      unconfirmed = rows(L).filter(
        (x) => x.status === "signed" && !x.handed_at && !x.acknowledged_at,
      );
    const list = (items, byDue = false) =>
      items.length
        ? table(
            ["Patient", "Handout", byDue ? "Follow-up" : "Service date", "Review"],
            items.map((x) =>
              row([
                line(patient(x.patient_id)?.name, x.provider),
                line(x.title, x.language),
                byDue
                  ? esc(x.follow_up) + (x.follow_up < localDate() ? " · Overdue" : "")
                  : esc(x.service_date),
                b("Open chart", `ac-chart:${x.patient_id}`),
              ]),
            ),
          )
        : `<div class="body muted">No items awaiting review.</div>`;
    return `<div class="ac-page">${toolbar("Aftercare review", "Completed procedures, signed handouts and practice follow-ups.", actions(b("Templates", "ac-templates"), b("Refresh", "refresh")))}
    ${summary([
      ["To review", open.length, "Matched procedures"],
      ["Delivery unconfirmed", unconfirmed.length, "No handoff or receipt"],
      [
        "Due by today",
        ordered.filter((x) => x.follow_up <= localDate()).length,
        "Staff follow-ups",
      ],
      ["Upcoming", ordered.filter((x) => x.follow_up > localDate()).length, "Staff follow-ups"],
    ])}
    ${panel("Suggested handouts", reviewTable(open, true))}
    ${panel("Follow-up list", list(ordered, true))}
    ${panel("Awaiting handoff or receipt", list(unconfirmed))}</div>`;
  }
  section("Inbox", "Team tasks", "Aftercare review", inbox, read);
  function prepare(q, prior) {
    const services = myServices(),
      days = [...new Set(services.map((p) => state.completion_days[p.id]))],
      p = current(),
      key = requestId();
    const initial = prior?.service_date || q?.service_date || days[0],
      initialTemplate = q && library().get(q.root_id);
    if (
      !initial ||
      (q && (!pending(q) || !initialTemplate?.active)) ||
      (prior && prior.status !== "signed")
    )
      throw Error("Refresh to review the current patient and completed procedures.");
    const templates = live(),
      selected = prior?.procedure_ids || (q ? [q.procedure_id] : []),
      content = prior || initialTemplate;
    function checks(day) {
      const records = services.filter((x) => state.completion_days[x.id] === day);
      return records
        .map((s) =>
          check(
            "service_" + s.id,
            `#${s.id} · ${caption(s)}`,
            selected.includes(s.id) || (!selected.length && records.length === 1) ? "checked" : "",
          ),
        )
        .join("");
    }
    dialog(
      `${prior ? "Correct instructions" : "Prepare instructions"} · ${p.name}`,
      (prior
        ? note(
            `Correct #${prior.id} for ${prior.service_date}. The prior copy will leave the portal. Give the patient a new copy and review any pending follow-up.`,
          ) +
          `<div class="wide">${prior.services.map((s) => `<p>${esc(caption(s))}</p>`).join("")}</div>`
        : select("day", "Service date", days, initial, q ? "disabled" : "") +
          select(
            "template",
            "Use handout template",
            [
              ["", "Write from scratch"],
              ...templates.map((t) => [t.id, `${t.title} · ${t.language} · v${t.version}`]),
            ],
            initialTemplate?.id || "",
            q ? "disabled" : "",
          ) +
          `<div class="wide"><strong>Completed procedures</strong><div class="ac-procedures" id="ac-services">${checks(initial)}</div><small>Matching open suggestions for these procedures will close when you sign.</small></div>`) +
        words(content) +
        field(
          "follow",
          "Staff follow-up (optional)",
          "date",
          prior && !prior.followed_at ? prior.follow_up : "",
          `min="${initial}"`,
        ) +
        (prior
          ? field("reason", "Reason for correction", "text", "", "required maxlength=500")
          : "") +
        note(
          "The patient copy includes the title, language, instructions, service date and signer. Follow-up details and internal comments stay in the chart.",
        ) +
        confirm(`I reviewed the completed care and sign these instructions for ${p.name}.`),
      (data) => {
        const service_date = prior?.service_date || q?.service_date || data.day;
        const template = initialTemplate || templates.find((t) => t.id === Number(data.template));
        const procedure_ids =
          prior?.procedure_ids ||
          services
            .filter((s) => data["service_" + s.id] && state.completion_days[s.id] === service_date)
            .map((s) => s.id);
        if (!procedure_ids.length || (q && !procedure_ids.includes(q.procedure_id)))
          throw Error("Choose the completed procedures for this review.");
        const prompt_ids = template
          ? related(Q)
              .filter(
                (item) =>
                  pending(item) &&
                  procedure_ids.includes(item.procedure_id) &&
                  item.root_id === root(template),
              )
              .map((item) => item.id)
          : [];
        return api(path + "sign", {
          patient_id: p.id,
          patient_name: p.name,
          title: data.title,
          language: data.language,
          body: data.body,
          service_date,
          procedure_ids,
          template_id: template?.id || null,
          prompt_ids,
          follow_up: data.follow,
          previous_id: prior?.id ?? null,
          previous_revision: prior?.revision ?? null,
          reason: data.reason || "",
          request_id: key,
          confirm: !!data.confirm,
        });
      },
      "Sign instructions",
      true,
    );
    const form = $("#form").elements;
    // A new change needs a fresh confirmation, including corrections and suggested text.
    const recheck = () => {
      form.confirm.checked = false;
    };
    for (const input of [
      form.title,
      form.language,
      form.body,
      form.reason,
      form.follow,
      $("#ac-services"),
    ]) {
      input?.addEventListener("input", recheck);
    }
    if (prior || q) return;
    form.day.onchange = () => {
      $("#ac-services").innerHTML = checks(form.day.value);
      form.follow.min = form.day.value;
      form.confirm.checked = false;
    };
    let last = "",
      changed = false;
    const update = () => {
      changed = true;
      form.confirm.checked = false;
    };
    for (const field of ["title", "language", "body"]) form[field].oninput = update;
    form.template.onchange = () => {
      if (changed && !window.confirm("Replace your edited text with the selected starting text?")) {
        form.template.value = last;
        return;
      }
      const t = templates.find((t) => t.id === Number(form.template.value));
      form.title.value = t?.title || "";
      form.language.value = t?.language || "English";
      form.body.value = t?.body || "";
      form.confirm.checked = false;
      last = form.template.value;
      changed = false;
    };
  }
  action("ac-compose", (id) => prepare(id ? onPatient(Q, id) : null, null));
  action("ac-correct", (id) => prepare(null, onPatient(L, id)));
  action("ac-dismiss", (id) => {
    const q = onPatient(Q, id);
    dialog(
      "Dismiss suggestion",
      note(`${current().name} · ${q.service_date} · ${q.code} · ${get(T, q.template_id).title}`) +
        field("note", "Reason for dismissal", "text", "", "required maxlength=500") +
        confirm("Close only this handout suggestion."),
      (d) =>
        api(path + "dismiss/" + id, {
          patient_id: q.patient_id,
          revision: q.revision,
          note: d.note,
          confirm: !!d.confirm,
        }),
      "Dismiss suggestion",
    );
  });
  action("ac-event", (id, action) => {
    const l = onPatient(L, id),
      [title, label, description] = {
        handed: [
          "Record handoff",
          "Handoff details",
          "I gave the patient a copy of these instructions.",
        ],
        withdrawn: [
          "Withdraw instructions",
          "Withdrawal reason",
          "Remove access to this handout and close any pending follow-up. I will arrange a correction if needed.",
        ],
        followed: [
          "Record follow-up",
          "Outcome",
          "I completed this follow-up and checked any remaining needs.",
        ],
      }[action];
    dialog(
      title,
      note(`${current().name} · ${l.title} · ${l.service_date} · #${l.id}`) +
        field("note", label, "text", "", "required maxlength=500") +
        confirm(description),
      (d) =>
        api(path + "letters/" + id, {
          patient_id: l.patient_id,
          revision: l.revision,
          action,
          note: d.note,
          confirm: !!d.confirm,
        }),
      title,
    );
  });
  action("ac-print", async (id) => {
    const x = onPatient(L, id),
      epoch = window.enamelSessionEpoch;
    const sheet = await api(path + "copy/" + id, {
      patient_id: x.patient_id,
      revision: x.revision,
    });
    if (epoch !== window.enamelSessionEpoch || patientId !== x.patient_id || tab !== "Chart")
      return;
    paper(
      "Patient instructions",
      `<article class="ac-paper">
    <div class="ac-byline">Visit instructions · ${esc(sheet.language)} · #${sheet.id}</div><h2 dir="auto">${esc(sheet.title)}</h2>
    <p>${esc(sheet.patient_name)} · Visit ${esc(sheet.service_date)}</p>
    ${textBlock(sheet.body)}
    <p class="ac-signature">Signed by ${esc(sheet.provider)} · ${esc(date(sheet.created_at))}<br>Fictional practice · Demonstration copy</p></article>`,
    );
  });
})();
