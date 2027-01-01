"use strict";
(() => {
  const {
    action,
    button: b,
    dialog,
    note,
    notice,
    byId,
    records,
    requestId,
    role,
    facts,
    confirm,
  } = workspace;
  const kind = "claim_attachment_responses";
  const lookup = (f) => records(kind).find((x) => x.file_id === f.id);
  const format = (n) => String(n).padStart(9, "0");
  const info = (r) =>
    `<h3>${r.result === "accepted" ? "Attachment accepted" : "Attachment rejected"}</h3>${facts({ "275 control": format(r.control), "Attachment reference": r.reference, "824 reference": r.advice_reference, "Response date": r.date, "Payer ID": r.payer_id, "Response transaction": r.transaction })}${
      r.errors.length
        ? table(
            ["Edit", "Industry code"],
            r.errors.map((x) => row([esc(x.code), esc(x.industry)])),
          )
        : ""
    }${r.historical ? notice("Historical response. The original claim is closed or has a different current submission.") : ""}`;
  const badge = (f) => {
    if (f.status !== "recorded") return "";
    const r = lookup(f);
    if (!r) return role("admin", "billing") ? b("Import 824", `aa-import:${f.id}`) : "";
    return b(r.result === "accepted" ? "824 accepted" : "824 rejected", `aa-view:${f.id}`);
  };
  const result = (f) => (f.status === "recorded" ? lookup(f)?.result || "pending" : "");
  const summary = (f) => {
    const r = lookup(f);
    return r?.result === "rejected"
      ? notice(
          `824 rejected the attachment · ${r.errors.length} coded ${r.errors.length === 1 ? "edit" : "edits"}. ${r.historical ? "Historical receipt." : "Review the response and arrange follow-up."}`,
        )
      : "";
  };
  window.enamelAttachmentAdvice = Object.freeze({ badge, result, summary, lookup });
  action("aa-view", (id) => {
    const f = byId("claim_attachment_files", id),
      r = lookup(f);
    dialog(
      "Attachment response",
      `<div class="wide">${info(r)}</div>` +
        note(
          `Recorded by ${r.recorded_by.name} · ${date(r.created_at)}. The 824 describes the attachment only.`,
        ),
      () => ({ skipReload: true }),
      "Close",
      true,
    );
  });
  let current = null;
  function reset() {
    current = null;
  }
  window.addEventListener("enamel-logout", reset);
  $("#dialog").addEventListener("close", () => {
    if (!$("#dialog").open) reset();
  });
  function invalidate() {
    if (!current || !$("#aa-preview")) return;
    current.token++;
    current.checked = null;
    $("#aa-preview").innerHTML = "";
    const box = $("#aa-confirm input");
    if (box) {
      box.checked = false;
      box.disabled = true;
    }
  }
  async function contents() {
    const file = $("#aa-file").files[0],
      body = $("#aa-text").value.trim();
    if ((file && body) || (!file && !body))
      throw Error("Select a test file or paste one transaction.");
    if ((file?.size || body.length) > 1_000_000) throw Error("Choose a file no larger than 1 MB.");
    return file ? await file.text() : body;
  }
  document.addEventListener("input", (e) => {
    if (e.target.id === "aa-text") invalidate();
  });
  document.addEventListener("change", (e) => {
    if (e.target.id === "aa-file") invalidate();
  });
  action("aa-import", (id) => {
    const f = byId("claim_attachment_files", id),
      batch = byId("claim_files", f.exchange_file_id);
    const ctx = { id: f.id, token: 0, checked: null, request: requestId() };
    current = ctx;
    dialog(
      "Review 824 attachment response",
      note(
        `Claim #${f.claim_id} · ${batch.profile.carrier} · 275 control ${format(f.control)} · ${f.reference}. Use a fictional 005010X186 transaction only. A response changes no charges or claim status.`,
      ) +
        `<label class="wide">Test 824 file<input type="file" id="aa-file" accept=".824,.edi,.txt"></label>` +
        field(
          "contents",
          "Paste one 824 transaction",
          "textarea",
          "",
          "id=aa-text rows=5 autocomplete=off maxlength=1000000",
        ) +
        `<div class="wide">${b("Preview response", "aa-preview", "")}</div><div id="aa-preview" class="wide" aria-live="polite"></div><div class="wide" id="aa-confirm">${confirm("I checked the 275, receiver and attachment result.")}</div>`,
      async (d) => {
        if (!ctx.checked || current !== ctx || !d.confirm)
          throw Error("Preview and review the response first.");
        const check = ctx.checked,
          content = await contents();
        if (check !== ctx.checked || check.content !== content || current !== ctx)
          throw Error("Preview this changed transaction again.");
        return api(`evidence/files/${ctx.id}/advice`, {
          content,
          preview: check.preview,
          confirm: true,
          request_id: ctx.request,
        });
      },
      "Record response",
      true,
    );
    invalidate();
  });
  action("aa-preview", async () => {
    invalidate();
    const ctx = current,
      token = ctx.token,
      box = $("#aa-preview");
    box.innerHTML = notice("Matching the transaction…");
    const active = () => current === ctx && ctx.token === token && box.isConnected;
    try {
      const content = await contents();
      if (!active()) return;
      const preview = await api(`evidence/files/${ctx.id}/preview`, { content });
      if (!active()) return;
      ctx.checked = { preview, content };
      box.innerHTML = info(preview);
      $("#aa-confirm input").disabled = false;
    } catch (err) {
      if (!active()) return;
      box.innerHTML = notice(err.message);
    }
    box.scrollIntoView({ block: "nearest" });
  });
})();
