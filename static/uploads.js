"use strict";
(() => {
  const {
    role,
    action,
    button: b,
    actions,
    section,
    go,
    select,
    notice,
    dialog,
    confirm,
    check,
    requestId,
    records,
    byId,
    facts,
  } = workspace;
  const incoming = "Incoming files",
    inbox = "File intake";
  const kinds = {
    insurance: "Insurance card",
    referral: "Referral letter",
    clinical: "Clinical document or photo",
    other: "Other",
  };
  const destinations = {
    insurance: "Insurance",
    referral: "Referrals",
    clinical: "Clinical",
    other: "Patient correspondence",
  };
  const available = () => role("clinician", "admin", "read_only");
  const manage = () => role("clinician", "admin");
  const resolution = (id) => records("upload_reviews").find((r) => r.upload_id === id);
  const ref = (u) => ({ patient_id: u.patient_id, upload_id: u.id, digest: u.digest });
  const docType = (u) => u.media_type.split("/")[1].toUpperCase();
  const fmt = (u) => `${docType(u)} · ${Math.ceil(u.byte_count / 1024).toLocaleString()} KB`;
  const pending = () => records("patient_uploads").filter((u) => !resolution(u.id));
  const status = (r) => (r ? (r.decision === "filed" ? "Filed" : "Declined") : "Awaiting review");
  function item(u, personal) {
    const r = resolution(u.id),
      p = patient(u.patient_id);
    const doc = r?.document_id && byId("documents", r.document_id);
    const from =
      u.intake ||
      records("specialist_replies").find(
        (s) => s.upload_id === u.id && s.patient_id === u.patient_id,
      );
    return `<article class="uf-item">
   <div class="uf-info"><div><small>${esc(date(u.created_at))} · ${esc(u.intake ? "Referring office" : u.recorded_by?.role === "specialist" ? "Specialist reply" : kinds[u.kind])} · ${esc(fmt(u))}</small>
   ${!personal ? person(p) : ""}<h3>${esc(u.title)}</h3></div>${badge(status(r))}</div>
   ${u.comment ? `<p class="uf-comment">${esc(u.comment)}</p>` : ""}
   ${r ? `<p class="muted">${esc(date(r.created_at))} · ${esc(r.recorded_by.name)} · ${doc ? `Document #${doc.id} · ${esc(doc.name)}` : esc(r.reason)}</p>` : ""}
   ${actions(
     !personal ? b("Open patient uploads", "upload-patient:" + u.patient_id) : "",
     from ? b("Referral #" + from.referral_id, "consult-open:" + from.referral_id) : "",
     personal && doc ? b("Open documents", "upload-documents") : "",
     !r && personal && manage()
       ? b("Decline upload", "upload-decline:" + u.id) +
           b("Review for chart", "upload-file:" + u.id, "")
       : "",
   )}</article>`;
  }
  function board() {
    const list = pending().reverse();
    return `<div id="uf-inbox">${toolbar(inbox, `${list.length} pending · All patients`, b("Refresh", "refresh"))}
  ${panel(
    "Awaiting review",
    `<div class="body">${notice("Open the corresponding patient chart to review each submission. Patient uploads stay separate from the document library until accepted.")}
  ${list.length ? `<div class="rcm-filters">${field("uf_search", "Patient or title", "search", "", "autocomplete=off")}${select("uf_kind", "Upload type", [["", "All types"], ...Object.entries(kinds)])}</div><div id="uf-pending">${list.map((u) => `<div data-uf-id="${u.id}">${item(u, false)}</div>`).join("")}</div><p id="uf-empty" hidden>No pending files match.</p>` : notice("No uploads are waiting for review.")}</div>`,
  )}</div>`;
  }
  function chart() {
    const p = current();
    if (!p) return notice("Choose a patient to review uploads.");
    const all = related("patient_uploads").reverse(),
      waiting = all.filter((u) => !resolution(u.id)),
      closed = all.filter((u) => resolution(u.id));
    return `<div id="uf-chart">${toolbar(incoming, `${esc(p.name)} · ${esc(p.dob || "No birth date recorded")} · Chart #${p.id}`, actions(b("File intake", "upload-inbox"), b("Refresh", "refresh"), manage() ? b("Create upload pass", "upload-pass", "") : ""))}
    ${panel("Awaiting review", `<div class="body">${waiting.length ? waiting.map((u) => item(u, true)).join("") : notice("No files are waiting for this patient.")}</div>`)}
    ${panel("Review history", `<div class="body">${closed.length ? closed.map((u) => item(u, true)).join("") : notice("The file and reviewer will appear here after a decision.")}</div>`)}</div>`;
  }
  section("Inbox", "Team tasks", inbox, board, available);
  section("Imaging", "Gallery", incoming, chart, available);
  document.addEventListener("input", (ev) => {
    if (!ev.target.closest("#uf-inbox")) return;
    const q = $("#uf-inbox [name=uf_search]").value.trim().toLowerCase(),
      kind = $("#uf-inbox [name=uf_kind]").value;
    for (const n of document.querySelectorAll("#uf-inbox [data-uf-id]")) {
      const u = byId("patient_uploads", +n.dataset.ufId);
      n.hidden =
        (kind && u.kind !== kind) ||
        ![u.title, patient(u.patient_id)?.name].some((v) => (v || "").toLowerCase().includes(q));
    }
    $("#uf-empty").hidden = !!$("#uf-inbox [data-uf-id]:not([hidden])");
  });
  action("upload-patient", (id) => go("Imaging", incoming, +id || patientId));
  action("upload-documents", () => go("Imaging", "Documents"));
  action("upload-inbox", () => go("Inbox", inbox));
  function own(id) {
    const u = related("patient_uploads").find((e) => e.id === +id);
    if (!u || resolution(u.id)) throw Error("Refresh and choose a pending upload on this chart.");
    return u;
  }
  function details(u) {
    const p = current();
    return `<div class="wide">${facts({ Patient: `${p.name} · #${p.id}`, "Birth date": p.dob || "Unknown", [u.intake ? "Office title" : u.recorded_by?.role === "specialist" ? "Specialist title" : "Patient title"]: u.title, Type: `${kinds[u.kind]} · ${fmt(u)}`, [u.intake || u.recorded_by?.role === "specialist" ? "Intake note" : "Patient comment"]: u.comment || "None" })}</div>`;
  }
  action("upload-decline", (id) => {
    const u = own(id),
      req = requestId();
    dialog(
      "Decline upload",
      details(u) +
        `<div class="wide">${notice("This permanently removes the pending file. Its submission details and this decision stay in the record. The patient sees the filing status only.")}</div>` +
        field("reason", "Private reason", "text", "", "required maxlength=500") +
        confirm("Decline this upload and remove the staged copy."),
      (d) =>
        api("uploads/review", {
          ...ref(u),
          request_id: req,
          decision: "declined",
          reason: d.reason,
          confirm: !!d.confirm,
        }),
      "Decline and remove",
    );
  });
  let url = "";
  function clear() {
    if (url) URL.revokeObjectURL(url);
    url = "";
  }
  $("#dialog").addEventListener("close", clear);
  window.addEventListener("enamel-logout", clear);
  action("upload-file", (id) => {
    const u = own(id),
      req = requestId(),
      pdf = u.media_type === "application/pdf";
    dialog(
      "Review for chart",
      details(u) +
        `<div id="uf-preview" class="wide" data-uf-preview="${u.id}">
    ${notice("Use only trusted fictional files. The demo checks file headers and size. It does not scan for malware. Verify the complete file and the patient before filing.")}
    ${b(pdf ? "Save PDF for review" : "Preview image", "upload-preview:" + id)}
    <span class="muted" role="status"></span><div id="uf-image"></div></div>` +
        field("name", "Chart title without extension", "text", "", "required maxlength=100") +
        field("category", "Category", "text", destinations[u.kind], "required maxlength=70") +
        field("tooth", "Tooth (optional)", "text", "", "maxlength=2") +
        field("note", "Internal chart note (optional)", "textarea", "", "maxlength=2000") +
        `<div class="wide">${check("reviewed", "I verified the patient and reviewed this file.", "required")}${confirm("File this original in the selected patient’s chart.")}</div>`,
      (d) => {
        if (!$("#uf-preview")?.dataset.opened)
          throw Error("Open the submitted file for review first.");
        return api("uploads/review", {
          ...ref(u),
          request_id: req,
          decision: "filed",
          document: {
            name: d.name,
            category: d.category,
            tooth: d.tooth,
            note: d.note,
            reviewed: !!d.reviewed,
          },
          confirm: !!d.confirm,
        });
      },
      "Add to chart",
      true,
    );
  });
  action("upload-preview", async (id) => {
    const u = own(id),
      pdf = u.media_type === "application/pdf",
      epoch = window.enamelSessionEpoch,
      node = $("#uf-preview");
    const current = () =>
      epoch === window.enamelSessionEpoch &&
      node?.isConnected &&
      node.dataset.ufPreview === id &&
      $("#dialog").open &&
      u.patient_id === patientId;
    if (!current()) return;
    let saved = false;
    if (pdf && window.__TAURI__?.core?.invoke) {
      try {
        saved = !!(await window.__TAURI__.core.invoke("save_pending_upload", {
          body: ref(u),
          sessionToken: window.enamelSessionToken,
        }));
      } catch {
        throw Error("Unable to open this upload. Refresh the queue and try again.");
      }
    } else {
      const response = await fetch("/api/uploads/open", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(ref(u)),
      });
      if (!response.ok)
        throw Error((await response.json()).error || "Refresh the queue before continuing.");
      const blob = await response.blob();
      if (!current()) return;
      if (blob.size !== u.byte_count || blob.type !== u.media_type)
        throw Error("The pending file has changed.");
      clear();
      url = URL.createObjectURL(blob);
      if (pdf) {
        const link = document.createElement("a");
        link.href = url;
        link.download = "enamel-incoming.pdf";
        document.body.append(link);
        link.click();
        link.remove();
        saved = true;
      } else {
        const image = new Image();
        image.alt = "Uploaded image";
        image.src = url;
        try {
          await image.decode();
        } catch {
          throw Error("This image could not be displayed. Ask the patient for another copy.");
        }
        if (!current()) return;
        $("#uf-image").replaceChildren(image);
        saved = true;
      }
    }
    if (!current()) return;
    if (saved) {
      node.dataset.opened = "1";
      $("#form-error").textContent = "";
    }
    node.querySelector("[role=status]").textContent = saved
      ? pdf
        ? "Review the saved PDF before filing."
        : "Full uploaded image"
      : "Save cancelled.";
  });
})();
