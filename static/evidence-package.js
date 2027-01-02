"use strict";
(() => {
  const {
    button: b,
    actions,
    action,
    role,
    dialog,
    note,
    notice,
    select,
    check,
    confirm,
    records,
    byId,
    requestId,
  } = workspace;
  const { types, find } = window.enamelEvidence;
  const admin = () => role("admin");
  const context = (r) => ({
    patient_id: r.patient_id,
    claim_id: r.claim_id,
    digest: r.digest,
    event_id: r.event_id,
  });
  const name = (r) => `Claim #${r.claim_id} · ${r.name} · ${r.service_date}`;
  const label = (d) => `#${d.id} · ${d.name}${d.service_date ? " · " + d.service_date : ""}`;
  const fileTypes = ["radiograph", "photo", "document", "eob"];
  const rowFor = (id) => {
    const r = find(id);
    if (!r || r.patient_id !== patientId) throw Error("Open this patient’s current request.");
    return r;
  };
  function control(r) {
    if (!["requested", "returned", "proposed", "approved"].includes(r.stage)) return "";
    if (r.patient_id !== patientId)
      return b("Open claim support", `jump:Chart:${r.patient_id}:Claim support`);
    if (["requested", "returned"].includes(r.stage))
      return b("Prepare material", `ep-choose:${r.claim_id}`, "");
    return [
      b(
        r.stage === "approved" ? "Approved package" : "Review selection",
        `ep-review:${r.claim_id}`,
        "",
      ),
      admin() ? b("Return for changes", `ep-back:${r.claim_id}`) : "",
    ].join("");
  }
  window.enamelClaimPackage = { control, manifest };
  const docChoices = (r) =>
    related("documents")
      .filter((d) => ["image/png", "image/jpeg", "application/pdf"].includes(d.media_type))
      .map((d) => {
        const choices = fileTypes.filter(
          (k) =>
            r.needs.includes(k) &&
            (d.media_type !== "application/pdf" || ["eob", "document"].includes(k)),
        );
        if (!choices.length) return "";
        return `<div class="ep-document">${select("file_" + d.id, label(d), [["", "Leave out"], ...choices.map((k) => [k, types[k]])], "", `data-ep-file="${d.id}"`)}<small>${esc(d.category || "Original")} · ${esc(d.media_type)}</small></div>`;
      })
      .join("");
  function form(r) {
    const files = r.needs.some((k) => fileTypes.includes(k));
    const exams = related("perio_exams");
    const signed = related("signed_notes").slice().reverse();
    return `<div class="wide" id="ep-pick"><div class="ep-box"><b>${esc(name(r))}</b><p>${r.needs.map((k) => esc(types[k])).join(" · ")}</p><small>${esc(r.note || byId("claim_attachment_events", r.event_id)?.note || "")}</small></div>
    ${files ? `<h3>Chart files</h3>${notice("Select up to 10 original PNG, JPEG or PDF files, 20 MiB in total. Check embedded details. Viewer crops, masks and annotations do not change the original.")}<div class="ep-choices">${docChoices(r) || "<p>No eligible files. Check Imaging first.</p>"}</div>` : ""}
    ${
      r.needs.includes("perio")
        ? select(
            "perio",
            "Final periodontal exam",
            [
              ["", "Select an exam"],
              ...exams
                .filter((x) => x.status === "final" && !exams.some((y) => y.corrects_id === x.id))
                .reverse()
                .map((x) => [x.id, `${x.exam_date} · ${x.provider} · #${x.id}`]),
            ],
            "",
            "required",
          )
        : ""
    }
    ${
      r.needs.includes("narrative")
        ? `
      ${select("note_id", "Signed note for reference", [["", "Write a new narrative"], ...signed.map((n) => [n.id, `${n.service_date} · ${n.title} · #${n.id}`])])}
      <div id="ep-note"></div>
      ${field("body", "Clinical narrative", "textarea", "", "required maxlength=4000")}
      <small>Only the narrative above goes in the package. Source notes and addenda stay in the chart.</small>`
        : ""
    }
    ${b("Preview selection", "ep-preview")}
    </div><div class="wide" id="ep-preview" aria-live="polite"></div>`;
  }
  function readNote() {
    const id = +$("#ep-pick [name=note_id]")?.value;
    const box = $("#ep-note");
    if (!box) return;
    const n = related("signed_notes").find((x) => x.id === id);
    if (!n) {
      box.innerHTML = "";
      return;
    }
    const endorsements = related("note_endorsements").filter((e) => e.signed_note_id === id);
    box.innerHTML = `<div class="ep-source"><b>Reference only · ${esc(n.provider)}</b><p>${esc(n.body)}</p>${endorsements.map((e) => `<b>${esc(e.action)} · ${esc(e.recorded_by.name)}</b><p>${esc(e.body || "")}</p>`).join("")}</div>`;
  }
  function selection() {
    const f = Object.fromEntries(new FormData($("#form")));
    const documents = Array.from(document.querySelectorAll("#ep-pick [data-ep-file]"))
      .filter((x) => x.value)
      .map((x) => {
        const doc = byId("documents", x.dataset.epFile);
        if (!doc || doc.patient_id !== patientId) throw Error("Refresh this patient’s chart.");
        return { kind: x.value, document_id: doc.id, revision: doc.revision };
      });
    const exam = byId("perio_exams", f.perio);
    const n = +f.note_id || null;
    const end = related("note_endorsements").findLast((e) => e.signed_note_id === n);
    return {
      documents,
      perio: exam ? { id: exam.id, revision: exam.revision } : null,
      narrative: "body" in f ? { text: f.body, note_id: n, last_id: end?.id || null } : null,
    };
  }
  const sign = (v) => (v === true ? "Yes" : v === false ? "No" : v == null ? "—" : esc(v));
  const listValues = (t, key) => t.sites.map((s) => `<span>${sign(s[key])}</span>`).join("");
  function chart(p) {
    if (!p) return "";
    const fields = [
      ["site", "Site"],
      ["probing_depth_mm", "Depth, mm"],
      ["gingival_margin_mm", "Margin, mm"],
      ["bleeding", "Bleeding"],
      ["suppuration", "Suppuration"],
      ["plaque", "Plaque"],
      ["calculus", "Calculus"],
      ["mgj_mm", "MGJ, mm"],
      ["furcation_grade", "Site grade"],
    ];
    return `<section><h3>Periodontal chart · ${esc(p.date)}</h3><small>${esc(p.provider)} · ${p.margin_convention === "coronal_positive" ? "Positive margins are coronal" : "No margin convention recorded"}</small>
    ${p.teeth
      .map(
        (
          t,
        ) => `<div class="ep-tooth"><b>Tooth ${esc(t.tooth)} · ${esc(t.status)}</b><p>Mobility ${sign(t.mobility)} · Furcation ${sign(t.furcation)} · Implant ${sign(t.implant)}</p>
      ${t.sites.length ? `<div class="ep-measures">${fields.map(([k, label]) => `<span>${label}</span>${listValues(t, k)}`).join("")}</div>` : ""}</div>`,
      )
      .join("")}</section>`;
  }
  function manifest(p, chosen) {
    const m = p.manifest;
    const docs = m.documents
      .map((d, i) => {
        const id = chosen[i].document_id,
          original = byId("documents", id);
        if (original?.patient_id !== patientId)
          throw Error("Refresh the current chart and review again.");
        return `<figure><figcaption>${esc(d.path)} · ${d.byte_count.toLocaleString()} bytes ${d.date ? "· " + esc(d.date) : ""}</figcaption>
       ${d.media_type === "application/pdf" ? "" : `<img alt="Selected image ${i + 1}" data-enamel-image="${id}">`}
       <a data-document="${id}" href="/api/documents/${id}/file" data-filename="${esc(original.name)}">Review original ${i + 1}</a>
       </figure>`;
      })
      .join("");
    return `<article class="ep-packet"><h3>${esc(m.patient)} · ${esc(m.dob || "Birth date unavailable")}</h3><small>Claim #${m.claim_id} · Service date ${esc(m.service_date)}</small>
     <p>${m.procedures.map((l) => [l.code, l.tooth ? `Tooth ${l.tooth}` : "", l.surfaces].filter(Boolean).map(esc).join(" · ")).join("<br>")}</p>
     ${m.narrative ? `<h3>Clinical narrative</h3><p>${esc(m.narrative)}</p>` : ""}
     ${docs}${chart(m.perio)}
     ${m.reviewed_by ? `<p>Reviewed by ${esc(m.reviewed_by)} · ${esc(date(m.signed_at))}</p>` : ""}
     </article>`;
  }
  let active = null;
  function clear() {
    active = null;
  }
  window.addEventListener("enamel-logout", clear);
  $("#dialog").addEventListener("close", () => {
    if (!$("#dialog").open) clear();
  });
  action("ep-choose", (id) => {
    const r = rowFor(id),
      ctx = { r, id: requestId(), version: 0 };
    active = ctx;
    dialog(
      "Prepare claim material",
      form(r) +
        confirm(
          "I reviewed each original, the patient and these exact contents for clinical release.",
        ),
      () => {
        if (
          active !== ctx ||
          !ctx.view ||
          JSON.stringify(selection()) !== JSON.stringify(ctx.selection)
        )
          throw Error("Preview this selection again before signing.");
        return api("evidence/propose", {
          ...context(r),
          selection: ctx.selection,
          packet_digest: ctx.view.packet_digest,
          request_id: ctx.id,
          confirm: true,
        });
      },
      "Sign selection",
      true,
    );
  });
  document.addEventListener("input", (e) => {
    if (!active || !e.target.closest?.("#ep-pick")) return;
    active.view = null;
    active.version++;
    $("#ep-preview").innerHTML = "";
    $("#form [name=confirm]").checked = false;
    if (e.target.name === "note_id") readNote();
  });
  action("ep-preview", async () => {
    const ctx = active;
    if (!ctx) return;
    const version = ++ctx.version;
    ctx.view = null;
    $("#form-error").textContent = "";
    $("#ep-preview").innerHTML = notice("Checking selected contents…");
    $("#form [name=confirm]").checked = false;
    try {
      const form = selection();
      const p = await api("evidence/preview", { ...context(ctx.r), selection: form });
      if (active !== ctx || ctx.version !== version || !$("#ep-preview")) return;
      $("#ep-preview").innerHTML = manifest(p, form.documents);
      ctx.selection = form;
      ctx.view = p;
    } catch (e) {
      if (active !== ctx || ctx.version !== version || !$("#ep-preview")) return;
      $("#ep-preview").innerHTML = notice(e.message);
    }
    $("#ep-preview").scrollIntoView({ block: "start" });
  });
  action("ep-back", (id) => {
    const r = rowFor(id),
      request = requestId();
    dialog(
      "Return for changes",
      note(
        `${name(r)}. This stops release of the current package. The assigned clinician and billing team will see your reason.`,
      ) +
        field("note", "Reason for returning", "text", "", "required maxlength=400") +
        confirm("I checked the patient and request."),
      (f) =>
        api("evidence/decision", {
          ...context(r),
          request_id: request,
          status: "returned",
          note: f.note,
          confirm: true,
        }),
      "Return selection",
    );
  });
  action("ep-review", async (id) => {
    const r = rowFor(id),
      epoch = window.enamelSessionEpoch,
      node = $("#ev-work");
    const p = await api("evidence/review", context(r));
    if (epoch !== window.enamelSessionEpoch || !node?.isConnected || patientId !== r.patient_id)
      return;
    const article = `<div class="wide">${manifest(p, p.documents)}</div>`;
    if (!admin()) {
      dialog("Signed clinical selection", article, () => ({ skipReload: true }), "Done", true);
      return;
    }
    const key = requestId(),
      release = r.stage === "approved";
    const intro = release
      ? note(
          `${name(r)}. Approved for ${p.recipient} until ${date(p.expires_at)}. The ZIP is unencrypted. Downloading does not send it or mark it as delivered.`,
        ) +
        `<div class="wide">${actions(b("Download approved ZIP", `ep-download:${id}`, ""))}<small id="ep-download-state" aria-live="polite"></small></div>`
      : note(
          `${name(r)}. Check each file and confirm who should receive this selection. Approval lasts seven days. Publishing an outside reference requires a separate action.`,
        );
    const inputs = release
      ? field(
          "reference",
          "Outside attachment reference",
          "text",
          "",
          "required minlength=2 maxlength=30 autocomplete=off",
        )
      : field("recipient", "Intended recipient", "text", "", "required maxlength=100");
    dialog(
      release ? "Approved claim material" : "Review clinical selection",
      intro +
        article +
        inputs +
        field(
          "note",
          release ? "Outside delivery note" : "Approval note",
          "text",
          "",
          "required maxlength=400",
        ) +
        note(
          "Use test information only. Billing sees this note. Keep clinical information in the reviewed material.",
        ) +
        confirm(
          release
            ? "I verified outside delivery to the approved recipient and checked the reference."
            : "I checked the recipient, patient and all contents, including any embedded data.",
        ),
      (f) =>
        api("evidence/decision", {
          ...context(r),
          request_id: key,
          confirm: true,
          packet_digest: p.packet_digest,
          note: f.note,
          ...(release
            ? { status: "external", reference: f.reference }
            : { status: "approved", recipient: f.recipient }),
        }),
      release ? "Record outside delivery" : "Approve package",
      true,
    );
  });
  action("ep-download", async (id) => {
    const r = rowFor(id),
      epoch = window.enamelSessionEpoch,
      box = $("#ep-download-state");
    const live = () =>
      epoch === window.enamelSessionEpoch &&
      box?.isConnected &&
      $("#dialog")?.open &&
      patientId === r.patient_id;
    if (!live()) return;
    $("#form-error").textContent = "";
    box.textContent = "Checking approval and originals…";
    try {
      if (window.__TAURI__?.core?.invoke) {
        const path = await window.__TAURI__.core.invoke("save_claim_attachment", {
          id: r.event_id,
          sessionToken: window.enamelSessionToken,
        });
        if (live()) box.textContent = path ? `Saved to ${path}` : "Save cancelled.";
        return;
      }
      const response = await fetch(`/api/evidence/${r.event_id}/archive`);
      if (!response.ok) throw Error((await response.json()).error || "Unable to prepare the ZIP.");
      if (response.headers.get("content-type") !== "application/zip")
        throw Error("Check the package and approval.");
      const blob = await response.blob();
      if (!live()) return;
      const link = document.createElement("a");
      link.href = URL.createObjectURL(blob);
      link.download = `enamel-attachments-${r.event_id}.zip`;
      document.body.append(link);
      link.click();
      link.remove();
      setTimeout(() => URL.revokeObjectURL(link.href), 30000);
      box.textContent = "Download started. Check the saved copy before recording delivery.";
    } catch (e) {
      if (live()) box.textContent = e?.message || String(e);
    }
  });
})();
