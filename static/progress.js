"use strict";
(() => {
  const {
    role,
    records: rows,
    byId: get,
    section,
    button: b,
    action,
    go,
    dialog,
    select,
    paper,
    confirm,
    note,
    notice,
    check,
    requestId,
    actions,
    summary,
  } = workspace;
  const links = window.enamelNoteSites,
    model = noteSitesModel;
  const clinical = () => role("admin", "clinician", "read_only"),
    canWrite = () => role("admin", "clinician");
  const own = (d) => canWrite() && d.assignee.id === window.enamelStaff.id;
  const staff = (id) =>
    rows("team")
      .filter((s) => s.id !== id && ["admin", "clinician"].includes(s.role))
      .map((s) => [s.id, s.name]);
  const draftOf = (id) => related("note_drafts").find((v) => v.id === +id),
    signed = (id) => related("signed_notes").find((v) => v.id === +id);
  const entries = (id) => rows("note_endorsements").filter((e) => e.signed_note_id === +id);
  function pending(n) {
    return entries(n.id).reduce(
      (owner, e) => (e.action === "cosign" ? null : e.action === "reassign" ? e.reviewer : owner),
      n.reviewer,
    );
  }
  const currentTemplates = () => {
    const list = rows("progress_templates"),
      superseded = new Set(list.map((t) => t.previous_id));
    return list.filter((t) => t.active && !superseded.has(t.id));
  };
  const templateName = (id) => {
    const t = get("progress_templates", id);
    return t ? `${t.name} · v${t.version}` : "Free text";
  };
  const visitLabel = (a) => `${a.start.replace("T", " ")} · ${a.provider} · ${a.reason}`;
  const itemLabel = (p) =>
    `#${p.id} · ${p.code} · ${p.description}${p.tooth ? ` · Tooth ${p.tooth} ${p.surfaces || ""}` : ""} · ${p.status}`;
  const line = (s) => `<p class="pn-body">${esc(s)}</p>`;
  const by = (o) =>
    `${esc(o?.recorded_by?.name || "Staff")} · ${esc(date(o.created_at || o.recorded_at))}`;
  const itemContext = (c) =>
    (c.visit ? `<p class="muted">${esc(visitLabel(c.visit))}</p>` : "") +
    (c.services.length
      ? `<ul class="pn-services">${c.services.map((p) => `<li>${esc(itemLabel(p))}</li>`).join("")}</ul>`
      : "");
  const unsaved = (d, header = true) => {
    const s = d.content;
    return `<div class="pn-note">${header ? `<h4>${esc(s.title)}</h4>` : ""}<div class="pn-meta">${esc(s.service_date)} · ${esc(s.provider || "Provider unassigned")} · ${esc(templateName(s.template_id))}</div>${links.describe(s)}${itemContext(s.context)}${line(s.rendered || "No text yet")}${s.missing.length ? `<span class="pn-missing">Still required · ${esc(s.missing.join(", "))}</span>` : ""}</div>`;
  };
  function history(d) {
    return `<details class="work-details"><summary>Draft history · revision ${d.revision}</summary><div class="work-event">Created by ${by(d)}</div>${d.events.map((e) => `<div class="work-event"><b>${esc(e.action)}</b> · ${by(e)}${e.to ? ` · ${esc(e.from.name)} → ${esc(e.to.name)}` : ""}${e.note ? line(e.note) : ""}${e.prior ? `<details><summary>Previous text</summary>${links.describe(e.prior)}${line(e.prior.rendered)}</details>` : ""}</div>`).join("")}</details>`;
  }
  function draftCard(d) {
    const ready = d.content.rendered && !d.content.missing.length;
    return `<div class="pn-item" data-progress="${d.id}">${unsaved(d)}<div class="pn-tools"><span>Assigned to ${esc(d.assignee.name)}</span>${actions(own(d) ? b("Edit draft", "pn-edit:" + d.id) : "", canWrite() && (own(d) || role("admin")) ? b("Assign", "pn-assign:" + d.id) : "", own(d) ? b("Discard", "pn-discard:" + d.id) : "", own(d) && ready ? b("Review & sign", "pn-sign:" + d.id, "") : "")}</div>${history(d)}</div>`;
  }
  const what = { addendum: "Addendum", cosign: "Co-signed", reassign: "Review reassigned" };
  function original(n) {
    const extra = entries(n.id);
    return `<div class="pn-note"><div class="pn-tools"><h4>${esc(n.title)}</h4>${badge("Signed")}</div><div class="pn-meta">Note #${n.id} · ${esc(n.service_date)} · ${esc(n.provider || "Provider unassigned")} · ${esc(templateName(n.template_id))}</div>${links.describe(n)}${itemContext(n.context)}${line(n.body)}<div class="pn-meta">Prepared by ${esc(n.prepared_by.name)} · Signed by ${by(n)}${n.reviewer ? " · Review requested from " + esc(n.reviewer.name) : ""}</div>${extra.map((e) => `<div class="work-event"><b>${esc(what[e.action])}</b> · ${by(e)}${e.reviewer ? ` · Assigned to ${esc(e.reviewer.name)}` : ""}${e.body ? line(e.body) : ""}</div>`).join("")}</div>`;
  }
  function record(n) {
    const reviewer = pending(n),
      draft = draftOf(n.draft_id);
    return `<div class="pn-item" data-progress="${n.id}">${original(n)}<div class="pn-tools"><span>${reviewer ? `Waiting for ${esc(reviewer.name)}` : ""}</span>${actions(b("Print note", "pn-paper:" + n.id), canWrite() ? b("Add addendum", "pn-follow:" + n.id + ":addendum") : "", reviewer && role("admin") ? b("Change reviewer", `pn-follow:${n.id}:reassign`) : "", reviewer?.id === window.enamelStaff.id && canWrite() ? b("Co-sign", `pn-follow:${n.id}:cosign`, "") : "")}</div>${draft ? history(draft) : ""}</div>`;
  }
  let q = "",
    filter = links.initial(),
    searchPid = null,
    filterOwner = false;
  const notePage = () => {
    if (!current()) return notice("Choose a patient to review progress notes.");
    if (patientId !== searchPid) {
      q = "";
      filter = links.initial();
      searchPid = patientId;
    }
    const allDrafts = related("note_drafts").filter((d) => d.status === "draft");
    const allSigned = related("signed_notes");
    const drafts = allDrafts.toReversed().filter((d) => model.matches(d.content, filter));
    const previous = allSigned
      .toReversed()
      .filter((s) => model.matches(s, filter))
      .filter((s) =>
        [
          s.title,
          s.body,
          s.recorded_by.name,
          s.provider,
          s.secondary_provider,
          ...(s.tooth_numbers || []).map((t) => "Tooth " + t),
          ...s.context.services.map(itemLabel),
          ...entries(s.id).map((e) => e.body),
        ]
          .join(" ")
          .toLowerCase()
          .includes(q.toLowerCase()),
      );
    const discarded = related("note_drafts").filter((d) => d.status === "discarded");
    return (
      toolbar(
        "Progress notes",
        esc(current().name) +
          " · Only signed notes and follow-up entries appear in the clinical history.",
        actions(
          b("Note templates", "pn-templates"),
          canWrite() ? b("New progress note", "pn-new", "") : "",
        ),
      ) +
      links.filters(filter, [...allDrafts.map((d) => d.content), ...allSigned]) +
      (drafts.length !== allDrafts.length || previous.length !== allSigned.length
        ? note(
            "Filters show " +
              drafts.length +
              " of " +
              allDrafts.length +
              " open drafts and " +
              previous.length +
              " of " +
              allSigned.length +
              " signed notes. Reset filters to see all entries.",
          )
        : "") +
      (drafts.length
        ? panel(`Open drafts · ${drafts.length}`, drafts.map(draftCard).join(""))
        : "") +
      panel(
        "Signed notes",
        `<div class="rcm-filters">${field("pn_search", "Search notes and addenda", "search", q, 'id="pn-search"')}${b("Search", "pn-search")}${b("Clear", "pn-reset")}</div>` +
          (previous.length ? previous.map(record).join("") : notice("No matching signed notes.")),
      ) +
      (discarded.length
        ? `<details class="work-details"><summary>Discarded drafts · ${discarded.length}</summary>${discarded.map((d) => `<div class="panel">${unsaved(d)}${history(d)}</div>`).join("")}</details>`
        : "") +
      (related("notes").length
        ? panel(
            "Earlier free-text entries",
            related("notes")
              .toReversed()
              .map(
                (n) =>
                  `<div class="pn-item"><div class="pn-note"><small>${esc(date(n.created_at))}</small>${line(n.body)}</div></div>`,
              )
              .join(""),
          )
        : "")
    );
  };
  section("Chart", "Chart & history", "Progress notes", notePage, clinical);
  action("pn-filter", () => {
    filter = links.read();
    render();
  });
  action("pn-no-filter", () => {
    filter = links.initial();
    q = "";
    render();
  });
  action("pn-today", () => {
    filter = { ...links.read(), date: localDate() };
    render();
  });
  action("pn-search", () => {
    q = $("#pn-search").value.trim();
    render();
  });
  action("pn-reset", () => {
    q = "";
    render();
  });
  action("pn-templates", () => go("Manage", "Note templates"));
  action("pn-paper", (id) => {
    const n = signed(id);
    paper(
      n.title,
      `<article><h2>Progress note · ${esc(n.context.patient_name)}</h2><p>Record #${n.patient_id} · DOB ${esc(n.context.dob || "Not recorded")}</p>${original(n)}</article>`,
    );
  });
  const labels = {
    short: "Short text",
    paragraph: "Paragraph",
    choice: "Single choice",
    yes_no: "Yes or no",
  };
  function promptInputs(t, answers = []) {
    return !t
      ? ""
      : (t.instructions ? note(t.instructions) : "") +
          t.prompts
            .map((p, i) => {
              const label = p.label + (p.required ? " · required to sign" : "");
              const key = "prompt_" + i;
              if (["yes_no", "choice"].includes(p.style)) {
                return select(
                  key,
                  label,
                  [["", "Not answered"], ...(p.style === "choice" ? p.options : ["Yes", "No"])],
                  answers[i],
                );
              }
              return field(
                key,
                esc(label),
                p.style === "short" ? "text" : "textarea",
                answers[i],
                p.style === "short" ? 'maxlength="500"' : 'maxlength="20000"',
              );
            })
            .join("");
  }
  const selections = () =>
    [...document.querySelectorAll("#fields [data-pn-service]:checked")].map((c) => Number(c.value));
  function form(d, ids = [], visit = null, teeth = []) {
    const content = d?.content || {},
      tid = content.template_id,
      preset = visit || get("appointments", content.appointment_id),
      allAppointments = related("appointments")
        .filter(
          (a) => a.start.slice(0, 10) <= localDate() && !["cancelled", "broken"].includes(a.status),
        )
        .sort((a, b) => b.start.localeCompare(a.start));
    const selection = d ? content.procedure_ids : ids;
    const services = related("procedures")
      .toReversed()
      .map((p) =>
        check(
          "pn_service",
          itemLabel(p),
          `data-pn-service value="${p.id}" ${selection.includes(p.id) ? "checked" : ""}`,
        ),
      )
      .join("");
    const template = tid ? get("progress_templates", tid) : null;
    const request = requestId();
    const options = currentTemplates().map((t) => [t.id, templateName(t.id)]);
    const title = content.title || "";
    const tField = d
      ? note("Template · " + templateName(tid))
      : select(
          "pn_template",
          "Note template",
          [["", "Free text"], ...options],
          "",
          'id="pn-template"',
        );
    dialog(
      d ? "Edit progress note" : "New progress note",
      note(
        `${current().name} · Save a draft before review. Required prompts may be completed later.`,
      ) +
        tField +
        field("pn_title", "Note title", "text", title, 'required maxlength="160"') +
        field(
          "pn_date",
          "Service date",
          "date",
          content.service_date || preset?.start.slice(0, 10) || localDate(),
          `required max="${localDate()}"`,
        ) +
        field(
          "pn_provider",
          "Provider",
          "text",
          content.provider ?? preset?.provider ?? current().primary_provider ?? "",
          'maxlength="140"',
        ) +
        select(
          "pn_visit",
          "Linked visit",
          [["", "No visit"], ...allAppointments.map((a) => [a.id, visitLabel(a)])],
          content.appointment_id || visit?.id,
          'id="pn-visit"',
        ) +
        (services
          ? `<details class="wide pn-link" ${selection.length ? "open" : ""}><summary>Linked procedures</summary>${services}</details>`
          : "") +
        `<div class="wide pn-prompts" id="pn-prompts" data-template="${tid || ""}">${promptInputs(template, content.answers)}</div>` +
        field(
          "pn_other",
          "Additional provider",
          "text",
          content.secondary_provider ?? preset?.secondary_provider ?? "",
          'maxlength="140"',
        ) +
        links.controls() +
        window.enamelDictation.button("progress") +
        field("pn_body", "Note text", "textarea", content.body, 'maxlength="20000"'),
      (data) => {
        const id = d ? tid : +data.pn_template || null,
          selected = get("progress_templates", id);
        const body = {
          title: data.pn_title,
          body: data.pn_body,
          provider: data.pn_provider,
          secondary_provider: data.pn_other,
          tooth_numbers: model.parse(data.pn_teeth),
          service_date: data.pn_date,
          appointment_id: +data.pn_visit || null,
          template_id: id,
          procedure_ids: selections(),
          answers: (selected?.prompts || []).map((_, i) => data["prompt_" + i] || ""),
        };
        return d
          ? api(`care/drafts/${d.id}/edit`, {
              patient_id: patientId,
              revision: d.revision,
              content: body,
            })
          : api("care/drafts", { patient_id: patientId, request_id: request, content: body });
      },
      "Save draft",
      true,
    );
    links.update(content.tooth_numbers || teeth);
    const cache = new Map();
    let previous = null;
    $("#pn-template")?.addEventListener("change", (event) => {
      const item = get("progress_templates", event.target.value);
      if (previous)
        cache.set(
          previous.id,
          previous.prompts.map((_, i) => $(`#fields [name=prompt_${i}]`)?.value),
        );
      const title = $("#fields [name=pn_title]");
      if (!title.value || title.value === previous?.name) title.value = item?.name || "";
      $("#pn-prompts").innerHTML = promptInputs(item, cache.get(item?.id));
      previous = item;
    });
    $("#pn-visit").addEventListener("change", (event) => {
      const a = get("appointments", event.target.value);
      if (!a) return;
      $("#fields [name=pn_date]").value = a.start.slice(0, 10);
      $("#fields [name=pn_provider]").value = a.provider;
      $("#fields [name=pn_other]").value = a.secondary_provider || "";
    });
  }
  action("pn-new", () => form(null));
  action("pn-edit", (id) => form(draftOf(id)));
  action("pn-from", (id) => {
    const s = related("chart_sessions").find((v) => v.id === +id);
    if (!s) return;
    q = "";
    filter = links.initial();
    go("Chart", "Progress notes");
    form(
      null,
      s.entries.filter((e) => e.kind === "procedures").map((e) => e.id),
    );
  });
  function openTeeth(teeth, create = false) {
    if (!clinical() || !teeth.length || !current())
      throw Error("Select a patient and at least one tooth.");
    if (create && !canWrite()) throw Error("This account can review notes only.");
    const own = model.parse(teeth.join(", "));
    searchPid = patientId;
    q = "";
    filter = { ...links.initial(), text: own.join(", "), teeth: own };
    go("Chart", "Progress notes");
    if (create) form(null, [], null, own);
  }
  action("pn-open-tooth", (tooth, create) => openTeeth([tooth], create === "new"));
  window.enamelNotes = {
    openTeeth,
    teeth: () =>
      clinical()
        ? [
            ...related("signed_notes"),
            ...related("note_drafts")
              .filter((d) => d.status === "draft")
              .map((d) => d.content),
          ].flatMap((n) => (n.tooth_numbers || []).map((tooth) => ({ tooth })))
        : [],
    inspector: (t) => {
      if (!clinical()) return "";
      const count = related("signed_notes").filter((n) => model.associated(n).includes(t)).length;
      return (
        "<h4>Progress notes · " +
        count +
        " signed</h4>" +
        actions(
          b("Notes for " + t, "pn-open-tooth:" + t),
          canWrite() ? b("Note on " + t, "pn-open-tooth:" + t + ":new") : "",
        )
      );
    },
    groupButton: (s) => (canWrite() ? b("Group note", "pn-from:" + s.id) : ""),
  };
  action("pn-assign", (id) => {
    const d = draftOf(id),
      choices = staff(d.assignee.id);
    if (!choices.length)
      throw Error("Create another clinical team account in Manage before assigning this draft.");
    dialog(
      "Assign draft",
      note(`${d.content.title} · Assigned to ${d.assignee.name}`) +
        select("assignee", "Next signer", choices) +
        field("reason", "Reason for handoff", "textarea", "", "required"),
      (data) =>
        api(`care/drafts/${id}/assign`, {
          patient_id: patientId,
          revision: d.revision,
          assignee_id: +data.assignee,
          reason: data.reason,
        }),
      "Assign draft",
    );
  });
  action("pn-discard", (id) => {
    const d = draftOf(id);
    dialog(
      "Discard unsigned draft",
      note(`${d.content.title} · The draft remains in history.`) +
        field("reason", "Reason for discarding", "textarea", "", "required") +
        confirm("Remove this draft from the signing queue."),
      (data) =>
        api(`care/drafts/${id}/discard`, {
          patient_id: patientId,
          revision: d.revision,
          reason: data.reason,
        }),
      "Discard draft",
    );
  });
  action("pn-sign", (id) => {
    const d = draftOf(id),
      reviewers = staff(window.enamelStaff.id);
    if (!own(d)) throw Error("Sign in as the assigned clinician.");
    dialog(
      "Sign progress note",
      note(
        `${d.content.context.patient_name} · #${patientId} · DOB ${d.content.context.dob || "—"}`,
      ) +
        `<div class="wide pn-reading">${unsaved(d)}</div>` +
        (reviewers.length
          ? select("reviewer_id", "Second signature", [["", "No second review"], ...reviewers])
          : "") +
        confirm(
          `I reviewed this note and its linked care. Sign as ${window.enamelStaff.display_name} and lock it against edits.`,
        ),
      (data) =>
        api(`care/drafts/${id}/sign`, {
          patient_id: patientId,
          revision: d.revision,
          attest: true,
          reviewer_id: +data.reviewer_id || null,
        }),
      "Sign and lock",
      true,
    );
  });
  action("pn-follow", (id, key) => {
    const n = signed(id),
      active = pending(n),
      last = entries(n.id).at(-1);
    const submit = {
        cosign: "Co-sign note",
        reassign: "Reassign review",
        addendum: "Sign addendum",
      }[key],
      options = staff(n.recorded_by.id).filter(([user]) => user !== active?.id);
    if (key === "reassign" && !options.length)
      throw Error("No additional clinical reviewer is available.");
    dialog(
      submit,
      note(`${n.context.patient_name} · Record #${n.patient_id}`) +
        `<div class="wide pn-reading">${original(n)}</div>` +
        (key === "reassign" ? select("reviewer_id", "New reviewer", options) : "") +
        field(
          "follow",
          key === "reassign"
            ? "Reason for changing reviewer"
            : key === "cosign"
              ? "Review comment (optional)"
              : "Addendum",
          "textarea",
          "",
          key === "cosign" ? "" : "required",
        ) +
        confirm(
          `I reviewed the original and all follow-up entries. Record my attestation as ${window.enamelStaff.display_name}.`,
        ),
      (data) =>
        api(`care/signed-notes/${id}/endorse`, {
          action: key,
          body: data.follow,
          last_id: last?.id ?? null,
          reviewer_id: +data.reviewer_id || null,
          attest: true,
          patient_id: patientId,
        }),
      submit,
      true,
    );
  });
  const noteQueue = () => {
    const user = window.enamelStaff.id;
    const waiting = rows("note_drafts").filter(
      (d) => d.status === "draft" && (!filterOwner || d.assignee.id === user),
    );
    const reviews = rows("signed_notes").filter(
      (n) => pending(n) && (!filterOwner || pending(n).id === user),
    );
    const linked = new Set([
      ...rows("note_drafts")
        .filter((n) => n.status === "draft")
        .map((d) => d.content.appointment_id),
      ...rows("signed_notes").map((n) => n.appointment_id),
      ...rows("examinations").map((e) => e.appointment_id),
    ]);
    const gaps = rows("appointments")
      .filter((a) => a.status === "completed" && !linked.has(a.id))
      .sort((a, b) => b.start.localeCompare(a.start));
    const count =
      waiting.filter((d) => d.assignee.id === user).length +
      reviews.filter((n) => pending(n).id === user).length;
    const selectNote = (pid, number) => b("Open notes", `pn-open:${pid}:${number}`);
    const gapsTable = gaps.map((a) =>
      row([
        person(patient(a.patient_id)),
        `${esc(a.start.replace("T", " "))}<small>${esc(a.reason)}</small>`,
        esc(a.provider),
        actions(
          b("Chart", `jump:Chart:${a.patient_id}:`),
          canWrite() ? b("Draft visit note", `pn-visit:${a.id}`) : "",
        ),
      ]),
    );
    return (
      toolbar(
        "Note review",
        "Drafts and co-signatures across the practice. Visits without a linked examination or progress note are listed separately.",
        actions(
          b("Documentation report", "jump:Reports:0:Clinical notes"),
          b(filterOwner ? "Show all assignments" : "My assignments", "pn-owner"),
          b("Refresh", "refresh"),
        ),
      ) +
      summary([
        ["Unsigned", waiting.length, "Saved drafts"],
        ["Co-signatures", reviews.length, "Pending second review"],
        ["Assigned to me", count, window.enamelStaff.display_name],
        ["No linked note", gaps.length, "All completed visits"],
      ]) +
      panel(
        "Unsigned drafts",
        table(
          ["Patient", "Note", "Service date", "Assigned to", ""],
          waiting.map((d) =>
            row([
              person(patient(d.patient_id)),
              esc(d.content.title) +
                (d.content.missing.length
                  ? `<small>${d.content.missing.length} required answers missing</small>`
                  : ""),
              esc(d.content.service_date),
              esc(d.assignee.name),
              selectNote(d.patient_id, d.id),
            ]),
          ),
        ),
      ) +
      panel(
        "Pending second review",
        table(
          ["Patient", "Note", "Signed by", "Reviewer", ""],
          reviews.map((n) =>
            row([
              person(patient(n.patient_id)),
              esc(n.title),
              esc(n.recorded_by.name),
              esc(pending(n).name),
              selectNote(n.patient_id, n.id),
            ]),
          ),
        ),
      ) +
      panel(
        "Completed visits without linked notes",
        table(["Patient", "Visit", "Provider", ""], gapsTable),
      )
    );
  };
  window.enamelWorkday?.source(
    "notes",
    "Note review",
    "Clinical",
    () => {
      const people = new Map(rows("signed_notes").map((n) => [n.id, n.reviewer]));
      for (const e of rows("note_endorsements"))
        if (e.action === "cosign" || e.action === "reassign")
          people.set(e.signed_note_id, e.action === "cosign" ? null : e.reviewer);
      return [
        ...rows("note_drafts")
          .filter((n) => n.status === "draft")
          .map((n) => ({
            id: n.id,
            pid: n.patient_id,
            label: "Unsigned progress note",
            owner: n.assignee,
            detail: `Service ${n.content.service_date}`,
            action: `pn-open:${n.patient_id}:${n.id}`,
          })),
        ...rows("signed_notes")
          .filter((n) => people.get(n.id))
          .map((n) => ({
            id: n.id,
            pid: n.patient_id,
            label: "Co-signature requested",
            owner: people.get(n.id),
            detail: `Service ${n.service_date}`,
            action: `pn-open:${n.patient_id}:${n.id}`,
          })),
      ];
    },
    clinical,
  );
  section("Inbox", "Team tasks", "Note review", noteQueue, clinical);
  action("pn-owner", () => {
    filterOwner = !filterOwner;
    render();
  });
  action("pn-open", (pid, number) => {
    q = "";
    filter = links.initial();
    go("Chart", "Progress notes", +pid);
    document.querySelector(`[data-progress="${+number}"]`)?.scrollIntoView({ block: "start" });
  });
  action("pn-visit", (id) => {
    q = "";
    filter = links.initial();
    const a = get("appointments", id);
    go("Chart", "Progress notes", a.patient_id);
    form(null, a.procedure_ids || [], a);
  });
  function promptMarkup(p = {}) {
    return `<div class="pn-pattern"><div class="pn-choices">${field("label", "Prompt label", "text", p.label, 'required maxlength="160"')}${select("style", "Response style", Object.entries(labels), p.style || "short")}${check("mandatory", "Required to sign", p.required ? "checked" : "")}${b("Remove prompt", "pn-no-prompt")}</div><div class="pn-choice" ${p.style === "choice" ? "" : "hidden"}>${field("options", "Choices, one per line", "textarea", p.options?.join("\n"))}</div></div>`;
  }
  function editTemplate(t) {
    dialog(
      t ? "Revise note template" : "New note template",
      field("name", "Template title", "text", t?.name, 'required maxlength="140"') +
        field("category", "Category", "text", t?.category, 'maxlength="80"') +
        field(
          "directions",
          "Instructions for staff",
          "textarea",
          t?.instructions,
          'maxlength="2000"',
        ) +
        note(
          "Prompts provide structure. No answer is preselected. A clinician can save an incomplete draft and return to it later.",
        ) +
        `<div class="wide" id="pn-patterns">${(t?.prompts || [{}]).map(promptMarkup).join("")}</div><div class="wide actions">${b("Add prompt", "pn-prompt")}</div>` +
        (t ? field("reason", "Reason for revision", "textarea", "", "required") : "") +
        confirm("I reviewed these defaults for practice-wide use without patient information."),
      (d) => {
        const prompts = [...document.querySelectorAll("#pn-patterns .pn-pattern")].map((box) => {
          const input = (k) => box.querySelector(`[name=${k}]`);
          const style = input("style").value;
          return {
            label: input("label").value,
            style,
            required: input("mandatory").checked,
            options:
              style === "choice"
                ? input("options")
                    .value.split(/\r?\n/)
                    .map((s) => s.trim())
                    .filter(Boolean)
                : [],
          };
        });
        return api("care/note-templates", {
          active: true,
          name: d.name,
          category: d.category,
          instructions: d.directions,
          previous_id: t?.id ?? null,
          reason: d.reason || "",
          prompts,
        });
      },
      "Publish template",
      true,
    );
    $("#pn-patterns").addEventListener("change", ({ target }) => {
      if (target.name === "style")
        target.closest(".pn-pattern").querySelector(".pn-choice").hidden =
          target.value !== "choice";
    });
    $("#pn-patterns").addEventListener("click", (e) => {
      e.target.closest('[data-work="pn-no-prompt"]')?.closest(".pn-pattern")?.remove();
    });
  }
  action("pn-prompt", () => {
    const box = $("#pn-patterns");
    if (box.children.length >= 24) throw Error("Use up to 24 prompts in one template.");
    box.insertAdjacentHTML("beforeend", promptMarkup());
    box.lastElementChild.querySelector("input").focus();
  });
  action("pn-pattern", (id) => editTemplate(get("progress_templates", id)));
  action("pn-retire", (id) => {
    const t = get("progress_templates", id);
    dialog(
      "Retire template",
      note(`Notes already using ${t.name} will retain their original prompts.`) +
        field("reason", "Retirement reason", "textarea", "", "required") +
        confirm("Remove from new note choices."),
      (d) =>
        api("care/note-templates", {
          name: t.name,
          active: false,
          previous_id: t.id,
          prompts: t.prompts,
          category: t.category,
          instructions: t.instructions,
          reason: d.reason,
        }),
      "Retire template",
    );
  });
  function library() {
    const current = currentTemplates(),
      all = rows("progress_templates");
    const cards = current.map((t) => {
      const data = table(
        ["Prompt", "Style", "Choices", "Required"],
        t.prompts.map((p) =>
          row([
            esc(p.label),
            esc(labels[p.style]),
            esc(p.options.join(" · ")),
            p.required ? "Yes" : "No",
          ]),
        ),
      );
      return panel(
        esc(templateName(t.id)),
        `<div class="pn-note">${esc(t.category)}${line(t.instructions)}</div>` + data,
        canWrite()
          ? actions(b("Revise", `pn-pattern:${t.id}`), b("Retire", `pn-retire:${t.id}`))
          : "",
      );
    });
    return (
      toolbar(
        "Note templates",
        "Publish reusable prompts for progress notes. Each revision is preserved with its original questions.",
        actions(
          b("Progress notes", "pn-chart"),
          canWrite() ? b("New note template", "pn-pattern", "") : "",
        ),
      ) +
      (current.length
        ? cards.join("")
        : notice(
            "Create a template with short answers, paragraphs, multiple choices or yes/no prompts. Free-text notes are always available.",
          )) +
      (all.length
        ? panel(
            "Revision history",
            table(
              ["Template", "Action", "Staff", "Reason"],
              all
                .toReversed()
                .map((t) =>
                  row([
                    esc(templateName(t.id)),
                    t.active ? "Published" : "Retired",
                    by(t),
                    esc(t.reason),
                  ]),
                ),
            ),
          )
        : "")
    );
  }
  section("Manage", "Practice setup", "Note templates", library, clinical);
  action("pn-chart", () => go("Chart", "Progress notes"));
  window.addEventListener("enamel-logout", () => {
    q = "";
    filterOwner = false;
    filter = links.initial();
    searchPid = null;
  });
})();
