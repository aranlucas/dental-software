"use strict";
(() => {
  const { role, records: rows, button: b, action, note, dialog, confirm } = workspace;
  const current = (id) =>
    rows("specialist_access").find((a) => a.packet_id === id && a.patient_id === patientId);
  function staff(_r, x, usable) {
    if (!role("admin", "clinician")) return "";
    const open = current(x.id);
    if (open) {
      return `<div class="actions"><span>${open.active ? "Specialist signed in" : "Specialist pass issued"} · ${open.allow_file ? "Reply with file" : open.allow_reply ? "Reply allowed" : "Receipt only"} · until ${esc(new Date(open.expires * 1000).toLocaleTimeString())}</span>
       ${role("admin") || open.issued_by === window.enamelStaff.id ? b("End specialist pass", `sp-end:${x.id}`) : ""}</div>`;
    }
    return usable ? b("Specialist pass", `sp-grant:${x.id}`) : "";
  }
  function display(p) {
    return `<div class="body"><h2 id="pass-heading">Specialist pass</h2>
    <p>For ${esc(p.recipient)} · Packet #${p.packet_id} · Sign in once by ${esc(new Date(p.expires_at).toLocaleTimeString())}.</p>
    <label>Specialist pass<input readonly autocomplete="off" value="${esc(p.pass)}"></label>
    <p class="muted" id="pass-help" role="status">Use the approved recipient name and this pass on the specialist screen. Confirm the person before handing over this device. Use fictional data only.</p>
    <div class="actions">${b("Copy pass", "copy-pass", "")}${b("Sign out & open specialist view", "open-kiosk:specialist")}${b("Done", "close-pass")}</div></div>`;
  }
  action("sp-grant", (id) => {
    const x = window.enamelConsultPacket.find(id),
      epoch = window.enamelSessionEpoch;
    dialog(
      "Issue specialist pass",
      note(
        `Packet #${x.id} · ${x.letter.recipient} · ${x.letter.subject} · ${x.letter.files.length} attachments`,
      ) +
        note(
          "The pass opens this approved referral only. It expires in ten minutes and allows one 15-minute session. A holder can save each full attachment and acknowledge receipt. Identity is checked by staff outside this demo.",
        ) +
        field("recipient", "Type the recipient name", "text", "", "required autocomplete=off") +
        '<div class="wide">' +
        workspace.check("allow_reply", "Allow one reply after acknowledgment") +
        workspace.check("allow_file", "Allow one attachment with the reply") +
        "</div>" +
        confirm("I verified the recipient and authorize this release."),
      async (d) => {
        const result = await api("consults/issue", {
          ...window.enamelConsultPacket.key(x),
          recipient: d.recipient,
          allow_reply: !!d.allow_reply,
          allow_file: !!d.allow_file,
          confirm: !!d.confirm,
        });
        if (
          epoch === window.enamelSessionEpoch &&
          patientId === x.patient_id &&
          $("#dialog").open
        ) {
          $("#dialog").close();
          window.enamelPresentPass({
            ...result,
            specialist: true,
            recipient: x.letter.recipient,
            packet_id: x.id,
            expires_at: result.expires * 1000,
          });
        }
      },
      "Issue pass",
    );
  });
  action("sp-end", (id) => {
    const x = window.enamelConsultPacket.find(id),
      a = current(x.id);
    if (!a) throw Error("Refresh the current passes.");
    dialog(
      "End specialist pass",
      note(
        `Packet #${x.id} · ${x.letter.recipient}. This ends both an unused pass and a signed-in session. Already saved copies remain accessible outside Enamel.`,
      ) + confirm("End specialist access to this packet."),
      () =>
        api("consults/revoke", {
          packet_id: x.id,
          patient_id: x.patient_id,
          reference: a.reference,
          confirm: true,
        }),
      "End access",
    );
  });
  const decisions = {
    report: "Record for sign-off",
    visit: "Record outside visit",
    read: "Mark reviewed",
    decline: "Decline entry",
  };
  const kinds = {
    message: "Message",
    decline: "Unable to see patient",
    report: "Consult report",
    visit: "Outside visit",
  };
  const handled = (id) => rows("referral_reviews").find((h) => h.reply_id === id);
  const pending = (r) =>
    rows("specialist_replies").some((x) => x.referral_id === r.id && !handled(x.id));
  const decision = (x) => rows("upload_reviews").find((d) => d.upload_id === x.upload_id);
  const what = (x) => (x.kind === "report" ? "report" : x.kind === "visit" ? "visit" : "read");
  function source(x) {
    const v = x.information;
    return v.report_date || (v.visit_date ? `${v.visit_date} · ${v.provider} · ${v.location}` : "");
  }
  function replies(r) {
    const items = related("specialist_replies")
      .filter((x) => x.referral_id === r.id)
      .reverse();
    if (!items.length) return "";
    return panel(
      "Specialist replies",
      `<div class="body">${workspace.notice("The sender is self-reported. Verify their identity, the intended patient and the content before recording any update.")}${items
        .map((x) => {
          const outcome = handled(x.id),
            file = decision(x);
          const upload = workspace.byId("patient_uploads", x.upload_id);
          return `<section class="consult-report"><b>${esc(kinds[x.kind])} · ${esc(x.author)}</b><small>Packet #${x.packet_id} · ${esc(new Date(x.created_at).toLocaleString())}</small>
    ${source(x) ? `<p>${esc(source(x))}</p>` : ""}<p>${esc(x.message)}</p>
    ${upload ? `<p>File #${upload.id} · ${esc(upload.title)} · ${file ? (file.decision === "filed" ? `Document #${file.document_id}` : "Declined") : "In File intake"}</p>` : ""}
    ${outcome ? `<small>${outcome.action === "reply_declined" ? "Declined" : "Handled"} by ${esc(outcome.recorded_by.name)} · Review #${outcome.id}</small>` : role("admin", "clinician") ? (x.upload_id && !file ? b("Review incoming file", `upload-patient:${r.patient_id}`) : b("Handle reply", `sp-review:${x.id}`, "")) : "Awaiting review"}</section>`;
        })
        .join("")}</div>`,
    );
  }
  action("sp-review", (id) => {
    const r = window.enamelConsults.currentReferral(),
      x = workspace.byId("specialist_replies", id);
    if (!r || !x || x.referral_id !== r.id || x.patient_id !== patientId || handled(x.id))
      throw Error("Check the current reply.");
    const d = decision(x),
      doc = workspace.byId("documents", d?.document_id),
      k = what(x);
    window.enamelConsults.record(
      r,
      "handle_reply",
      note(`${kinds[x.kind]} · ${x.author} · ${source(x)} ${x.message}`) +
        (doc
          ? note(
              `Reviewed file #${doc.id} · ${doc.name} · v${doc.revision}. It will be linked when recording a report.`,
            )
          : "") +
        (k === "visit" && r.followup?.visit
          ? note(
              "Recording this outside visit replaces the current visit link. Its previous details stay in history.",
            )
          : "") +
        (k === "report"
          ? note(
              "Recording adds a pending report. A separate clinical review is required before closure.",
            )
          : "") +
        workspace.select(
          "disposition",
          "Reply disposition",
          [
            ["", "Choose disposition"],
            [k, decisions[k]],
            ["decline", decisions.decline],
          ],
          "",
          "required",
        ),
      (values) => ({
        reply_id: x.id,
        disposition: values.disposition,
        upload_review_id: d?.id || null,
        document_revision: doc?.revision || null,
      }),
      "Record reply decision",
    );
  });

  window.enamelSpecialist = { display, staff, pending, replies };
})();
