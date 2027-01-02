"use strict";
(() => {
  const {
    role,
    action,
    button: b,
    actions,
    dialog,
    confirm,
    download,
    select,
    paper,
    notice,
    note,
    summary,
    records: rows,
    byId: get,
  } = workspace;
  const write = () => role("admin", "billing");
  const kind = "claim_acknowledgments";
  let scoped = "",
    pending = null;
  function reset(id) {
    scoped = id || "";
    pending = null;
  }
  window.addEventListener("enamel-logout", () => reset());
  window.addEventListener("pagehide", () => reset());
  const format = (x) => (x.kind === "999" ? "999" : "277CA");
  function detail(record) {
    return `<div class="ack-report"><div><b>${esc(record.carrier)} · ${format(record)}</b><p>Control ${esc(record.control)} · Outgoing file ${String(record.file_control).padStart(9, "0")}</p></div>${table(
      ["Patient", "Claim", "Amount", "Disposition", "Details"],
      record.results.map((r) =>
        row([
          `<b>${esc(r.name)}</b><p>${esc(r.date || "")}</p>`,
          `#${r.claim_id}`,
          money(r.fee_cents),
          badge(r.result) + (r.historical ? "<small>History only</small>" : ""),
          `${r.details.map(esc).join("<br>")}<small>${esc(r.reference)}</small>`,
        ]),
      ),
    )}</div>`;
  }
  function draw() {
    const all = rows("claim_files")
      .filter((f) => f.status === "recorded")
      .slice()
      .reverse();
    const files = all.filter((f) => !scoped || f.id === Number(scoped));
    const responses = rows(kind)
      .filter((f) => !scoped || f.file_id === Number(scoped))
      .slice()
      .reverse();
    const issues = rows("claims").filter(
      (c) =>
        c.status === "submitted" &&
        files.some((f) => c.exchange_file_id === f.id) &&
        rows("claim_activities").findLast((a) => a.claim_id === c.id)?.open_issue === "rejected",
    ).length;
    const status = summary([
      ["Recorded", files.length, "Test files"],
      ["File reports", responses.filter((r) => r.kind === "999").length, "999"],
      ["Payer reports", responses.filter((r) => r.kind === "277").length, "277CA"],
      ["Need correction", issues, "Unpaid rejections"],
    ]);
    const filter = select(
      "ack_filter",
      "Outgoing file",
      [
        ["", "All submissions"],
        ...all.map((f) => [
          f.id,
          `#${f.control} · ${f.profile.carrier} · ${window.enamelProfessional.label(f.profile)}`,
        ]),
      ],
      scoped,
    );
    const review = pending
      ? panel(
          "Review responses",
          detail(pending.preview) +
            `<div class="body">${notice("Rejections open a claim follow-up. Historical responses leave current work unchanged. Neither acceptance nor rejection posts money.")}</div>`,
          actions(b("Discard preview", "ack-cancel"), b("Confirm responses", "ack-record", "")),
        )
      : "";
    const work = files.length
      ? table(
          ["Control", "Plan", "File status", "Payer reports", "Actions"],
          files.map((f) => {
            const reports = responses.filter((r) => r.file_id === f.id);
            const syntax = reports.find((r) => r.kind === "999");
            const rejected = syntax?.results.filter((x) => x.result === "rejected").length;
            const checked = new Set(
              reports
                .filter((r) => r.kind === "277")
                .flatMap((r) => r.results.map((x) => x.claim_id)),
            );
            return row([
              `<b>${String(f.control).padStart(9, "0")}</b><p>${f.claims.length} claim${f.claims.length === 1 ? "" : "s"}</p>`,
              esc(f.profile.carrier) + ` · ${window.enamelProfessional.label(f.profile)}`,
              !syntax
                ? "Awaiting 999"
                : rejected
                  ? badge(`${rejected} rejected`)
                  : syntax.results.some((x) => x.result === "format warning")
                    ? badge("Format warning")
                    : badge("Format accepted"),
              `${checked.size} of ${f.claims.length} claims`,
              actions(
                write() ? b("Import response", `ack-import:${f.id}`, "") : "",
                b("Inspect", `ex-read:${f.id}`),
              ),
            ]);
          }),
        )
      : `<div class="body">${notice("Record an outside test submission to link its file and payer reports.")}</div>`;
    return `<div class="ack-area">${review}${status}
    ${panel("Submissions", `<div class="ack-filter">${filter}</div>` + work, issues ? b("Review corrections", "ex-tab:Validation") : "")}
    ${notice("A 999 reports the file format. A 277CA reports the payer’s disposition of a claim. Neither provides payment advice.")}
    ${panel(
      "Response history",
      responses.length
        ? table(
            ["Report", "Outgoing file", "Recorded by", "Results", "Actions"],
            responses.map((r) =>
              row([
                `<b>${format(r)} · ${esc(r.control)}</b><p>${esc(r.carrier)}</p>`,
                `#${r.file_control}`,
                `${esc(r.recorded_by?.name)}<p>${esc(date(r.created_at))}</p>`,
                [...new Set(r.results.map((x) => x.result))].map(esc).join(", "),
                actions(b("Details", `ack-read:${r.id}`), b("Export", `ack-export:${r.id}`)),
              ]),
            ),
          )
        : `<div class="body">${notice("No responses recorded for this selection.")}</div>`,
    )}</div>`;
  }
  document.addEventListener("change", (e) => {
    if (e.target.name === "ack_filter") {
      reset(e.target.value);
      render();
    }
  });
  action("ack-read", (id) =>
    paper("Claim response", `<article>${detail(get(kind, id))}</article>`),
  );
  action("ack-export", (id) => download(`claim-response-${id}`, get(kind, id)));
  action("ack-import", (id) => {
    const f = get("claim_files", id),
      epoch = window.enamelSessionEpoch;
    dialog(
      "Import claim response",
      note(
        `${f.profile.carrier} · ${window.enamelProfessional.label(f.profile)} file #${f.control}. Choose a fictional 999 or 277CA transaction, up to 1 MB. File controls, totals and claim details will be checked before recording.`,
      ) +
        `<label class="wide">Response file<input id="ack-file" type="file" accept=".edi,.999,.277,.txt"></label>` +
        field("contents", "Or paste response", "textarea", "", "rows=6 maxlength=1000000") +
        confirm("I verified that this file contains only fictional data."),
      async (d) => {
        const file = $("#ack-file").files?.[0];
        if (!!file === !!d.contents?.trim()) throw Error("Choose either a file or pasted data.");
        if (file && file.size > 1000000) throw Error("Select a file of 1 MB or less.");
        const content = file ? await file.text() : d.contents;
        if (epoch !== window.enamelSessionEpoch) throw Error("Session changed. Reopen the file.");
        const preview = await api(`acknowledge/${id}/preview`, { content });
        if (epoch === window.enamelSessionEpoch && $(".ack-area")) {
          pending = { id, content, preview };
          render();
          window.scrollTo(0, 0);
        }
        return { skipReload: true };
      },
      "Preview responses",
      true,
    );
  });
  action("ack-cancel", () => {
    pending = null;
    render();
  });
  action("ack-record", () => {
    const { id, content, preview } = pending;
    dialog(
      "Record claim responses",
      note(
        `${format(preview)} · ${preview.carrier} · ${preview.results.length} claim responses. Check all identifiers and follow-up actions.`,
      ) + confirm("I verified each test response."),
      async (d) => {
        await api(`acknowledge/${id}/record`, { content, preview, confirm: !!d.confirm });
        pending = null;
      },
      "Record responses",
    );
  });
  window.enamelAcknowledgments = Object.freeze({ draw, reset });
})();
