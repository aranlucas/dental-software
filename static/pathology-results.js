"use strict";
(() => {
  const {
    button: b,
    action,
    dialog,
    note,
    notice,
    check,
    confirm,
    byId: get,
    select,
    facts,
  } = workspace;
  const {
    find,
    event,
    extensions,
    stages,
    updateKey,
    update,
    dateInput,
    ownerFields,
    assignment,
    reminder,
    dueInput,
  } = window.enamelPathology;
  const { write } = window.enamelSurgery;
  Object.assign(stages, { reported: "Needs review", reviewed: "Needs contact" });
  const evidence = (c) => ({ result_id: c.result_id || null, review_id: c.review_id || null });
  const mine = (c) => c.owner.id === window.enamelStaff.id;
  const source = (r) => {
    if (!r?.document) return null;
    const d = get("documents", r.document.document_id);
    return d &&
      d.patient_id === r.patient_id &&
      d.revision === r.document.revision &&
      d.name === r.document.name
      ? d
      : undefined;
  };
  const button = (c, label, op, highlight = false) =>
    b(label, "path-result:" + c.id + ":" + op, highlight ? "" : "secondary");
  const current = (c) => c.result_id && source(event(c.result_id)) !== undefined;
  const next = (c) => {
    if (c.stage === "received") return button(c, "Enter report", "result", true);
    if (!c.result_id) return "";
    const ack = c.review_id ? "Correct review" : "Review report";
    const owner = mine(c);
    return (
      (owner && current(c) ? button(c, ack, "ack", !c.review_id) : "") +
      button(c, "Amend report", "result") +
      (owner ? button(c, "Withdraw report", "withdraw") : "")
    );
  };
  extensions.next = next;
  function documentLink(r) {
    const d = source(r);
    if (!d && d !== null)
      return notice(
        "The linked document has changed. Compare the current original and record a new report before continuing.",
      );
    if (!d) return "";
    return `<p>Document · ${esc(d.name)} · Revision ${d.revision} · <a class="share-original" data-document="${d.id}" href="/api/documents/${d.id}/file" data-filename="${esc(d.name)}">Save original</a></p>`;
  }
  function reportView(r) {
    return (
      facts({
        "Outside author": r.author,
        "Report issued": r.reported_at.replace("T", " "),
        Received: r.at.replace("T", " "),
        "Recorded by": r.recorded_by.name,
      }) +
      r.items
        .map(
          (i) =>
            `<p><strong>${esc(i.label)} · ${esc(i.site)}${i.tooth ? ` · #${esc(i.tooth)}` : ""}</strong><br>${esc(i.report)}</p>`,
        )
        .join("") +
      documentLink(r)
    );
  }
  extensions.detail = (c) => {
    const r = event(c.result_id);
    if (!r) return "";
    const a = event(c.review_id);
    return `<div class="pathology-report"><h3>${c.amended ? "Amended report" : "Outside report"} #${r.id}</h3>
     ${c.amended ? notice("This replaces report #" + r.supersedes_id + ". " + r.reason) : ""}
     ${reportView(r)}
     ${
       a
         ? `<h4>Review #${a.id} · ${esc(a.recorded_by.name)} · ${esc(a.at.replace("T", " "))}</h4><p>${esc(a.notes)}</p><p><strong>Plan</strong><br>${esc(a.plan)}</p>`
         : notice(
             `Awaiting acknowledgment by ${c.owner.name}. ${mine(c) ? "Check the complete report before signing." : "Update the assignment to change who reviews it."}`,
           )
     }
     </div>`;
  };
  const timeNow = () => localDate() + "T" + new Date().toTimeString().slice(0, 5);
  const staffNote = (label) => field("notes", label, "textarea", "", "required maxlength=2000");
  function enter(c) {
    const key = updateKey(c);
    const order = event(c.order_id);
    const previous = event(c.result_id);
    const originals = related("documents").filter((d) =>
      ["application/pdf", "image/png", "image/jpeg"].includes(d.media_type),
    );
    const low = previous?.reported_at || event(c.receipt_id).at;
    const rows = order.items
      .map((r, i) =>
        field(
          "item_" + i,
          `Report for ${esc(r.label)} · ${esc(r.site)}${r.tooth ? " · #" + esc(r.tooth) : ""}`,
          "textarea",
          "",
          "required maxlength=2500",
        ),
      )
      .join("");
    dialog(
      previous ? "Amend outside report" : "Enter outside report",
      reminder(c, key) +
        (previous
          ? note(
              `Report #${previous.id} stays in history. Submit the complete updated text for all labels. A new review and patient follow-up will be needed.`,
            ) +
            field("amendment", "Reason for amendment", "textarea", "", "required maxlength=1000")
          : "") +
        dateInput(c, "Received at practice") +
        field(
          "reported_at",
          "Report issued",
          "datetime-local",
          "",
          `required min="${low}" max="${timeNow()}"`,
        ) +
        field("author", "Outside report author", "text", "", "required maxlength=180") +
        select("document", "Source file in this chart", [
          ["", "Transcription only"],
          ...originals.map((d) => [d.id, `#${d.id} · ${d.name} · v${d.revision}`]),
        ]) +
        rows +
        staffNote("Receipt note") +
        ownerFields(c) +
        dueInput("Review due", localDate()) +
        check(
          "matched",
          "Patient, lab accession, labels and sites match the outside report.",
          "required",
        ) +
        confirm("Sign this transcription and route the report for review."),
      async (d) => {
        const file = originals.find((r) => r.id === Number(d.document));
        const items = order.items.map((r, i) => ({
          label: r.label,
          site: r.site,
          report: d["item_" + i],
        }));
        await update(key, "result", d, {
          ...evidence(c),
          receipt_id: c.receipt_id,
          accession: c.accession,
          author: d.author,
          reported_at: d.reported_at,
          document: file ? { document_id: file.id, revision: file.revision } : null,
          items,
          amendment: d.amendment || "",
          ...assignment(d),
          due_date: d.due_date,
          matched: !!d.matched,
        });
      },
      previous ? "Sign amended report" : "Sign receipt",
      true,
    );
    const f = $("#form").elements;
    f.at.addEventListener("input", () => {
      f.reported_at.max = f.at.value || timeNow();
    });
  }
  function acknowledge(c) {
    const key = updateKey(c);
    const prior = event(c.review_id);
    const r = event(c.result_id);
    dialog(
      prior ? "Correct report review" : "Acknowledge outside report",
      reminder(c, key) +
        `<div class="wide pathology-report">${reportView(r)}<p>Receipt note · ${esc(r.notes)}</p></div>` +
        dateInput(c, "Review time") +
        dueInput("Contact due", localDate()) +
        (prior
          ? note(`Replaces review #${prior.id}. A new contact must be documented.`) +
            field("amendment", "Reason for correction", "textarea", "", "required maxlength=1000")
          : "") +
        field(
          "notes",
          "Clinical review",
          "textarea",
          prior?.notes || "",
          "required maxlength=2000",
        ) +
        field("plan", "Follow-up plan", "textarea", prior?.plan || "", "required maxlength=2500") +
        confirm(
          `I reviewed the current outside report #${r.id} for this patient and accept responsibility for the plan.`,
        ),
      (d) =>
        update(key, "acknowledge", d, {
          ...evidence(c),
          acknowledged: !!d.confirm,
          plan: d.plan,
          due_date: d.due_date,
          amendment: d.amendment || "",
        }),
      prior ? "Sign corrected review" : "Sign review",
      true,
    );
  }
  function withdraw(c) {
    const key = updateKey(c);
    dialog(
      "Withdraw report",
      reminder(c, key) +
        note(
          `Report #${c.result_id} stays in the signed history. This returns the request to awaiting report and invalidates follow-up for the withdrawn version.`,
        ) +
        dateInput(c, "Withdrawal time") +
        dueInput("Replacement due", localDate()) +
        staffNote("Reason for withdrawal") +
        confirm("Withdraw this report and retain the original."),
      (d) => update(key, "withdraw", d, { ...evidence(c), due_date: d.due_date }),
      "Sign withdrawal",
    );
  }
  action("path-result", (id, op) => {
    const c = find(id);
    if (!write() || c?.patient_id !== patientId) return;
    if (op === "result") return enter(c);
    if (!mine(c)) throw Error("The current owner must sign this action.");
    if (op === "ack") return acknowledge(c);
    if (op === "withdraw") return withdraw(c);
  });
  Object.assign(extensions, { evidence, source, current, mine, resultButton: button, reportView });
})();
