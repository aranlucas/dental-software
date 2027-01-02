"use strict";
(() => {
  const {
    action,
    button: b,
    role,
    dialog,
    notice,
    note,
    paper,
    confirm,
    requestId,
    go,
    byId: get,
    records: all,
  } = workspace;
  const canRead = () => role("admin", "clinician", "read_only");
  const canSign = () =>
    role("admin", "clinician") && !state.my_permissions?.blocked?.some((r) => r.key === "forms");
  const names = {
    requested: "Draft prepared",
    cancelled: "Draft closed",
    provider: "Provider review",
    witness: "Witness signature",
    withdrawn: "Consent withdrawn",
    retracted: "Signature retracted",
  };
  const controls = {
    provider: "Sign provider review",
    witness: "Sign as witness",
    withdrawn: "Record withdrawal",
    retracted: "Retract my signature",
  };
  const confirmations = {
    provider: "I reviewed the listed procedures, discussion and signed answers in this consent.",
    witness: "I witnessed the patient or guardian sign the displayed procedure consent.",
    retracted: "I retract my prior staff signature for the reason recorded.",
    withdrawn: "I received and recorded a request to withdraw this procedure consent.",
  };
  function active(events) {
    const removed = new Set(events.map((e) => e.retracts).filter(Boolean));
    return events.filter((e) => ["provider", "witness"].includes(e.status) && !removed.has(e.id));
  }
  function progress(form, events, replaced, matching = true) {
    if (events.some((x) => x.status === "withdrawn")) return "Withdrawn";
    if (replaced) return "Correction on file";
    if (form.status !== "final") return form.status;
    if (!matching) return "Check patient";
    const signed = active(events);
    if (!signed.some((e) => e.status === "provider")) return "Provider review due";
    if (form.consent.witness_required && !signed.some((e) => e.status === "witness"))
      return "Witness due";
    return "Reviews signed";
  }
  function index(forms, events) {
    const byId = new Map(forms.map((f) => [f.id, f]));
    const replaced = new Set(forms.map((f) => f.correction?.source_id).filter(Boolean));
    const byForm = new Map(),
      stopped = new Map();
    for (const e of events) {
      if (!byForm.has(e.form_id)) byForm.set(e.form_id, []);
      byForm.get(e.form_id).push(e);
      if (e.status === "withdrawn") stopped.set(e.root_id, e);
    }
    return (f) => {
      let root = f;
      while (root.correction?.source_id < root.id && byId.has(root.correction.source_id))
        root = byId.get(root.correction.source_id);
      const list = byForm.get(f.id) || [];
      const withdrawn = stopped.get(root.id);
      const p = patient(f.patient_id);
      const matching =
        p?.status === "active" &&
        p?.name === f.patient_snapshot.name &&
        (p?.dob ?? null) === (f.patient_snapshot.dob ?? null);
      return {
        label: withdrawn ? "Withdrawn" : progress(f, list, replaced.has(f.id), matching),
        owner: byForm.get(root.id)?.find((e) => e.status === "requested")?.recorded_by,
      };
    };
  }
  function mine(events) {
    return active(events).find((e) => e.recorded_by?.id === window.enamelStaff?.id);
  }
  function available(doc) {
    if (!canSign()) return [];
    const { form: f, events, replacement } = doc;
    const own = mine(events),
      signed = active(events);
    const out = own ? ["retracted"] : [];
    if (events.some((e) => e.status === "withdrawn")) return out;
    if (!own && !replacement && doc.patient_current) {
      if (!signed.some((e) => e.status === "provider")) out.push("provider");
      if (f.consent.witness_required && !signed.some((e) => e.status === "witness"))
        out.push("witness");
    }
    if (replacement?.status !== "final") out.push("withdrawn");
    return out;
  }
  function documentBody(doc) {
    const { form: f, events, replacement } = doc;
    const status = progress(f, events, replacement, doc.patient_current);
    const s = f.signature;
    return `<article class="consent-evidence">
       <div class="work-line"><strong>Procedure consent #${f.id}</strong>${badge(status)}</div>
       ${replacement ? notice(`Correction #${replacement.id} · ${replacement.status}. Check the correction history before relying on this form.`) : ""}
       ${!doc.patient_current ? notice("The chart identity or status changed. Review the patient record.") : ""}
       ${formSnapshotContent(f)}
       <div class="form-answer-grid">${answerFields(f, false)}</div>
       <div class="consent-declaration">
       <h3>Patient or guardian</h3>
       ${window.enamelCaseInk.drawing(s)}
       <p>${esc(s.signer_name)} · ${s.signer_role === "guardian" ? `Guardian · ${esc(s.guardian_relationship)}` : "Patient"} · ${esc(s.method)} · ${esc(date(f.finalized_at))}</p>
       </div>
       <h3>Staff signatures and history</h3>
       ${
         events
           .map(
             (
               e,
             ) => `<div class="consent-declaration"><strong>${esc(names[e.status])} · ${esc(e.recorded_by.name)}</strong> <small>#${e.id} · ${esc(date(e.created_at))}</small>
       ${e.statement ? `<div>${esc(e.statement)}</div>` : ""}${e.retracts ? `<div>Retracts staff signature #${e.retracts}</div>` : ""}
       ${e.reason ? `<div>${e.person ? `${esc(e.person)} · ` : ""}${esc(e.reason)}</div>` : ""}</div>`,
           )
           .join("") || notice("No staff signatures recorded for this version.")
       }
       <p class="muted">Form checksum · ${esc(f.sha256)}</p></article>`;
  }
  async function documentFor(id, digest) {
    const f = get("patient_forms", id),
      epoch = window.enamelSessionEpoch,
      pid = patientId;
    if (!canRead() || !f?.consent || pid !== f.patient_id)
      throw Error("Reopen the form from the correct patient chart.");
    const doc = await api("consents/document", { patient_id: pid, form_id: f.id });
    if (epoch !== window.enamelSessionEpoch || pid !== patientId || tab !== "Forms")
      throw Error("Reopen the selected patient’s consent.");
    if (digest && digest !== doc.digest)
      throw Error("The consent or staff signatures changed. Review the latest copy.");
    return doc;
  }
  action("consent-evidence", async (id) => {
    const doc = await documentFor(id);
    const buttons = available(doc)
      .map((k) => b(controls[k], `consent-sign:${id}:${k}:${doc.digest}`))
      .join("");
    paper("Consent and staff signatures", documentBody(doc), buttons, () =>
      documentFor(id, doc.digest),
    );
  });
  action("consent-sign", async (id, status, digest) => {
    const root = $("#work-paper");
    const control = root.querySelector(`[data-work="consent-sign:${id}:${status}:${digest}"]`);
    let doc,
      stillOpen = false;
    try {
      doc = await documentFor(id, digest);
    } finally {
      stillOpen = root.open && control?.isConnected;
      if (stillOpen) root.querySelector('[data-work="close-paper"]').click();
    }
    if (!stillOpen) return;
    if (!available(doc).includes(status))
      throw Error("Choose an available action and review the current record.");
    const req = requestId(),
      staff = window.enamelStaff;
    const target = mine(doc.events);
    dialog(
      controls[status],
      `<div class="wide">${documentBody(doc)}</div>` +
        (status === "withdrawn"
          ? field("person", "Who requested withdrawal", "text", "", "required maxlength=200")
          : "") +
        (["withdrawn", "retracted"].includes(status)
          ? field(
              "reason",
              status === "withdrawn" ? "Withdrawal details" : "Reason for retracting my signature",
              "textarea",
              "",
              "required maxlength=1500",
            )
          : "") +
        note(`Signing as ${staff.display_name} · ${staff.username}. Only sign for yourself.`) +
        field("staff_name", "Your staff display name", "text", "", "required autocomplete=off") +
        field(
          "password",
          "Current password",
          "password",
          "",
          "required autocomplete=current-password maxlength=256",
        ) +
        confirm(confirmations[status]),
      async (data) => {
        const input = $("#fields [name=password]");
        input.value = "";
        await api("consents/sign", {
          request_id: req,
          digest,
          status,
          patient_id: doc.form.patient_id,
          form_id: doc.form.id,
          staff_name: data.staff_name,
          password: data.password,
          confirm: !!data.confirm,
          ...(status === "withdrawn" ? { person: data.person } : {}),
          ...(status === "retracted" ? { retracts: target.id } : {}),
          ...(data.reason ? { reason: data.reason } : {}),
        });
      },
      controls[status],
      true,
    );
  });
  function openWork() {
    const forms = all("patient_forms").filter((f) => f.consent);
    const lookup = index(forms, all("consent_actions"));
    return forms.flatMap((f) => {
      const { label, owner } = lookup(f);
      if (!["Provider review due", "Witness due", "draft", "Check patient"].includes(label))
        return [];
      return [
        {
          id: f.id,
          pid: f.patient_id,
          label: label === "draft" ? "Patient signature pending" : label,
          detail: `${f.template_snapshot.title} · Consent #${f.id}`,
          owner: label === "Witness due" ? null : owner,
          due: f.consent.visit?.start.slice(0, 10) || f.consent.sign_by,
          action: `consent-work:${f.id}`,
        },
      ];
    });
  }
  window.enamelWorkday.source(
    "procedure_consents",
    "Procedure consents",
    "Clinical",
    openWork,
    canRead,
  );
  action("consent-work", (id) => {
    const target = openWork().find((r) => r.id === +id);
    if (target) go("Forms", "Consents", target.pid);
  });
  function stateFor(f) {
    return index(
      related("patient_forms").filter((x) => x.consent),
      related("consent_actions"),
    )(f).label;
  }
  function banner(f) {
    if (!f.consent) return "";
    const label = stateFor(f);
    return (
      '<div class="work-line"><strong>Procedure consent · ' +
      esc(label) +
      "</strong>" +
      (f.status === "final" ? b("Review signatures", "consent-evidence:" + f.id) : "") +
      "</div>"
    );
  }
  window.enamelConsentReview = { index, stateFor, banner };
})();
