"use strict";
(() => {
  const {
    section,
    role,
    button: b,
    actions,
    notice,
    check,
    dialog,
    confirm,
    action,
    select,
    requestId,
    byId: get,
    facts,
    events,
    paper,
  } = workspace;
  const sections = {
    details: "Contact details",
    medical: "Health history & alerts",
    clinical: "Clinical record",
    periodontal: "Periodontal charts",
    forms: "Signed forms",
    visits: "Appointments",
    messages: "Portal messages",
    account: "Account entries",
  };
  const key = (k) => String(k).replaceAll("_", " ");
  let review = null;
  const clear = () => {
    review = null;
  };
  window.addEventListener("enamel-logout", clear);
  window.addEventListener("pagehide", clear);
  $("#patient-select").addEventListener("change", clear);
  const title = (s) => sections[s] || "Original files";
  const when = (t) => new Date(t).toLocaleString();
  const names = (groups) => groups.map(title).join(", ");
  const status = (r) =>
    r.status === "approved" && new Date(r.expires_at) <= new Date() ? "expired" : r.status;
  const identity = () =>
    `${esc(current().name)} · #${patientId} · ${esc(current().dob || "Birth date unknown")}`;
  const documents = () => related("documents").slice().reverse();
  function listing() {
    const receipts = related("patient_copies").slice().reverse();
    if (!receipts.length) return "";
    return panel(
      "Copy history",
      table(
        ["Approved", "Recipient & purpose", "Sections", "Status", ""],
        receipts.map((r) =>
          row([
            `${esc(when(r.created_at))}<br>${esc(r.recorded_by.name)}`,
            `<strong>${esc(r.recipient)}</strong><br>${esc(r.purpose)}`,
            esc(names(r.sections)),
            `<strong>${esc(status(r))}</strong>${status(r) === "approved" ? `<br>Until ${esc(when(r.expires_at))}` : ""}`,
            actions(
              b("Receipt", "copy-receipt:" + r.id),
              status(r) === "approved" ? b("Download ZIP", "copy-download:" + r.id, "") : "",
              r.status === "approved" ? b("Close request", "copy-close:" + r.id) : "",
            ),
          ]),
        ),
      ),
    );
  }
  function choose(selection) {
    const set = selection || {
      recipient: "",
      purpose: "",
      from: "",
      to: "",
      sections: ["clinical"],
      document_ids: [],
      exclude: [],
    };
    const files = documents();
    return `<div class="migrate-card" id="copy-choice">
 <h3>Choose what to release</h3>
 ${set.exclude.length ? notice("A new selection resets the individual omissions. Review the new list before approval.") : ""}
 <div class="copy-fields">${field("recipient", "Intended recipient", "text", set.recipient, 'maxlength="240" required')}${field("purpose", "Reason for copy", "text", set.purpose, 'maxlength="240" required')}${field("from", "From date", "date", set.from)}${field("to", "Through date", "date", set.to)}</div>
 <p>Leave either date open to include the rest of the history. Identity, contact details and alerts use current values. The recipient and reason stay in the practice log.</p>
 <div class="copy-tools">${b("Clinical selection", "copy-preset:clinical")}${b("All sections", "copy-preset:all")}${b("Clear sections", "copy-preset:reset")}</div>
 <div class="copy-choices">${Object.entries(sections)
   .map(([id, label]) =>
     check(id, label, `data-copy-kind ${set.sections.includes(id) ? "checked" : ""}`),
   )
   .join("")}</div>
 <p>The clinical record includes notes, examinations, findings, current and prior procedures, image reports and referrals. The account section omits free-text ledger descriptions, shared balances and other patients’ accounts.</p>
 ${files.length ? `<details class="copy-files" ${set.document_ids.length ? "open" : ""}><summary>Choose originals · ${files.length} available</summary><p>Files are always opt-in. Include up to 100 originals within the requested dates, 48 MiB combined. DICOM originals may contain additional identifying headers. Review the entire file before release.</p>${files.map((d) => `<div class="copy-file">${check(`file-${d.id}`, `${d.media_type === "application/dicom" ? "DICOM source · " : ""}${d.name} · ${d.service_date || date(d.created_at)}`, `data-copy-file="${d.id}" ${set.document_ids.includes(d.id) ? "checked" : ""}`)}<a data-document="${d.id}" href="${esc(d.url)}" data-filename="${esc(d.name)}">View original</a></div>`).join("")}</details>` : notice("No original files on this chart.")}
 <div class="copy-tools">${b("Preview selected records", "copy-preview", "")}</div>
 </div>`;
  }
  const showValue = (v, name = "") => {
    if (name === "amount_cents" && Number.isSafeInteger(v)) return esc(money(v));
    if (name === "strokes" && Array.isArray(v))
      return v.length ? `Drawn signature · ${v.length} stroke(s)` : "None";
    if (Array.isArray(v)) return `<ol>${v.map((x) => `<li>${showValue(x)}</li>`).join("")}</ol>`;
    if (v && typeof v === "object")
      return `<dl>${Object.entries(v)
        .map(
          ([k, x]) =>
            `<dt>${esc(k === "amount_cents" ? "Amount (USD)" : key(k))}</dt><dd>${showValue(x, k)}</dd>`,
        )
        .join("")}</dl>`;
    return esc(v ?? "—");
  };
  const entryLabel = (r) => `${r.date} · ${key(r.kind)} #${r.id}`;
  function inspect() {
    const { selection: set, preview: p } = review;
    return `<div class="migrate-card" id="copy-review">
 <div class="copy-tools"><h3>Review the selected copy</h3>${b("Change selection", "copy-edit")}</div>
 ${facts({ Recipient: set.recipient, Reason: set.purpose, Dates: `${set.from || "Earliest"} to ${set.to || "Latest"}`, Included: `${p.entries.length} entries · ${p.omitted_count} omitted`, Originals: `${p.counts.originals || 0} · ${p.original_bytes < 1024 ? p.original_bytes + " B" : (p.original_bytes / 1024).toFixed(1) + " KiB"}`, Practice: p.office.name })}
 <p>Expand each row to check what will be included. Omit individual entries or change the selection to adjust whole sections and attachments. Check free text and original files for references to anyone else.</p>
 ${set.sections
   .map(
     (s) =>
       `<h4>${esc(title(s))} · ${p.counts[s]}</h4>${p.entries
         .filter((x) => x.section === s)
         .map(
           (r) =>
             `<div class="copy-review-row"><details><summary>${esc(entryLabel(r))}</summary>${showValue(r.record)}</details>${r.section === "originals" ? `<a href="/api/documents/${r.id}/file" data-document="${r.id}" data-filename="${esc(r.record.name)}">View original</a>` : r.date === "Current" ? "" : b("Omit", `copy-omit:${r.id}`, "secondary", `aria-label="Omit ${esc(entryLabel(r))}"`)}</div>`,
         )
         .join("")}`,
   )
   .join("")}
 <div class="copy-tools">${b("Review approval", "copy-approve", "")}${p.omitted_count ? b("Restore omitted entries", "copy-restore") : ""}${b("Discard preview", "copy-discard")}</div></div>`;
  }
  function draw() {
    if (review?.selection.patient_id !== patientId) clear();
    if (!current()) return notice("Select a patient before preparing a copy.");
    return `<div class="migration" id="copies">${toolbar("Record copies", identity(), review ? b("Start over", "copy-discard") : "")}${review?.preview ? inspect() : listing() + choose(review?.selection)}</div>`;
  }
  async function preview(selection) {
    const node = $("#copies"),
      epoch = window.enamelSessionEpoch;
    const data = await api("copies/preview", selection);
    if (
      !node?.isConnected ||
      epoch !== window.enamelSessionEpoch ||
      selection.patient_id !== patientId
    )
      return;
    review = { selection, ...data, ref: requestId() };
    render();
    $("#copies").scrollIntoView({ block: "start" });
  }
  action("copy-preset", (mode) => {
    for (const e of document.querySelectorAll("[data-copy-kind]"))
      e.checked =
        mode === "all" ||
        (mode === "clinical" && ["medical", "clinical", "periodontal"].includes(e.name));
    if (mode === "reset")
      for (const file of document.querySelectorAll("[data-copy-file]")) file.checked = false;
  });
  action("copy-preview", () => {
    const node = $("#copy-choice");
    const data = { patient_id: patientId, exclude: [], sections: [], document_ids: [] };
    for (const input of node.querySelectorAll("input")) {
      if (!input.reportValidity()) return;
      if (input.type !== "checkbox") data[input.name] = input.value.trim();
      else if (input.checked) {
        if (input.dataset.copyFile) data.document_ids.push(Number(input.dataset.copyFile));
        else data.sections.push(input.name);
      }
    }
    if (data.document_ids.length) data.sections.push("originals");
    return preview(data);
  });
  action("copy-edit", () => {
    review = { selection: review.selection };
    render();
  });
  action("copy-discard", () => {
    clear();
    render();
  });
  action("copy-omit", (id) =>
    preview({ ...review.selection, exclude: [...review.selection.exclude, Number(id)] }),
  );
  action("copy-restore", () => preview({ ...review.selection, exclude: [] }));
  action("copy-approve", () => {
    const { selection, digest, ref, preview: p } = review;
    dialog(
      "Approve a patient copy",
      `<div class="wide"><h3>${identity()}</h3>${facts({ Recipient: selection.recipient, Reason: selection.purpose, Sections: names(selection.sections), Entries: p.entries.length, Omitted: p.omitted_count })}${notice("The unencrypted ZIP includes a printable HTML document, JSON and selected originals. Review and protect the file before any outside delivery. Approval expires in seven days.")}</div>${confirm("I checked the requester’s authority, recipient, contents and omissions.")}`,
      async () => {
        await api("copies/approve", { request_id: ref, selection, digest, confirmed: true });
        if (review?.ref === ref) clear();
      },
      "Approve copy",
    );
  });
  function selected(id) {
    const r = get("patient_copies", id);
    if (!r || r.patient_id !== patientId) throw Error("Select the patient this copy belongs to.");
    return r;
  }
  action("copy-receipt", (id) => {
    const item = selected(id),
      set = item.request.selection;
    paper(
      `Copy #${item.id}`,
      `<article><h2>${identity()}</h2>
 ${facts({ Approved: when(item.created_at), By: item.recorded_by.name, Recipient: item.recipient, Reason: item.purpose, Status: status(item), Expires: when(item.expires_at), Window: `${set.from || "Earliest"} to ${set.to || "Latest"}`, Sections: item.sections.map((k) => `${title(k)} (${item.counts[k]})`).join(", "), "Original file IDs": set.document_ids.join(", ") || "None", "Omitted IDs": set.exclude.join(", ") || "None", Method: key(item.events.at(-1)?.method || "") })}
 <p>Approval reference</p><code class="copy-digest">${esc(item.digest)}</code>${events(item)}</article>`,
    );
  });
  action("copy-close", (id) => {
    const item = selected(id);
    dialog(
      "Close record request",
      `<div class="wide">${facts({ Recipient: item.recipient, Patient: current().name, Approved: when(item.created_at) })}${notice("Use delivery only after personally confirming that the approved package reached the intended recipient. This action closes downloads.")}</div>
 ${select(
   "method",
   "Outcome",
   [
     ["", "Choose an outcome"],
     ["in_person", "Delivered in person"],
     ["external_secure", "Delivered by outside secure service"],
     ["postal", "Delivered by post"],
     ["cancel", "Cancelled"],
   ],
   "",
   "required",
 )}${field("note", "Delivery reference or cancellation reason", "textarea", "", "required maxlength=1600")}${confirm("I verified the recipient and outcome.")}`,
      (d) => {
        const cancel = d.method === "cancel";
        return api(`copies/${id}/close`, {
          patient_id: item.patient_id,
          revision: item.revision,
          note: d.note,
          status: cancel ? "cancelled" : "delivered",
          ...(cancel ? {} : { method: d.method }),
        });
      },
      "Record outcome",
    );
  });
  action("copy-download", async (id) => {
    const item = selected(id),
      epoch = window.enamelSessionEpoch;
    const stillHere = () =>
      patientId === item.patient_id && epoch === window.enamelSessionEpoch && $("#copies");
    if (window.__TAURI__?.core?.invoke) {
      let path;
      try {
        path = await window.__TAURI__.core.invoke("save_record_copy", {
          id: item.id,
          sessionToken: window.enamelSessionToken,
        });
      } catch (e) {
        throw Error(e?.message || String(e));
      }
      if (stillHere()) notify(path ? `Saved to ${path}` : "Save cancelled.");
      return;
    }
    const response = await fetch(`/api/copies/${item.id}/archive`);
    if (!response.ok)
      throw Error((await response.json()).error || "Could not prepare the archive.");
    const blob = await response.blob();
    if (!stillHere()) return;
    const link = document.createElement("a");
    link.href = URL.createObjectURL(blob);
    link.download = `enamel-record-${item.id}.zip`;
    document.body.append(link);
    link.click();
    link.remove();
    setTimeout(() => URL.revokeObjectURL(link.href), 1000);
    notify("Download prepared. Check the extracted record and originals before delivery.");
  });

  window.enamelCopies = {
    files(pid, ids) {
      const files = documents();
      const selected = [...new Set(ids)];
      if (
        !role("admin") ||
        patientId !== pid ||
        !selected.length ||
        selected.some((id) => !files.some((d) => d.id === id))
      )
        throw Error("Choose documents for the current patient.");
      review = {
        selection: {
          patient_id: pid,
          recipient: "",
          purpose: "",
          from: "",
          to: "",
          sections: [],
          document_ids: selected,
          exclude: [],
        },
      };
      workspace.go("Patients", "Record copies");
      $("#copy-choice")?.scrollIntoView({ block: "start" });
      $("#copy-choice [name=recipient]")?.focus({ preventScroll: true });
    },
  };
  section("Patients", "Directory", "Record copies", draw, () => role("admin"));
})();
