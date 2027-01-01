"use strict";
(() => {
  const {
    role,
    action,
    select,
    check,
    button: b,
    actions,
    notice,
    dialog,
    confirm,
    section,
    go,
    requestId,
  } = workspace;
  const mayShare = () => role("admin", "clinician");
  const files = () =>
    related("documents").filter(
      (d) =>
        ["image/jpeg", "image/png", "application/pdf"].includes(d.media_type) &&
        d.byte_count > 0 &&
        d.byte_count <= 5242880,
    );
  const kind = (d) => d.media_type.split("/")[1].toUpperCase();
  const bytes = (n) => (n < 1024 ? `${n} bytes` : `${Math.ceil(n / 1024).toLocaleString()} KB`);
  const original = (d) =>
    `<a class="share-original" data-document="${d.id}" href="/api/documents/${d.id}/file" data-filename="${esc(d.name)}">Save original</a>`;
  function status(r) {
    const closed = related("share_withdrawals").find((e) => e.share_id === r.id);
    const received = related("share_receipts").find((e) => e.share_id === r.id);
    const docs = files();
    const changed = r.files.some(
      (e) => !docs.some((d) => d.id === e.document_id && d.revision === e.revision),
    );
    return {
      closed,
      received,
      state: closed
        ? "Withdrawn"
        : r.through < localDate()
          ? "Expired"
          : changed || current().status !== "active"
            ? "Review changes"
            : "Available",
    };
  }
  function available() {
    return mayShare()
      ? related("patient_shares")
          .filter((r) => status(r).state === "Available")
          .reverse()
      : [];
  }
  function options(preselect = "") {
    const choices = available();
    if (!choices.length) return "";
    return `<div class="wide">${select("share_id", "Shared files (optional)", [["", "No file release"], ...choices.map((r) => [r.id, `#${r.id} · ${r.title} · ${r.files.length} files through ${r.through}`])], preselect)}<p class="muted">The patient can view images and save full copies of these files on the local device.</p></div>`;
  }
  window.enamelSharing = { options, active: (id) => available().some((r) => r.id === +id) };
  function entry(r) {
    const { closed, received, state } = status(r);
    const open = state === "Available";
    const filenames = r.files
      .map((e) => {
        const d = files().find((doc) => doc.id === e.document_id);
        return `<li><strong>${esc(e.title)}</strong><small>${kind(e)} · ${bytes(e.byte_count)} · Document #${e.document_id}, revision ${e.revision}${d?.revision === e.revision ? ` · ${esc(d.name)}` : " · Changed"}</small></li>`;
      })
      .join("");
    return `<article class="share-entry"><div class="share-heading"><div><small>Release #${r.id} · ${esc(date(r.created_at))} · ${esc(r.recorded_by.name)}</small><h3>${esc(r.title)}</h3></div>${badge(state)}</div>
 <p>${esc(r.through)} is the last day of access. ${received ? `Receipt confirmed ${esc(date(received.created_at))}.` : "No patient confirmation."}</p>
 <ul>${filenames}</ul>
 ${closed ? notice(`Withdrawn by ${closed.recorded_by.name} · ${date(closed.created_at)} · ${closed.reason}`) : ""}
 ${mayShare() ? actions(open ? b("Issue pass with files", "share-pass:" + r.id, "") : "", !closed && state !== "Expired" ? b("Withdraw files", "share-revoke:" + r.id) : "") : ""}</article>`;
  }
  function fileChoice(d) {
    return `<div class="share-doc" data-share-match="${esc([d.name, d.category, d.tooth, d.service_date, kind(d)].filter(Boolean).join(" ").toLowerCase())}">
  <label><input type="checkbox" value="${d.id}" data-share-file>
    <span><strong>${esc(d.name)}</strong><small>${esc(d.category)} · ${kind(d)} · ${bytes(d.byte_count)} · ${esc(d.service_date || d.created_at?.slice(0, 10))}</small></span></label>
  ${original(d)}</div>`;
  }
  function draw() {
    const p = current();
    if (!p) return notice("Select a patient to review file releases.");
    const docs = files().reverse(),
      releases = related("patient_shares").reverse();
    const picker = !mayShare()
      ? ""
      : p.status !== "active"
        ? notice("An active chart is required to release patient files.")
        : panel(
            "Choose files",
            `<div class="body">
 ${notice("Only the full selected file is shared. A crop, markup or mask added by the viewer does not remove content from the file. Check embedded data, names and other identifiers. A DICOM source stays in the chart.")}
 ${
   docs.length
     ? `<div class="share-search">${field("share_filter", "Find a document", "search", "", 'placeholder="Name, date, type or category" autocomplete="off"')}<span role="status" id="share-count">0 of 10 selected</span></div>
 <div id="share-list">${docs.map(fileChoice).join("")}</div><p id="share-empty" hidden>No documents match the filter.</p>
 ${actions(b("Clear selection", "share-clear"), b("Review files", "share-review", ""))}`
     : notice("Add a PDF, PNG or JPEG to this chart to prepare a release.")
 }</div>`,
            b("Open documents", "share-docs"),
          );
    return `<div id="share-page">${toolbar("File sharing", `${esc(p.name)} · Personal portal releases`, actions(b("Patient portal", "share-portal"), b("Refresh", "refresh")))}
 ${picker}
 ${panel("Release history", `<div class="body"><p class="muted">Select a release when issuing the one-time pass. Each pass allows only one release. Withdrawing stops new file requests, including those from an active pass. Copies already opened or saved may remain on the device.</p>${releases.length ? releases.map(entry).join("") : notice("No file releases on this chart.")}</div>`)}</div>`;
  }
  section("Imaging", "Gallery", "File sharing", draw, () =>
    role("admin", "clinician", "read_only"),
  );
  action("share-docs", () => go("Imaging", "Documents"));
  action("share-portal", () => go("Patients", "Patient portal"));
  action("share-page", () => go("Imaging", "File sharing"));
  function picks() {
    return [...document.querySelectorAll("#share-list [data-share-file]:checked")];
  }
  function report() {
    const n = picks().length;
    $("#share-count").textContent = `${n} of 10 selected`;
    for (const box of document.querySelectorAll("#share-list [data-share-file]"))
      box.disabled = n >= 10 && !box.checked;
  }
  document.addEventListener("input", (event) => {
    const el = event.target;
    if (el.matches("#share-list [data-share-file]")) report();
    if (!el.matches("#share-page [name=share_filter]")) return;
    const q = el.value.trim().toLowerCase();
    for (const r of document.querySelectorAll("[data-share-match]"))
      r.hidden = !r.dataset.shareMatch.includes(q);
    $("#share-empty").hidden = !!$("#share-list [data-share-match]:not([hidden])");
  });
  action("share-clear", () => {
    picks().forEach((el) => (el.checked = false));
    report();
  });
  action("share-review", () => {
    const p = current(),
      today = localDate(),
      req = requestId();
    const docs = picks().map((el) => files().find((d) => d.id === +el.value));
    if (!docs.length || docs.length > 10 || docs.some((d) => !d))
      throw Error("Choose 1–10 files from this chart.");
    const rows = docs
      .map(
        (d, i) => `<div class="share-review wide">
 <div><strong>${i + 1}. ${esc(d.name)}</strong><small>${kind(d)} · ${bytes(d.byte_count)} · revision ${d.revision}</small> ${original(d)}</div>
 ${d.media_type === "application/pdf" ? notice("Save and review the complete PDF, including any embedded details.") : `<img alt="Full image ${i + 1}" data-enamel-image="${d.id}">`}
 ${field("file_" + d.id, `Patient title for file ${i + 1}`, "text", "", "required maxlength=100 autocomplete=off")}</div>`,
      )
      .join("");
    dialog(
      "Review file release",
      `<div class="wide">${notice(`Only for ${p.name} · Birth date ${p.dob || "not recorded"}. Patients see the titles you enter and the selected files, including their embedded details. Internal chart notes are excluded.`)}</div>` +
        field("title", "Release title", "text", "", "required maxlength=100") +
        field(
          "through",
          "Available through",
          "date",
          dayOffset(today, 6),
          `min="${today}" max="${dayOffset(today, 29)}" required`,
        ) +
        rows +
        `<div class="wide">${check("reviewed", "I reviewed every full file, including embedded details and identifiers.", "required")}${confirm("I verified the patient and these files are ready for personal portal access.")}</div>`,
      (d) =>
        api("sharing/prepare", {
          patient_id: p.id,
          patient: { name: p.name, dob: p.dob ?? null },
          title: d.title,
          through: d.through,
          files: docs.map((f) => ({
            document_id: f.id,
            revision: f.revision,
            title: d["file_" + f.id],
          })),
          reviewed_originals: !!d.reviewed,
          confirm: !!d.confirm,
          request_id: req,
        }),
      "Prepare release",
      true,
    );
  });
  action("share-revoke", (id) => {
    const r = related("patient_shares").find((x) => x.id === +id),
      req = requestId();
    if (!r || status(r).closed) throw Error("Check the latest release history.");
    dialog(
      "Withdraw shared files",
      `<div class="wide">${notice(`${r.title} · ${r.files.length} files. This stops new requests for this release. Copies already opened or saved cannot be recalled.`)}</div>` +
        field("reason", "Reason for withdrawal", "text", "", "required maxlength=400") +
        confirm("Stop further access to this file release."),
      (d) =>
        api("sharing/withdraw", {
          patient_id: r.patient_id,
          share_id: r.id,
          reason: d.reason,
          confirm: !!d.confirm,
          request_id: req,
        }),
      "Withdraw release",
    );
  });
})();
