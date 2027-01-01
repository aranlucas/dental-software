"use strict";
(() => {
  const {
    role,
    section,
    button: b,
    action,
    dialog,
    notice,
    note,
    remote,
    select,
    requestId,
    confirm,
    facts,
    actions,
    summary,
  } = workspace;
  const name = "Referral intake";
  let data = [],
    filter = "waiting",
    query = "";
  const stage = (r) =>
    r.decision
      ? r.decision.outcome === "record"
        ? "Recorded"
        : "Dismissed"
      : r.registration
        ? "Ready for review"
        : r.status === "closed"
          ? "Inquiry closed"
          : "Awaiting registration";
  const available = () => role("admin", "clinician");
  function clear() {
    data = [];
    filter = "waiting";
    query = "";
  }
  window.addEventListener("enamel-logout", clear);
  function draw() {
    data = [];
    return (
      toolbar(
        name,
        "Verify sender and chart details before filing. Ask reception to check missing or incorrect matches.",
        actions(
          role("admin") ? b("Welcome passes", "incoming-issue") : "",
          b("Refresh", "refresh"),
        ),
      ) +
      remote("consults/incoming", (result) => {
        data = result.items.sort(
          (a, b) =>
            Number(b.form.priority === "urgent" && !b.decision) -
            Number(a.form.priority === "urgent" && !a.decision),
        );
        return `<div class="consults">${summary([
          ["Waiting", data.filter((x) => !x.decision).length, "Unreviewed forms"],
          [
            "Urgent",
            data.filter((x) => !x.decision && x.form.priority === "urgent").length,
            "As marked by sender",
          ],
          [
            "Registered",
            data.filter((x) => !x.decision && x.registration).length,
            "Check the chart match",
          ],
          [
            "Recorded",
            data.filter((x) => x.decision?.outcome === "record").length,
            "Referral follow-up",
          ],
        ])}
   ${panel(
     "Incoming forms",
     `<div class="body"><div id="incoming-filter" class="rcm-filters">${select(
       "stage",
       "Queue",
       [
         ["waiting", "Needs review"],
         ["ready", "Registered"],
         ["urgent", "Urgent"],
         ["done", "Handled"],
         ["all", "All intake"],
       ],
       filter,
     )}${field("query", "Patient, sender or service", "search", query)}${b("Apply filters", "incoming-filter", "")}</div></div>` +
       list(),
   )}</div>`;
      })
    );
  }
  function list() {
    const items = data.filter((r) => {
      if (filter === "done" ? !r.decision : filter !== "all" && r.decision) return false;
      if (
        (filter === "ready" && !r.registration) ||
        (filter === "urgent" && r.form.priority !== "urgent")
      )
        return false;
      const f = r.form;
      return [
        f.name,
        f.author,
        f.source.name,
        f.specialty,
        f.request,
        r.registration?.name,
        f.id,
      ].some((v) =>
        String(v || "")
          .toLowerCase()
          .includes(query.toLowerCase()),
      );
    });
    if (!items.length) return `<div class="body">${notice("No referrals match this queue.")}</div>`;
    return table(
      ["Received", "Submitted patient", "Referring office", "Request", "Stage", "Review"],
      items.map((r) => {
        const f = r.form;
        return row([
          `${esc(f.received_on)}<small>Inquiry #${f.inquiry_id}</small>`,
          `<strong>${esc(f.name)}</strong><small>${esc(f.dob)}</small>`,
          `${esc(f.source.name)}<small>${esc(f.author)}</small>`,
          `${f.priority === "urgent" ? badge("Urgent") : ""} ${esc(f.specialty)}<small>${esc(f.request)}</small>`,
          esc(stage(r)),
          actions(
            b("Review form", "incoming-review:" + f.id),
            r.decision?.referral_id
              ? b("Open referral", "consult-open:" + r.decision.referral_id)
              : "",
          ),
        ]);
      }),
    );
  }
  function files(r) {
    if (!r.files?.length) return "";
    return `<div class="wide"><h3>Incoming files · ${r.files.length}</h3>
    ${r.files
      .map((f) => {
        const a = r.decision?.files?.find((x) => x.file_id === f.id);
        const title = `${f.title} · ${f.taken_on || "Undated"} · ${f.media_type} · ${Math.ceil(f.byte_count / 1024)} KiB`;
        return a
          ? `<p>${esc(title)} · ${a.outcome === "intake" ? "File intake #" + a.upload_id : "Discarded"}</p>`
          : workspace.check(
              "keep_" + f.id,
              "Send to File intake · " + title,
              "disabled data-intake-select",
            );
      })
      .join("")}
    ${r.decision ? "" : notice("Select only files for the confirmed patient. The originals need separate review in File intake. Unselected files will be discarded. Dismissing discards every file.") + workspace.check("confirm_files", "I reviewed the files to send or discard.", "required")}</div>`;
  }
  function applySelection(el) {
    const match = $("#form-chart-match");
    if (match) match.hidden = match.disabled = el.value !== "record";
    for (const check of document.querySelectorAll("#fields [data-intake-select]")) {
      check.disabled = el.value !== "record";
      if (check.disabled) check.checked = false;
    }
    const c = $("#fields [name=confirm_files]");
    if (c) c.checked = false;
  }
  function referralFiles(r) {
    const uploads = related("patient_uploads").filter((x) => x.intake?.referral_id === r.id);
    if (!uploads.length) return "";
    return panel(
      "From referral intake",
      `<div class="body">${uploads
        .map((u) => {
          const d = related("upload_reviews").find((x) => x.upload_id === u.id);
          return `<div class="consult-report"><b>${esc(u.title)}</b><small>${esc(u.intake.taken_on || "Undated")} · File intake #${u.id} · ${!d ? "Awaiting review" : d.decision === "filed" ? `Chart document #${d.document_id}` : "Declined"}</small></div>`;
        })
        .join("")}</div>`,
      b("Review office files", "upload-patient:" + r.patient_id),
    );
  }
  window.enamelIntakeFiles = referralFiles;

  function details(r) {
    const f = r.form,
      p = r.registration,
      s = r.current_source;
    return `<div class="wide"><h3>Form #${f.id} · ${esc(stage(r))}</h3>${facts({ "Submitted patient": `${f.name} · ${f.dob}`, Sender: f.author, "Referring office": `${f.source.name} · ${f.organization || "—"}`, Destination: f.office?.name || "Practice", Received: f.received_on, Priority: f.priority, Specialty: f.specialty, Service: f.request, Teeth: f.teeth.join(", ") || "Not specified" })}
  <h3>Submitted notes</h3><p class="uf-comment">${esc(f.reason)}</p>${facts({ "Current professional": s ? `${s.name} · ${s.organization || "—"} · ${s.phone || "No phone"}` : "Unavailable", "Chart match": p ? `#${p.patient_id} · ${p.name} · ${p.dob} · ${p.status}` : "No registered chart" })}
  ${s && s.version_id !== f.source.version_id ? notice("The directory entry has changed. Verify the updated contact before proceeding.") : ""}
  ${p && (p.name !== f.name || p.dob !== f.dob) ? notice("The submitted name or birth date differs from the chart. Check the match with the sender and reception before recording.") : ""}
  ${r.decision ? facts({ Outcome: r.decision.outcome, Reviewer: r.decision.recorded_by.name, Note: r.decision.note }) : ""}</div>`;
  }
  action("incoming-filter", () => {
    filter = $("#incoming-filter [name=stage]").value;
    query = $("#incoming-filter [name=query]").value.trim();
    render();
  });
  action("incoming-issue", () => workspace.go("Schedule", "Welcome passes"));
  action("incoming-review", (id) => {
    const r = data.find((x) => x.form.id === +id);
    if (!r) throw Error("Refresh the referral intake list.");
    const p = r.registration,
      canRecord = p && ["active", "prospective"].includes(p.status) && p.dob && r.current_source;
    if (r.decision) {
      dialog("Intake decision", details(r) + files(r), () => ({ skipReload: true }), "Done", true);
      return;
    }
    const key = requestId();
    dialog(
      "Review incoming referral",
      details(r) +
        (canRecord
          ? note(
              "Record creates an open referral for clinical follow-up. Check the registered chart and type its details below.",
            )
          : note(
              "Recording needs a registered active or prospective patient with a birth date, and a current professional in the source directory. You can return after reception completes registration.",
            )) +
        select(
          "outcome",
          "Decision",
          [
            ["", "Choose decision"],
            ...(canRecord ? [["record", "Record incoming referral"]] : []),
            ["dismiss", "Dismiss without filing"],
          ],
          "",
          "required",
        ) +
        (canRecord
          ? `<fieldset class="wide welcome-config" id="form-chart-match" hidden disabled><legend>Check the registered chart</legend>${field("patient_name", "Registered full name", "text", "", "required")}${field("dob", "Registered birth date", "date", "", "required")}${field("due_date", "Follow-up date", "date", localDate(), "required")}</fieldset>`
          : "") +
        files(r) +
        field("note", "Review note", "textarea", "", "required") +
        confirm(
          "I checked the sender, patient and proposed decision. The inquiry and appointment remain separate.",
        ),
      (d) =>
        api("consults/classify", {
          form_id: r.form.id,
          digest: r.digest,
          outcome: d.outcome,
          ...(d.outcome === "record"
            ? {
                patient_id: p.patient_id,
                patient_name: d.patient_name,
                dob: d.dob,
                due_date: d.due_date,
              }
            : {}),
          include: r.files.filter((f) => d["keep_" + f.id]).map((f) => f.id),
          confirm_files: !!d.confirm_files,
          note: d.note,
          confirm: !!d.confirm,
          request_id: key,
        }),
      "Save review",
      true,
    );
    $("#fields [name=outcome]").onchange = (e) => applySelection(e.target);
    for (const input of document.querySelectorAll("#fields [data-intake-select]"))
      input.onchange = () => {
        $("#fields [name=confirm_files]").checked = false;
      };
  });
  section("Inbox", "Team tasks", name, draw, available);
})();
