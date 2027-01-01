"use strict";
(() => {
  const {
    role,
    records,
    byId,
    button: b,
    dialog,
    note,
    requestId,
    confirm,
    facts,
    notice,
    action,
  } = workspace;
  const files = () => records("claim_attachment_files");
  const current = (f) => files().findLast((x) => x.replaces_id === f.id && x.status !== "retired");
  const busy = (id) =>
    files().some((x) => x.claim_id === id && x.replaces_id && x.status === "prepared");
  const receipt = (f) => window.enamelAttachmentAdvice.lookup(f);
  const needsReview = (f) => {
    const r = receipt(f);
    if (r?.result !== "rejected" || r.historical || current(f)) return false;
    const cl = byId("claims", f.claim_id);
    return cl?.status === "submitted" && cl.exchange_file_id === f.exchange_file_id;
  };
  const label = (f) => String(f.control).padStart(9, "0");
  function details(f) {
    const next = current(f);
    const previous = f.replaces_id && byId("claim_attachment_files", f.replaces_id);
    const intro = previous
      ? notice(`Replacement for rejected 275 ${label(previous)}. The original 837D stays recorded.`)
      : "";
    if (next)
      return (
        intro +
        notice(`824 rejected this attachment. Replacement ${label(next)} is ${next.status}.`)
      );
    if (receipt(f)?.result === "rejected" && !needsReview(f))
      return intro + notice("Historical rejection. Check the current claim before follow-up.");
    return intro + window.enamelAttachmentAdvice.summary(f);
  }
  function actions(f) {
    if (f.replaces_id && f.status === "prepared" && role("admin")) {
      return (
        b("Record replacement", `atre-finish:${f.id}:recorded`) +
        b("Retire replacement", `atre-finish:${f.id}:retired`)
      );
    }
    return "";
  }
  const forRow = (r) => files().findLast((f) => f.claim_id === r.claim_id && needsReview(f));
  function control(r) {
    if (busy(r.claim_id))
      return b(
        "Open replacement",
        "at-link:" +
          files().find((f) => f.claim_id === r.claim_id && f.replaces_id && f.status === "prepared")
            .id,
      );
    if (!role("admin") || !forRow(r)) return "";
    if (r.patient_id !== patientId)
      return b("Select patient", `jump:Claims:${r.patient_id}:Claim attachments`);
    return b("Prepare replacement 275", `atre-prepare:${r.claim_id}`);
  }
  window.enamelRetry = Object.freeze({ needsReview, control, busy, actions, details });
  action("atre-prepare", async (id) => {
    const r = window.enamelEvidence.find(id);
    if (!r || r.patient_id !== patientId)
      throw Error("Select the patient and refresh this review.");
    const f = forRow(r);
    if (!f) throw Error("Review the latest rejection on this claim.");
    const epoch = window.enamelSessionEpoch,
      node = $("#ev-work"),
      profile = byId("exchange_profiles", f.profile_id);
    const key = {
      claim_id: r.claim_id,
      patient_id: r.patient_id,
      event_id: r.event_id,
      digest: r.digest,
    };
    const p = await api("evidence/review", key);
    if (epoch !== window.enamelSessionEpoch || !node?.isConnected || r.patient_id !== patientId)
      return;
    const response = receipt(f);
    const req = requestId();
    dialog(
      "Replace rejected attachment",
      note(
        `Claim #${r.claim_id} · ${r.name}. Review the new selection against 824 ${response.advice_reference}. The test 837D and its original reference stay unchanged.`,
      ) +
        `<div class="wide">${facts({ "Rejected 275": label(f), "Coded edits": response.errors.map((e) => e.industry).join(", "), "Original reference": f.reference, Receiver: `${profile.values.receiver_name} · ${profile.values.receiver}`, "Payer ID": profile.values.payer_id, "Approved for": p.recipient, "Approval expires": date(p.expires_at) })}${window.enamelClaimPackage.manifest(p, p.documents)}</div>` +
        confirm("I checked the rejection, new clinical selection and original test recipient."),
      () =>
        api("evidence/replacement", {
          ...key,
          replaces_id: f.id,
          response_id: response.id,
          profile_id: f.profile_id,
          packet_digest: p.packet_digest,
          confirm: true,
          request_id: req,
        }),
      "Prepare replacement",
      true,
    );
  });
  action("atre-finish", (id, status) => {
    const f = byId("claim_attachment_files", id),
      retire = status === "retired",
      verb = retire ? "Retire replacement" : "Record replacement";
    dialog(
      verb,
      note(
        `Claim #${f.claim_id} · 275 ${label(f)} · ${f.reference}. ${retire ? "Discard all local copies. The signed selection retains its original expiry." : "Confirm the simulated outside handoff of this file only. This does not submit the dental claim again."}`,
      ) +
        field(
          "note",
          retire ? "Retirement reason" : "Replacement handoff reference",
          "text",
          "",
          "required maxlength=150",
        ) +
        confirm(
          retire
            ? "I checked the replacement to retire."
            : "I verified the replacement attachment handoff.",
        ),
      (d) =>
        api(`evidence/files/${id}/finish`, {
          revision: f.revision,
          digest: f.digest,
          note: d.note,
          status,
          confirm: true,
        }),
      verb,
    );
  });
})();
