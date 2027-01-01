"use strict";
(() => {
  const {
    role,
    section,
    action,
    records: rows,
    button: b,
    actions,
    dialog,
    check,
    select,
    confirm,
    note,
    notice,
    requestId,
    paper,
    download,
    facts,
    go,
    summary,
  } = workspace;
  const write = () => role("admin", "clinician"),
    canRead = () => write() || role("read_only");
  const decisions = (i) =>
    rows("prior_reviews").filter((r) => r.patient_id === i.patient_id && r.prior_id === i.id);
  const last = (i) => decisions(i).at(-1),
    status = (i) => last(i)?.status || "needs_review",
    active = (i) => !["superseded", "entered_in_error"].includes(status(i));
  const entry = (id) => related("prior_care").find((i) => i.id === Number(id));
  const kinds = [
    ["procedure", "Procedure"],
    ["visit", "Visit"],
    ["note", "Note"],
  ];
  let filter = "",
    queue = false;
  const memo = {};
  function chart(tooth) {
    if (!canRead() || !current()) return [];
    if (
      memo.entries !== state.prior_care ||
      memo.events !== state.prior_reviews ||
      memo.patient !== patientId
    ) {
      memo.entries = state.prior_care;
      memo.events = state.prior_reviews;
      memo.patient = patientId;
      const reviews = new Map(related("prior_reviews").map((r) => [r.prior_id, r]));
      memo.visible = related("prior_care")
        .filter(
          (i) =>
            i.record_type === "procedure" &&
            i.tooth &&
            reviews.get(i.id)?.status === "reviewed" &&
            reviews.get(i.id)?.display_on_chart,
        )
        .map((i) => ({
          status: "existing",
          tooth: i.tooth,
          code: i.code || "Prior care",
          surfaces: i.surfaces,
          description: i.description,
          service_date: i.service_date,
          prior_source: i.source,
        }));
    }
    return memo.visible.filter((i) => !tooth || i.tooth === tooth);
  }
  window.enamelPrior = Object.freeze({ chart });
  window.addEventListener("enamel-logout", () => {
    for (const k of Object.keys(memo)) delete memo[k];
    queue = false;
    filter = "";
  });
  function details(i) {
    return `<div class="prior-details">${facts({ Source: i.source, Reference: i.reference, Provider: i.provider, Code: i.code, Tooth: i.tooth, Surfaces: i.surfaces, Evidence: i.document_name, Referral: i.referral_contact, Replaces: i.replaces_id && `#${i.replaces_id}`, Correction: i.correction_reason, "Entered by": i.recorded_by?.name, Recorded: date(i.created_at) })}
   ${i.body ? `<p>${esc(i.body)}</p>` : ""}${decisions(i)
     .map(
       (r) =>
         `<div class="prior-decision">${badge(r.status)} <small>${esc(r.recorded_by?.name)} · ${esc(date(r.created_at))}</small><p>${esc(r.reason)}${r.replacement_id ? ` · New record #${r.replacement_id}` : ""}${r.display_on_chart ? " · Displayed on chart" : ""}</p></div>`,
     )
     .join("")}</div>`;
  }
  function card(i, printing = false) {
    const reviewer = write() && active(i) && !printing;
    return `<section class="prior-record"><div class="prior-heading"><div><small>${esc(i.service_date)} · ${esc(i.record_type)} #${i.id}</small><h3>${esc(i.description)}</h3><p>${esc(i.source)}${i.tooth ? ` · Tooth ${esc(i.tooth)} ${esc(i.surfaces)}` : ""}</p></div><div>${badge(status(i))}${last(i)?.display_on_chart ? badge("on chart") : ""}</div></div>
     ${printing ? details(i) : `<details class="prior-history"><summary>Source and review history</summary>${details(i)}</details>${actions(reviewer ? b("Review record", `prior-review:${i.id}`, "") + b("Correct record", `prior-add:${i.id}`) : "", i.document_id ? b("Documents", `jump:Imaging:${i.patient_id}:Documents`) : "")}`}</section>`;
  }
  function sorted() {
    return related("prior_care")
      .filter((i) => !filter || status(i) === filter)
      .sort((a, b) => b.service_date.localeCompare(a.service_date) || b.id - a.id);
  }
  function practiceQueue(items) {
    return panel(
      "Practice review queue",
      table(
        ["Patient", "Date", "Reported care", "Source", ""],
        items.map((i) =>
          row([
            `${esc(patient(i.patient_id)?.name)} · #${i.patient_id}`,
            esc(i.service_date),
            esc(i.description),
            esc(i.source),
            b("Open records", `prior-open:${i.patient_id}`),
          ]),
        ),
      ),
    );
  }
  function draw() {
    const reports = rows("prior_care").filter((i) => status(i) === "needs_review"),
      items = sorted();
    const title = toolbar(
      "Prior care",
      queue
        ? "Reports and outside records awaiting review across the practice."
        : esc(current()?.name || "Select a patient"),
      b(queue ? "Current patient" : `Review queue (${reports.length})`, "prior-queue") +
        (!queue && current()
          ? (items.length ? b("Print prior care", "prior-print") : "") +
            (write() ? b("Record prior care", "prior-add", "") : "")
          : ""),
    );
    if (queue) return title + practiceQueue(reports);
    if (!current()) return title + notice("Select a patient to review earlier care.");
    return (
      title +
      `<div class="prior-tools">${select(
        "prior_filter",
        "Review status",
        [
          ["", "All records"],
          ["needs_review", "Needs review"],
          ["reviewed", "Reviewed"],
          ["superseded", "Superseded"],
          ["entered_in_error", "Entered in error"],
        ],
        filter,
        "id=prior-filter",
      )}<p>Reported care stays separate from billing. Review a tooth procedure to show it as existing work on the chart.</p></div>` +
      (items.length
        ? items.map((i) => card(i)).join("")
        : notice("No prior care matches this selection."))
    );
  }
  section("Chart", "Chart & history", "Prior care", draw, canRead);
  action("prior-open", (id) => {
    filter = "needs_review";
    queue = false;
    go("Chart", "Prior care", Number(id));
  });
  action("prior-queue", () => {
    queue = !queue;
    filter = "";
    go("Chart", "Prior care");
  });
  document.addEventListener("change", (e) => {
    if (e.target.id === "prior-filter") {
      filter = e.target.value;
      go("Chart", "Prior care");
    }
  });
  action("prior-print", () =>
    paper(
      "Prior care",
      `<article><h2>${esc(current().name)} · #${patientId}</h2><p>Prior care · ${esc(filter.replaceAll("_", " ") || "All records")} · ${esc(localDate())}</p>${sorted()
        .map((i) => card(i, true))
        .join("")}</article>`,
    ),
  );
  action("prior-add", (id) => {
    const old = id ? entry(id) : null,
      pid = patientId,
      request_id = requestId();
    if (!write() || !current() || (id && (!old || !active(old))))
      throw Error("Reopen an active record on the selected chart.");
    const i = old || {},
      last_review_id = old ? (last(old)?.id ?? null) : null;
    dialog(
      old ? "Correct prior record" : "Record prior care",
      note(
        `${current().name} · #${pid}. This historical entry requires separate review before appearing on the odontogram.`,
      ) +
        select(
          "record_type",
          "Record type",
          kinds,
          i.record_type || "procedure",
          'id="prior-type"',
        ) +
        field(
          "service_date",
          "Date of care",
          "date",
          i.service_date || "",
          `required max="${localDate()}" ${current().dob ? `min="${esc(current().dob)}"` : ""}`,
        ) +
        field(
          "source",
          "Source office or informant",
          "text",
          i.source || "",
          "required maxlength=300",
        ) +
        field("reference", "Source reference", "text", i.reference || "", "maxlength=300") +
        field("description", "Description", "text", i.description || "", "required maxlength=300") +
        field("provider", "Original provider", "text", i.provider || "", "maxlength=300") +
        field("tooth", "Universal tooth", "text", i.tooth || "", "maxlength=2") +
        field("code", "Original procedure code", "text", i.code || "", "maxlength=100") +
        field("surfaces", "Reported surfaces", "text", i.surfaces || "", "maxlength=7") +
        select(
          "document_id",
          "Source document",
          [["", "None"], ...related("documents").map((d) => [d.id, `${d.name} #${d.id}`])],
          i.document_id,
        ) +
        select(
          "referral_id",
          "Related referral",
          [
            ["", "None"],
            ...related("referrals").map((r) => [r.id, `${r.contact} · ${r.specialty} #${r.id}`]),
          ],
          i.referral_id,
        ) +
        field("body", "Historical text", "textarea", i.body || "", "maxlength=20000") +
        (old
          ? field(
              "reason",
              "Correction reason",
              "textarea",
              "",
              "required minlength=3 maxlength=1500",
            )
          : "") +
        confirm("I checked the patient and transcribed the source. This does not create a charge."),
      async (d) => {
        const { confirm, reason, ...item } = d;
        for (const k of ["document_id", "referral_id"]) item[k] = item[k] ? Number(item[k]) : null;
        await api("prior/record", {
          patient_id: pid,
          request_id,
          confirm: !!confirm,
          item,
          ...(old ? { replaces_id: old.id, last_review_id, reason } : {}),
        });
        filter = "";
      },
      old ? "Save replacement" : "Save prior record",
      true,
    );
    const kind = $("#prior-type"),
      sync = () => {
        for (const name of ["code", "surfaces"])
          $("#form").elements[name].disabled = kind.value !== "procedure";
        $("#form").elements.body.required = kind.value === "note";
      };
    kind.onchange = sync;
    sync();
  });
  action("prior-review", (id) => {
    const i = entry(id);
    if (!i || !active(i) || !write()) throw Error("Choose an active record on this chart.");
    const prior = last(i),
      request_id = requestId();
    dialog(
      "Review prior care",
      `<div class="wide prior-source" tabindex="0" autofocus><h3>${esc(current().name)} · ${esc(i.service_date)}</h3><p>${esc(i.description)}</p>${details(i)}</div>` +
        select(
          "status",
          "Review decision",
          [
            ["reviewed", "Reviewed"],
            ["needs_review", "Needs review"],
            ["entered_in_error", "Entered in error"],
          ],
          "reviewed",
          "id=prior-status",
        ) +
        (i.record_type === "procedure" && i.tooth
          ? check(
              "display",
              `Display as existing work on tooth ${i.tooth}`,
              prior?.display_on_chart ? "checked" : "",
            )
          : "") +
        field("reason", "Review note", "textarea", "", "required minlength=3 maxlength=1500") +
        confirm(
          "I checked the source and chart. An error designation removes any marking and retains the history.",
        ),
      async (d) => {
        await api("prior/review", {
          patient_id: i.patient_id,
          request_id,
          prior_id: i.id,
          last_review_id: prior?.id ?? null,
          status: d.status,
          display_on_chart: d.display === "on",
          reason: d.reason,
          confirm: true,
        });
        filter = "";
      },
      "Save review",
      true,
    );
    const display = $("#form").elements.display;
    if (display)
      $("#prior-status").onchange = () => {
        display.disabled = $("#prior-status").value !== "reviewed";
        if (display.disabled) display.checked = false;
      };
    $("#fields").scrollTop = 0;
  });
  const headers = [
    "external_id",
    "record_id",
    "record_type",
    "service_date",
    "source",
    "provider",
    "description",
    "tooth",
    "surfaces",
    "code",
    "body",
  ];
  const example = () =>
    download(
      "prior-care-template",
      [
        headers,
        [
          "A001",
          "PR-01",
          "procedure",
          "2020-01-12",
          "Fictional Dental North",
          "Dr. Example",
          "Previous restoration",
          "14",
          "MO",
          "DEMO-OLD",
          "Transcribed from prior chart.",
        ],
        [
          "A001",
          "NT-02",
          "note",
          "2020-02-16",
          "Fictional Dental North",
          "",
          "Follow-up note",
          "",
          "",
          "",
          "Previous notes from fictional practice.",
        ],
      ],
      "csv",
    );
  function importPage() {
    const sources = [...new Set(rows("patient_source_ids").map((l) => l.source))],
      batches = rows("history_imports").slice().reverse();
    return `<div class="migration">${toolbar("History import", "Load a fictional clinical archive for separate review.", b("Download history template", "prior-template"))}
     ${
       sources.length
         ? `<div class="migrate-card"><h3>Earlier procedures, notes and visits</h3><p>Use up to 500 CSV or tab-delimited rows. Enter procedure, visit or note for the record type, a date in YYYY-MM-DD format, and identify the source of each entry. Batch imports start in the Prior care review queue.</p>
     <div class="migrate-entry">${select("prior_source", "Source system", sources, sources.at(-1), "id=prior-source")}<label>History file<input id="prior-file" type=file accept=".csv,.tsv,.txt"></label>${b("Review history file", "prior-prepare", "")}</div></div>`
         : notice("Import or link the patient roster first.") +
           b("Open patient import", "prior-roster")
     }
     ${
       batches.length
         ? panel(
             "Imported history",
             table(
               ["Source", "Date", "Patients", "Procedures", "Notes", "Visits", ""],
               batches.map((r) =>
                 row([
                   esc(r.source),
                   esc(date(r.created_at)),
                   r.patients,
                   r.counts.procedure,
                   r.counts.note,
                   r.counts.visit,
                   b("Export IDs", `prior-export:${r.id}`),
                 ]),
               ),
             ),
             b("Open review queue", "prior-queued", ""),
           )
         : ""
     }</div>`;
  }
  section("Manage", "Practice setup", "History import", importPage, () => role("admin"));
  action("prior-template", example);
  action("prior-roster", () => go("Manage", "Patient import"));
  action("prior-queued", () => {
    queue = true;
    go("Chart", "Prior care");
  });
  action("prior-export", (id) => {
    const batch = rows("history_imports").find((r) => r.id === Number(id));
    return download(
      `prior-care-${id}`,
      [
        ["source", "external_id", "record_id", "patient_id", "prior_id", "current_status"],
        ...batch.items.map((i) => [
          batch.source,
          i.external_id,
          i.record_id,
          i.patient_id,
          i.id,
          status(i),
        ]),
      ],
      "csv",
    );
  });
  action("prior-prepare", async () => {
    const box = $("#prior-file"),
      source = $("#prior-source").value;
    const { data } = await window.enamelMigration.fileData(box);
    if (!box.isConnected || !role("admin")) return;
    const cols = data.headers.map((s) => s.toLowerCase());
    if (
      cols.some((h) => !headers.includes(h)) ||
      !["external_id", "record_id", "record_type", "service_date", "description", "source"].every(
        (k) => cols.includes(k),
      )
    )
      throw Error("Match the history template headers and exclude billing and status fields.");
    const plan = {
      source,
      rows: data.lines.map((line) => Object.fromEntries(cols.map((k, i) => [k, line[i].trim()]))),
    };
    const { review: r, digest } = await api("migration/history/preview", plan);
    if (!box.isConnected || !role("admin")) return;
    const request_id = requestId();
    dialog(
      "Confirm history import",
      `<div class="wide prior-confirm" tabindex="0" autofocus><h3>${esc(r.source)}</h3>${summary([
        ["Patients", r.patients],
        ["Procedures", r.counts.procedure],
        ["Visits", r.counts.visit],
        ["Notes", r.counts.note],
      ])}
    ${table(
      ["Patient · source ID", "Date · type", "Source", "Reported history"],
      r.rows.map(({ item: i, ...m }) =>
        row([
          `${esc(m.name)} · #${i.patient_id}<br>${esc(m.external_id)} · ${esc(m.dob || "No DOB")}`,
          `${esc(i.service_date)}<br>${esc(i.record_type)} · ${esc(i.reference)}`,
          `${esc(i.source)}<br>${esc(i.provider)}`,
          `<b>${esc(i.description)}</b>${i.tooth ? ` · #${esc(i.tooth)} ${esc(i.surfaces)}` : ""}${i.code ? " · " + esc(i.code) : ""}${i.body ? `<details class="prior-source"><summary>View note</summary><p>${esc(i.body)}</p></details>` : ""}`,
        ]),
      ),
    )}</div>` +
        confirm(
          "I verified these fictional sources and identities. Each entry will require clinical review.",
        ),
      async () => api("migration/history/apply", { plan, digest, request_id, confirm: true }),
      "Import history",
      true,
    );
    $("#fields").scrollTop = 0;
  });
})();
