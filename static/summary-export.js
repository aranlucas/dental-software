"use strict";
(() => {
  const { action, byId: get, dialog, confirm, facts, notice, download, requestId } = workspace;
  action("hs-structured", async (id) => {
    const copy = get("clinical_summaries", id);
    if (!copy || copy.patient_id !== patientId)
      throw Error("Review this patient's signed summary first.");
    const reviewed = await window.enamelSummaries.checked(copy);
    const target = window.enamelSessionEpoch,
      key = requestId();
    dialog(
      "Export health summary",
      `<div class="wide">${facts({ Patient: reviewed.document.patient.name, "Birth date": reviewed.document.patient.dob, Summary: reviewed.document.title, Signed: reviewed.author, Format: "FHIR R4 document · JSON" })}
       ${notice("Save a local, unencrypted copy with the selected clinical information. Only use fictional data. Verify the recipient and keep the file protected. Nothing is sent.")}
       <details class="hs-export-review"><summary>Review included information</summary><div class="hs-print-area">${window.enamelSummaryDocument.render(reviewed)}</div></details>
       <p class="hs-hint">Clinic procedure codes remain local text. Confirm the receiving system supports the file. This is a base FHIR document without a digital signature.</p></div>` +
        field("recipient", "Intended recipient", "text", "", "required maxlength=240") +
        field("purpose", "Purpose (staff only)", "text", "", "required maxlength=240") +
        confirm("I verified the patient, recipient and information in this summary."),
      async (data) => {
        const file = await api("summaries/structured", {
          patient_id: copy.patient_id,
          summary_id: copy.id,
          source_digest: copy.source_digest,
          recipient: data.recipient,
          purpose: data.purpose,
          request_id: key,
          confirm: true,
        });
        if (window.enamelSessionEpoch !== target || patientId !== copy.patient_id) return;
        if (
          file.resourceType !== "Bundle" ||
          file.type !== "document" ||
          file.entry?.[0]?.resource?.resourceType !== "Composition"
        )
          throw Error("The document is incomplete. Try preparing it again.");
        await download("health-summary-" + file.id, file, "json");
      },
      "Save FHIR file",
      true,
    );
  });
})();
