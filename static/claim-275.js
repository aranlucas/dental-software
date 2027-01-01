"use strict";
(() => {
  const {
    section,
    role,
    action,
    button: b,
    dialog,
    actions,
    facts,
    records,
    byId,
    requestId,
    note,
    notice,
    confirm,
    select,
    download,
    go,
    summary,
  } = workspace;
  const read = () => role("admin", "billing", "read_only"),
    admin = () => role("admin");
  const files = () => records("claim_attachment_files");
  const events = () => records("claim_attachment_events");
  const context = (r) => ({
    claim_id: r.claim_id,
    patient_id: r.patient_id,
    event_id: r.event_id,
    digest: r.digest,
  });
  const resolve = (id) => {
    const r = window.enamelEvidence.find(id);
    if (!r || r.patient_id !== patientId)
      throw Error("Open the claim’s patient and refresh this review.");
    return r;
  };
  const linked = (f) => files().filter((x) => x.exchange_file_id === f.id && !x.replaces_id);
  const titles = { prepared: "Prepared", recorded: "Handoff recorded", retired: "Retired" };
  const control = (n) => String(n).padStart(9, "0");
  const open = (view, id) => window.enamelFileReview.visit(view, +id || patientId);
  function controls(r) {
    if (r.claim_status === "submitted" && r.stage === "approved")
      return window.enamelRetry.control(r);
    if (r.paired)
      return [
        b("Attachment files", "jump:Claims:0:Attachment files"),
        admin()
          ? r.patient_id === patientId
            ? b("Remove 275 link", `at-unpair:${r.claim_id}`)
            : b("Select patient", `jump:Claims:${r.patient_id}:Claim attachments`)
          : "",
      ].join("");
    if (!admin() || r.stage !== "approved" || !["ready", "draft"].includes(r.claim_status))
      return "";
    if (r.patient_id !== patientId)
      return b("Select patient", `jump:Claims:${r.patient_id}:Claim attachments`);
    const profile = records("exchange_profiles").findLast((p) => p.plan_id === r.plan_id);
    return profile
      ? b("Link test 275", `at-pair:${r.claim_id}`)
      : b("Set up test payer", `at-open:Payer profiles:${r.patient_id}`);
  }
  action("at-link", (id) => {
    const target = byId("claim_attachment_files", id);
    status = "";
    search = target.reference;
    page = 0;
    go("Claims", "Attachment files", target.patient_id);
  });
  function summaryFor(f) {
    const rows = f.items.filter((x) => x.source.packet.support?.paired);
    if (!rows.length) return "";
    return (
      `<h3>Paired 275 test files</h3><p>Administrators can download each 275 from Attachment files before a joint handoff. Files retire together.</p>` +
      table(
        ["Claim", "Attachment reference"],
        rows.map((x) =>
          row([`#${x.source.packet.claim_id}`, esc(x.source.packet.support.reference)]),
        ),
      )
    );
  }
  window.enamel275 = Object.freeze({ controls, linked, summaryFor });
  action("at-open", (view, id) => open(view, id));
  action("at-pair", async (id) => {
    const r = resolve(id),
      epoch = window.enamelSessionEpoch,
      node = $("#ev-work");
    const key = context(r),
      p = await api("evidence/review", key);
    if (epoch !== window.enamelSessionEpoch || !node?.isConnected || r.patient_id !== patientId)
      return;
    const profile = records("exchange_profiles").findLast((p) => p.plan_id === r.plan_id);
    if (!profile) throw Error("Add a payer profile under Claim files.");
    const v = profile.values,
      req = requestId();
    dialog(
      "Link test 275",
      note(
        "Primary self coverage only. Review the approved material and the fictional test receiver. An administrator must download the unencrypted 275 separately after preparing the 837D.",
      ) +
        `<div class="wide">${facts({ "Approved for": p.recipient, "Approval expires": date(p.expires_at), Payer: `${profile.carrier} · ${v.payer_id}`, Receiver: `${v.receiver_name} · ${v.receiver}`, Submitter: `${v.organization} · ${v.sender}`, Profile: `#${profile.id}` })}${window.enamelClaimPackage.manifest(p, p.documents)}</div>` +
        note(
          "One original PNG, JPEG or PDF can travel alone. Narratives, periodontal charts and image sets use a single RTF document. The test payload limit is 5 MiB. Use the ZIP for larger packages or mixed PDFs.",
        ) +
        field(
          "reference",
          "Shared attachment reference",
          "text",
          `AT-${r.claim_id}-${r.event_id}`,
          'required minlength=2 maxlength=30 pattern="[A-Za-z0-9\\-]+" autocomplete=off',
        ) +
        confirm(
          "I checked the approved contents, recipient and test identifiers for this 837D and 275.",
        ),
      (f) =>
        api("evidence/pair", {
          ...key,
          profile_id: profile.id,
          packet_digest: p.packet_digest,
          reference: f.reference,
          request_id: req,
          confirm: true,
        }),
      "Link to 837D",
      true,
    );
  });
  action("at-unpair", (id) => {
    const r = resolve(id),
      req = requestId();
    dialog(
      "Remove 275 link",
      note(
        `Claim #${id} · ${r.name}. Retire any prepared 837D first. This restores the original approval and expiry. This reference stays in history.`,
      ) +
        field("note", "Reason for removing link", "text", "", "required maxlength=300") +
        confirm("I checked the claim and will discard any retired test downloads."),
      (f) =>
        api("evidence/unpair", { ...context(r), note: f.note, request_id: req, confirm: true }),
      "Remove link",
    );
  });
  let status = "",
    search = "",
    page = 0;
  window.addEventListener("enamel-logout", () => {
    status = "";
    search = "";
    page = 0;
  });
  const history = (f) => byId("claim_files", f.exchange_file_id);
  const info = (f) => byId("claim_attachment_events", f.event_id);
  const label = (f) => patient(f.patient_id)?.name || `Patient #${f.patient_id}`;
  function item(f) {
    const batch = history(f),
      e = info(f),
      expired = f.status === "prepared" && Date.parse(f.expires_at) <= Date.now();
    const tip = expired
      ? "Approval expired. Retire this 837D, remove the link and return the package for review."
      : f.status === "prepared" && !admin()
        ? "An administrator can download the linked 275."
        : "";
    return `<article class="ev-card"><div class="ev-top"><div><small>Claim #${f.claim_id} · ${esc(batch.profile.carrier)}</small><h3>${esc(label(f))}</h3><small>For ${esc(e.recipient)}</small></div><div class="ev-activity"><strong>${esc(titles[f.status])}</strong><small>${esc(date(f.created_at))} · ${esc(f.recorded_by.name)}</small></div></div>
 ${facts({ "275 control": control(f.control), "837D control": control(batch.control), Reference: f.reference, Payload: `${f.format} · ${f.byte_count.toLocaleString()} bytes`, Receiver: batch.profile.values.receiver, "Approval ends": date(f.expires_at) })}
 ${tip ? notice(tip) : ""}${window.enamelRetry.details(f)}
 <details><summary>File history</summary><section><p>SHA-256 · ${esc(f.digest)}</p><p>Test profile #${f.profile_id} · ${esc(batch.profile.values.receiver_name)}</p>${f.events.map((x) => `<p>${esc(date(x.recorded_at))} · ${esc(x.recorded_by.name)} · ${esc(titles[x.status])} · ${esc(x.note)}</p>`).join("")}</section></details>
 ${actions(window.enamelAttachmentAdvice.badge(f), window.enamelRetry.actions(f), admin() && f.status === "prepared" && !expired ? b("Download 275", `at-file:${f.id}`, "") : "", b("View 837D files", `at-open:File history:${f.patient_id}`), b("Claim attachments", `jump:Claims:${f.patient_id}:Claim attachments`))}
 </article>`;
  }
  function pending() {
    const last = new Map(events().map((e) => [e.claim_id, e]));
    const busy = new Set(
      files()
        .filter((f) => f.status === "prepared")
        .map((f) => f.claim_id),
    );
    return [...last.values()].filter((e) => e.status === "paired" && !busy.has(e.claim_id));
  }
  function ready(e) {
    const v = byId("exchange_profiles", e.profile_id);
    return `<article class="ev-card"><div class="ev-top"><div><small>Claim #${e.claim_id} · ${esc(v.carrier)}</small><h3>${esc(label(e))}</h3><small>${esc(e.reference)} · ${esc(e.format)}</small></div><div class="ev-activity"><strong>Awaiting 837D</strong><small>Approval ends ${esc(date(e.expires_at))}</small></div></div>${actions(b("Review 837D", `at-open:Validation:${e.patient_id}`, ""), b("Claim attachments", `jump:Claims:${e.patient_id}:Claim attachments`))}</article>`;
  }
  function results() {
    const term = search.trim().toLowerCase();
    const all = [
      ...pending().map((e) => ({ ...e, status: "waiting" })),
      ...files().slice().reverse(),
    ];
    const shown = all.filter(
      (f) =>
        (!status ||
          f.status === status ||
          window.enamelAttachmentAdvice.result(f) === status ||
          (status === "replace" && window.enamelRetry.needsReview(f))) &&
        [
          label(f),
          `#${f.claim_id}`,
          f.reference,
          byId("exchange_profiles", f.profile_id)?.carrier,
          f.control && control(f.control),
          f.control && control(history(f).control),
        ].some((x) => x?.toLowerCase().includes(term)),
    );
    if (!shown.length)
      return notice(
        "No matching 275 files. Start by linking an approved selection in Claim attachments.",
      );
    const from = page * 20;
    return (
      `<div class="bcy-tools"><span>${from + 1}–${Math.min(from + 20, shown.length)} of ${shown.length}</span>${actions(from ? b("Previous", "at-page:-1") : "", shown.length > from + 20 ? b("Next", "at-page:1") : "")}</div>` +
      shown
        .slice(from, from + 20)
        .map((f) => (f.status === "waiting" ? ready(f) : item(f)))
        .join("")
    );
  }
  function draw() {
    page = 0;
    const count = (k) => files().filter((x) => x.status === k).length;
    return `<div class="ev-work" id="at-files">${toolbar("Attachment files", "Pair an approved selection with one claim in a local 837D test file.", actions(b("Review attachments", "jump:Claims:0:Claim attachments"), b("Claim file history", "at-open:File history")))}
 ${summary([
   ["Linked", pending().length, "Awaiting 837D"],
   ["Prepared", count("prepared"), "Download before handoff"],
   ["Recorded", count("recorded"), "Joint handoffs"],
   ["Retired", count("retired"), "History only"],
 ])}
 ${notice("Fictional 005010X210 test files only. Download each active 275 separately. Record or retire the initial set in Claim files. Handle replacement 275s here. Nothing is transmitted.")}
 <div class="rcm-filters">${field("at-search", "Find patient, payer or control", "search", search, "id=at-search autocomplete=off")}${select("at-status", "File status", [["", "All files"], ["waiting", "Awaiting 837D"], ...Object.entries(titles), ["pending", "Awaiting 824"], ["accepted", "824 accepted"], ["rejected", "824 rejected"], ["replace", "Review rejected 275"]], status, "id=at-status")}</div>
 <div id="at-list">${results()}</div></div>`;
  }
  section("Claims", "Claim worklist", "Attachment files", draw, read);
  function refresh() {
    if ($("#at-list")) $("#at-list").innerHTML = results();
  }
  document.addEventListener("input", (e) => {
    if (e.target.id === "at-search") {
      search = e.target.value;
      page = 0;
      refresh();
    }
  });
  document.addEventListener("change", (e) => {
    if (e.target.id === "at-status") {
      status = e.target.value;
      page = 0;
      refresh();
    }
  });
  action("at-page", (delta) => {
    page = Math.max(0, page + Number(delta));
    refresh();
  });
  action("at-file", async (id) => {
    const f = byId("claim_attachment_files", id);
    const epoch = window.enamelSessionEpoch,
      node = $("#at-files");
    const res = await fetch(`/api/evidence/files/${id}`);
    if (!res.ok) throw await responseError(res);
    const data = await res.json();
    if (epoch !== window.enamelSessionEpoch || !node?.isConnected) return;
    if (data.digest !== f.digest) throw Error("Refresh the file before saving it.");
    await download(`test-275-${f.control}`, data.data, "edi");
  });
})();
