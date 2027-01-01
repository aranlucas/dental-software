"use strict";
(() => {
  const {
    records,
    byId,
    role,
    button: b,
    section,
    dialog,
    action,
    actions,
    notice,
    note,
    select,
    confirm,
    go,
    requestId,
    paper,
    download,
  } = workspace;
  const title = "Referral sources",
    path = "sources/",
    source = "referral_source_versions",
    link = "patient_sources",
    ack = "source_acknowledgments";
  const kinds = {
    doctor: "Professional",
    patient: "Patient",
    campaign: "Marketing",
    community: "Community",
    other: "Other",
  };
  const outcomes = {
    call: "Phone call",
    card: "Thank-you card",
    email: "Email",
    in_person: "In person",
    declined: "No acknowledgment needed",
    reopen: "Reopened",
  };
  const canEdit = () => role("admin", "receptionist");
  const site = (id) => byId("office_sites", id);
  const root = (r) => r.source_id || r.id;
  const latest = () =>
    [...new Map(records(source).map((r) => [root(r), r])).values()].sort(
      (a, b) => a.name.localeCompare(b.name) || a.id - b.id,
    );
  const usable = (r) =>
    r.active &&
    (!r.site_id || site(r.site_id)?.active) &&
    (!r.referrer_id ||
      (patient(r.referrer_id)?.status === "active" && r.name === patient(r.referrer_id)?.name));
  const label = (r) =>
    [
      r.name,
      r.organization,
      r.specialty,
      r.site_id ? site(r.site_id)?.name : null,
      `${kinds[r.kind]} · Source #${root(r)}`,
    ]
      .filter(Boolean)
      .join(" · ");
  const assignments = () =>
    [...new Map(records(link).map((r) => [r.patient_id, r])).values()].filter(
      (r) => r.status === "active",
    );
  const thanks = (g) => records(ack).findLast((r) => r.link_id === g.id);
  const pending = (g) => !thanks(g) || thanks(g).outcome === "reopen";
  const who = (id) => {
    const p = patient(id);
    return `${p?.name || "Patient"} · #${id}`;
  };
  const small = (s) => `<small class="src-extra">${esc(s)}</small>`;

  const defaultFilters = () => ({ q: "", kind: "", site_id: "", status: "active" });
  let filters = defaultFilters(),
    mode = "directory",
    selected = 0;
  const options = () =>
    records("office_sites")
      .filter((s) => s.active)
      .map((s) => [s.id, s.name]);
  function reset() {
    filters = defaultFilters();
    mode = "directory";
    selected = 0;
  }
  window.addEventListener("enamel-logout", reset);
  function editor(r, type) {
    const update = !!r,
      member = type === "patient";
    const menu = records("patients")
      .filter((p) => p.status === "active")
      .sort((a, b) => a.name.localeCompare(b.name));
    if (member && !menu.length)
      throw Error("Add an active patient before selecting a referring chart.");
    const reference = update ? patient(r.referrer_id) : null;
    if (member && update && reference?.status !== "active")
      throw Error("The referring patient must have an active chart.");
    const request_id = requestId();
    const kind = type || r.kind;
    const professional = kind === "doctor";
    const extra = update
      ? field("reason", "Reason for this revision", "text", "", "required maxlength=500")
      : "";
    const contact = member
      ? (update
          ? note(`Referring patient · ${who(reference.id)}`)
          : select(
              "referrer_id",
              "Referring patient",
              [["", "Choose a patient"], ...menu.map((p) => [p.id, who(p.id)])],
              "",
              "required",
            )) + note("The source will link to this chart. Contact details stay on the chart.")
      : field(
          "name",
          professional ? "Professional name" : "Source name",
          "text",
          r?.name || "",
          "required maxlength=200",
        ) +
        field("organization", "Organization", "text", r?.organization || "", "maxlength=200") +
        (professional
          ? field("specialty", "Specialty", "text", r?.specialty || "", "required maxlength=100")
          : "") +
        field("phone", "Office phone", "tel", r?.phone || "", "maxlength=80") +
        field("email", "Office email", "email", r?.email || "", "maxlength=254") +
        field("address", "Mailing address", "text", r?.address || "", "maxlength=400");
    dialog(
      `${update ? (r.active ? "Revise" : "Restore") : "New"} ${kinds[kind].toLowerCase()} source`,
      contact +
        select("site_id", "Office", [["", "All offices"], ...options()], r?.site_id || "") +
        extra +
        confirm("I verified this source and its contact details."),
      async (d) => {
        const details = { kind, site_id: +d.site_id || null };
        if (member) {
          const p = reference || patient(+d.referrer_id);
          details.referrer_id = p.id;
          details.name = p.name;
        } else {
          for (const k of ["name", "organization", "phone", "email", "address", "specialty"])
            details[k] = d[k] || "";
        }
        await api(path + "directory", {
          details,
          active: true,
          last_id: r?.id || null,
          reason: d.reason || "",
          confirm: !!d.confirm,
          request_id,
        });
        reset();
      },
      update ? (r.active ? "Save revision" : "Restore source") : "Add source",
      true,
    );
  }
  action("src-new", () => editor(null, $("#src-new-kind").value));
  action("src-edit", (id) => {
    const r = byId(source, id);
    return editor(r, r.kind);
  });
  action("src-archive", (id) => {
    const r = byId(source, id),
      request_id = requestId();
    dialog(
      `Archive ${r.name}`,
      note(
        "Previous referral letters and patient sources will be preserved. Staff can restore the archived entry from the directory.",
      ) +
        field("reason", "Why archive this source?", "text", "", "required maxlength=500") +
        confirm("Stop offering this source for new referrals."),
      (d) =>
        api(path + "directory", {
          last_id: r.id,
          reason: d.reason,
          active: false,
          confirm: !!d.confirm,
          request_id,
        }),
      "Archive source",
    );
  });
  const statusOf = (g) => (pending(g) ? "Awaiting review" : outcomes[thanks(g).outcome]);
  function log(g) {
    const known = byId(source, g.source_version_id);
    const history = records(ack).filter((x) => x.link_id === g.id);
    return `<div class="src-change"><div><b>${esc(known?.name || "Source removed")}</b> · ${g.referred_on || "Removed"}</div>${small(`#${g.id} · ${g.recorded_by?.name || "Office"} · ${g.created_at.slice(0, 10)}`)}${g.note ? `<p>${esc(g.note)}</p>` : ""}
    ${history.map((h) => `<div class="src-ack">${esc(h.day)} · ${esc(outcomes[h.outcome])}${small(`${h.recorded_by?.name || "Office"} · ${h.note}`)}</div>`).join("")}</div>`;
  }
  function chart() {
    const p = current();
    if (!p) return notice("Select a patient to assign a referral source.");
    const links = related(link).reverse(),
      last = links[0];
    const assigned = last?.status === "active";
    const record = assigned ? byId(source, last.source_version_id) : null;
    const mayAdd = canEdit() && ["active", "prospective"].includes(p.status);
    return panel(
      `Referred by · ${esc(p.name)}`,
      `<div class="src-chart"><div><b>${record ? esc(record.name) : "No source recorded"}</b>
      ${record ? `${small(`${kinds[record.kind]} · Source #${last.source_id} · ${last.referred_on} · ${statusOf(last)}`)}` : small("Select the original source of this patient’s first contact with the practice.")}</div>
      ${actions(
        assigned && canEdit()
          ? b(
              pending(last) ? "Log acknowledgment" : "Reopen acknowledgment",
              `src-thanks:${last.id}`,
            )
          : "",
        mayAdd ? b(assigned ? "Correct source" : "Assign source", "src-link", "") : "",
        assigned && canEdit() ? b("Remove", "src-remove") : "",
      )}</div>` +
        (links.length
          ? `<details class="work-details"><summary>Source history · ${links.length}</summary>${links.map(log).join("")}</details>`
          : ""),
    );
  }
  function assign(id, remove = false) {
    const p = current(),
      prior = related(link).at(-1);
    const available = latest().filter((r) => usable(r) && r.referrer_id !== p.id);
    if (!remove && !available.length)
      throw Error("Add or restore an eligible source in the directory first.");
    const request_id = requestId();
    dialog(
      `${remove ? "Remove source for" : "Referred by ·"} ${p.name}`,
      note(
        `${who(p.id)} · ${prior?.status === "active" ? "The original attribution and acknowledgments remain in the history." : "Choose the source of the first inquiry. Clinical referrals are recorded separately."}`,
      ) +
        (remove
          ? ""
          : `<div class="wide">${select("source_version_id", "Referral source", [["", "Choose a source"], ...available.map((r) => [r.id, label(r)])], id || "", "required")}</div>` +
            field(
              "referred_on",
              "Referred on",
              "date",
              prior?.referred_on || localDate(),
              `required max="${localDate()}"`,
            )) +
        field(
          "note",
          prior ? "Reason for this change" : "Source note (optional)",
          "text",
          "",
          `${prior ? "required" : ""} maxlength=500`,
        ) +
        confirm("I verified the patient and source history."),
      async (d) => {
        await api(path + "attribute", {
          patient_id: p.id,
          patient_name: p.name,
          last_id: prior?.id || null,
          source_version_id: remove ? null : +d.source_version_id,
          referred_on: remove ? null : d.referred_on,
          note: d.note,
          confirm: !!d.confirm,
          request_id,
        });
      },
      remove ? "Remove source" : "Save attribution",
      true,
    );
  }
  action("src-link", (id) => assign(+id));
  action("src-remove", () => assign(null, true));
  action("src-thanks", (id) => {
    const g = byId(link, id),
      r = byId(source, g.source_version_id),
      t = thanks(g),
      open = pending(g);
    const request_id = requestId();
    dialog(
      `${open ? "Acknowledge" : "Reopen"} · ${r.name}`,
      note(
        `Referral of ${who(g.patient_id)} on ${g.referred_on}. ${open ? "Record an action taken outside Enamel. Check authorization first and keep patient details private." : "The previous entry will remain visible."}`,
      ) +
        (open
          ? select(
              "outcome",
              "Outcome",
              Object.entries(outcomes).filter(([k]) => k !== "reopen"),
            )
          : "") +
        field(
          "day",
          "Action date",
          "date",
          localDate(),
          `required min="${g.referred_on}" max="${localDate()}"`,
        ) +
        field(
          "note",
          open ? "Acknowledgment note" : "Reason to reopen",
          "text",
          "",
          "required maxlength=500",
        ) +
        confirm(
          open
            ? "Record this outcome without sending anything."
            : "Return this referral to the acknowledgment list.",
        ),
      (d) =>
        api(path + "acknowledge", {
          patient_id: g.patient_id,
          link_id: g.id,
          last_id: t?.id || null,
          day: d.day,
          outcome: open ? d.outcome : "reopen",
          note: d.note,
          confirm: !!d.confirm,
          request_id,
        }),
      open ? "Record acknowledgment" : "Reopen",
    );
  });
  action("src-toggle", (m) => {
    mode = m;
    selected = 0;
    render();
  });
  action("src-show", (id) => {
    mode = "detail";
    selected = +id;
    render();
  });
  action("src-patient", (id) => go("Patients", title, +id));
  action("src-filters", () => {
    const form = $("#src-filters");
    for (const name of Object.keys(filters))
      filters[name] = form.querySelector(`[name=${name}]`).value.trim();
    render();
  });
  action("src-reset", () => {
    reset();
    render();
  });
  const filterBar =
    () => `<div id="src-filters" class="rcm-filters">${field("q", "Name, specialty or phone", "search", filters.q)}${select("kind", "Source type", [["", "All types"], ...Object.entries(kinds)], filters.kind)}
    ${select("site_id", "Office", [["", "Any office"], ["0", "Unassigned"], ...records("office_sites").map((x) => [x.id, x.name])], filters.site_id)}
    ${select(
      "status",
      "Show",
      [
        ["active", "Active"],
        ["archived", "Archived"],
        ["all", "All"],
      ],
      filters.status,
    )}
    ${actions(b("Apply", "src-filters"), b("Reset", "src-reset"))}</div>`;
  function filtered() {
    return latest().filter((r) => {
      if ((filters.status === "active" && !r.active) || (filters.status === "archived" && r.active))
        return false;
      if (filters.kind && filters.kind !== r.kind) return false;
      if (filters.site_id && Number(filters.site_id) !== (r.site_id || 0)) return false;
      const search = [label(r), r.address, r.email, r.phone].join(" ").toLowerCase();
      return filters.q
        .toLowerCase()
        .split(/\s+/)
        .every((part) => search.includes(part));
    });
  }
  const contact = (r) => [r.phone, r.email, r.address].filter(Boolean).join(" · ");
  const reference = (r) =>
    `<b>${esc(r.name)}</b>${small([kinds[r.kind] + " · Source #" + root(r), r.organization, r.specialty].filter(Boolean).join(" · "))}${!usable(r) ? small(r.active ? "Review linked details" : "Archived") : ""}`;
  function directory() {
    const groups = filtered(),
      counts = new Map();
    for (const g of assignments()) counts.set(g.source_id, (counts.get(g.source_id) || 0) + 1);
    return (
      filterBar() +
      panel(
        `Directory · ${groups.length}`,
        groups.length
          ? table(
              ["Source", "Office", "Contact", "Patients", "Actions"],
              groups.map((r) =>
                row([
                  reference(r),
                  esc(site(r.site_id)?.name || "All offices"),
                  esc(contact(r) || (r.kind === "patient" ? `Chart #${r.referrer_id}` : "—")),
                  counts.get(root(r)) || "0",
                  actions(
                    b("View", `src-show:${root(r)}`),
                    canEdit() && usable(r) && current() && r.referrer_id !== patientId
                      ? b("Assign", `src-link:${r.id}`)
                      : "",
                    canEdit() ? b(r.active ? "Revise" : "Restore", `src-edit:${r.id}`) : "",
                  ),
                ]),
              ),
            )
          : notice(
              latest().length
                ? "No sources match these filters."
                : "Add a professional, patient, marketing campaign, community group or other source.",
            ),
        groups.length
          ? actions(b("Print directory", "src-print"), b("Export directory", "src-export"))
          : "",
      )
    );
  }
  const head = [
    "Source number",
    "Type",
    "Name",
    "Organization",
    "Specialty",
    "Phone",
    "Email",
    "Address",
    "Office",
    "Active",
  ];
  const exportRows = () =>
    filtered().map((r) => [
      root(r),
      kinds[r.kind],
      r.name,
      r.organization,
      r.specialty,
      r.phone,
      r.email,
      r.address,
      site(r.site_id)?.name || "All offices",
      r.active ? "Yes" : "No",
    ]);
  action("src-export", () =>
    download(`referral-sources-${localDate()}`, [head, ...exportRows()], "csv"),
  );
  action("src-print", () =>
    paper(
      "Referral directory",
      `<article><h2>Referral directory</h2><p>Office copy · ${localDate()} · ${filtered().length} matching sources</p>${table(
        ["Source", "Office", "Contact"],
        filtered().map((r) =>
          row([reference(r), esc(site(r.site_id)?.name || "All offices"), esc(contact(r))]),
        ),
      )}</article>`,
    ),
  );
  function roster(rows) {
    return rows.length
      ? table(
          ["Patient", "Source", "Date", "Acknowledgment", "Actions"],
          rows
            .sort((a, b) => a.referred_on.localeCompare(b.referred_on) || a.id - b.id)
            .map((g) =>
              row([
                esc(who(g.patient_id)),
                esc(byId(source, g.source_version_id).name),
                g.referred_on,
                esc(statusOf(g)),
                actions(
                  b("View patient", `src-patient:${g.patient_id}`),
                  canEdit()
                    ? b(pending(g) ? "Log acknowledgment" : "Reopen", `src-thanks:${g.id}`)
                    : "",
                ),
              ]),
            ),
        )
      : notice("No matching patients.");
  }
  function detail() {
    const history = records(source)
        .filter((r) => root(r) === selected)
        .reverse(),
      r = history[0];
    if (!r) return notice("Choose a source in the directory.");
    const revisions = history
      .map(
        (v) =>
          `<div class="src-change"><b>Version ${v.version} · ${esc(label(v))} · ${v.active ? "Active" : "Archived"}</b>${small(contact(v) || "No external contact details")}${small([v.created_at.slice(0, 10), v.recorded_by?.name, v.reason].filter(Boolean).join(" · "))}</div>`,
      )
      .join("");
    const assigned = assignments().filter((g) => g.source_id === selected);
    return (
      panel(
        esc(r.name),
        `<div class="body">${reference(r)}${small(contact(r) || "No external contact details")}</div><details class="work-details"><summary>Directory history · ${history.length}</summary>${revisions}</details>`,
        actions(
          canEdit() ? b(r.active ? "Revise" : "Restore", `src-edit:${r.id}`) : "",
          canEdit() && r.active ? b("Archive", `src-archive:${r.id}`) : "",
        ),
      ) + panel(`Referred patients · ${assigned.length}`, roster(assigned))
    );
  }
  function draw() {
    const todo = assignments().filter(pending);
    const start = canEdit()
      ? `<div class="src-pick"><label>New source type<select id="src-new-kind">${Object.entries(
          kinds,
        )
          .map(([k, label]) => `<option value="${k}">${label}</option>`)
          .join("")}</select></label>${b("New source", "src-new", "")}</div>`
      : "";
    return `<div class="src-host">${toolbar(title, "Track the source of each patient’s first contact and review outside acknowledgments.", start)}${chart()}${actions(b("Source directory", "src-toggle:directory", mode === "directory" ? "" : "secondary"), b(`Awaiting acknowledgment (${todo.length})`, "src-toggle:pending", mode === "pending" ? "" : "secondary"))}
      ${mode === "pending" ? panel("Acknowledgments to review", roster(todo)) : mode === "detail" ? detail() : directory()}</div>`;
  }
  section("Patients", "Directory", title, draw);
  function doctors() {
    const available = latest().filter((r) => r.kind === "doctor" && usable(r));
    return available.length
      ? `<div class="wide">${select("source_version_id", "Professional directory", [["", "Manual entry"], ...available.map((r) => [r.id, label(r)])])}</div>`
      : "";
  }
  document.addEventListener("change", (e) => {
    if (!e.target.matches("#fields select[name=source_version_id]") || !$("#fields [name=contact]"))
      return;
    const sourceRecord = byId(source, e.target.value);
    for (const [name, key] of [
      ["contact", "name"],
      ["phone", "phone"],
      ["specialty", "specialty"],
    ]) {
      const input = $(`#fields [name=${name}]`);
      input.value = sourceRecord?.[key] || "";
      input.readOnly = !!sourceRecord && name !== "specialty";
    }
  });
  window.enamelSources = { latest, root, usable, kinds, label, doctors };
})();
