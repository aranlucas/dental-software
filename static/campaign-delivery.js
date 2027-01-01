"use strict";
(() => {
  const {
    action,
    byId: get,
    records,
    dialog,
    note,
    notice,
    confirm,
    requestId,
    download,
    actions,
    button: b,
    remote,
    select,
    summary,
  } = workspace;
  const { format, campaignName, message } = window.enamelCampaignEditor;
  const names = window.enamelCampaigns.names;
  const labels = {
    post: "Post to portal",
    handoff: "Prepare worksheet",
    skip: "Skip selected",
    cancel: "Cancel remaining",
  };
  const status = {
    posted: "Posted to portal",
    ready: "Ready",
    scheduled: "Scheduled",
    held: "Held",
    expired: "Expired",
    exported: "Handoff pending",
    delivered: "Reported delivered",
    failed: "Reported failed",
    not_sent: "Not sent",
    skipped: "Skipped",
    cancelled: "Cancelled",
  };
  const outcomes = [
    ["delivered", "Delivered outside"],
    ["failed", "Failed outside"],
    ["not_sent", "Not sent"],
  ];
  const pending = (x) => ["ready", "held", "scheduled"].includes(x.stage);
  let current = null;
  const caption = (e) => `${e.name || "Unavailable"} · ${names[e.channel]}`;
  const summaryLine = (r) => `<b>${esc(r.name)}</b><small>${esc(names[r.channel])}</small>`;
  function body(snapshot) {
    current = snapshot;
    const entries = snapshot.rows;
    const remaining = entries.filter(pending),
      sheets = entries.filter((r) => r.stage === "exported"),
      portal = entries.filter((x) => x.stage === "ready" && x.channel === "portal"),
      others = entries.filter((x) => x.stage === "ready" && x.channel !== "portal");
    const cards = summary([
      ["Recipients", entries.length, "Approved"],
      [
        "Ready",
        portal.length + others.length,
        `${portal.length} portal · ${others.length} outside`,
      ],
      ["Held", entries.filter((x) => x.stage === "held").length, "Recheck before releasing"],
      ["Awaiting results", sheets.length, "Email or text"],
    ]);
    const controls = actions(
      portal.length ? b("Select portal", "cd-select:portal") : "",
      others.length ? b("Select outside", "cd-select:external") : "",
      remaining.length ? b("Clear selection", "cd-select:none") : "",
    );
    const footer = actions(
      portal.length ? b(labels.post, "cd-act:post", "") : "",
      others.length ? b(labels.handoff, "cd-act:handoff") : "",
      remaining.length ? b(labels.skip, "cd-act:skip") : "",
      remaining.length ? b(labels.cancel, "cd-act:cancel") : "",
    );
    const rows = entries.map((e) =>
      row([
        pending(e)
          ? `<input class="camp-box" type="checkbox" data-dispatch="${e.patient_id}" aria-label="Select ${esc(caption(e))}">`
          : "—",
        summaryLine(e),
        badge(status[e.stage]) + (e.at ? `<small>${esc(format(e.at))}</small>` : ""),
        e.stage === "ready"
          ? message(e)
          : `${esc(e.hold || e.note || "—")} ${e.reference ? `<small>${esc(e.reference)}</small>` : ""}`,
        e.stage === "exported"
          ? b("Record result", "cd-result:" + e.event_id)
          : e.message_id
            ? b("Read post", "cd-post:" + e.message_id)
            : "—",
      ]),
    );
    const batches = [...new Set(sheets.map((x) => x.batch_id))];
    const files = batches.length
      ? panel(
          "Pending outside worksheets",
          table(
            ["Batch", "Unresolved rows", "Options"],
            batches.map((id) =>
              row([
                `#${id}`,
                sheets.filter((r) => r.batch_id === id).length,
                b("Download worksheet", "cd-file:" + id),
              ]),
            ),
          ),
          b("Import results", "cd-import"),
        )
      : "";
    const logs = records("campaign_actions")
      .filter((x) => x.run_id === snapshot.run_id)
      .reverse();
    const past = logs.length
      ? `<details class="camp-log"><summary>Action history · ${logs.length}</summary>` +
        table(
          ["Recorded", "Action", "Staff", "Reason"],
          logs.map((x) =>
            row([
              esc(new Date(x.created_at).toLocaleString()),
              esc(labels[x.action] || "External results"),
              esc(x.recorded_by.name),
              esc(x.note),
            ]),
          ),
        ) +
        "</details>"
      : "";
    return (
      cards +
      files +
      panel(
        "Reviewed list",
        `<div id="camp-deliver">${table(["Select", "Patient", "Status", "Message or reason", "Outcome"], rows)}</div><div class="body">${footer}</div>`,
        controls,
      ) +
      past
    );
  }
  function draw(run) {
    const d = get("campaign_drafts", run.draft_id);
    current = null;
    return (
      toolbar(
        esc(campaignName(d)),
        `${esc(format(run.opens))} – ${esc(format(run.expires))} · Rechecked at release`,
        actions(b("Campaign list", "camp-back"), b("Refresh delivery", "camp-delivery:" + run.id)),
      ) +
      notice(
        "Portal posts are visible immediately. Prepare a worksheet for fictional email or text handoff, then download it below. No email or text is sent here.",
      ) +
      remote("campaigns/review", body, { run_id: run.id })
    );
  }
  action("cd-select", (type) => {
    for (const el of document.querySelectorAll("#camp-deliver [data-dispatch]")) {
      const item = current.rows.find((x) => x.patient_id === +el.dataset.dispatch);
      el.checked =
        item?.stage === "ready" &&
        type !== "none" &&
        (type === "portal") === (item.channel === "portal");
    }
  });
  action("cd-act", (act) => {
    const s = current,
      req = requestId();
    const selected = Array.from(
      document.querySelectorAll("#camp-deliver [data-dispatch]:checked"),
      (el) => +el.dataset.dispatch,
    );
    const rows = s.rows.filter((r) =>
      act === "cancel" ? pending(r) : selected.includes(r.patient_id),
    );
    if (!rows.length || (act !== "cancel" && rows.length > 100))
      throw Error("Choose 1–100 recipients.");
    if (
      ["post", "handoff"].includes(act) &&
      rows.some((x) => x.stage !== "ready" || (act === "post") !== (x.channel === "portal"))
    )
      throw Error("Choose only ready recipients for the selected channel.");
    const lead = {
      post: "These messages will be added to the shared inbox and the personal patient portal.",
      handoff: "This reserves a local worksheet for outside processing. No delivery is recorded.",
      skip: "These rows will be closed without sending. Duplicate the campaign to try again.",
      cancel:
        "Cancel all remaining rows, including future releases. Earlier posts and pending outside worksheets stay recorded.",
    };
    dialog(
      labels[act],
      note(`${rows.length} recipients · ${lead[act]}`) +
        `<div class="wide camp-review">${rows.map((r) => `<div class="work-event">${summaryLine(r)}${r.stage === "ready" ? message(r) : esc(status[r.stage])}</div>`).join("")}</div>` +
        field("note", "Internal reason", "textarea", "", "required") +
        confirm("I checked these recipients and the effect of this action."),
      (d) =>
        api("campaigns/dispatch", {
          run_id: s.run_id,
          digest: s.digest,
          action: act,
          selected: rows.map((r) => r.patient_id),
          note: d.note,
          confirm: !!d.confirm,
          request_id: req,
        }),
      "Confirm action",
      true,
    );
  });
  action("cd-post", (id) => {
    const m = get("communications", id);
    dialog(
      "Portal post",
      `<div class="wide camp-message"><b>${esc(m.subject)}</b><p>${esc(m.body)}</p></div>`,
      () => ({ skipReload: true }),
      "Done",
    );
  });
  action("cd-file", (id) => {
    const run_id = current.run_id,
      epoch = window.enamelSessionEpoch;
    dialog(
      "Download campaign worksheet",
      note(
        "This local CSV contains contact information and personalized messages. Eligibility is checked again. Blocked and resolved rows stay out of the file. Use only fictional destinations.",
      ) + confirm("I reviewed this batch and will keep the local file private."),
      async (d) => {
        const x = await api("campaigns/worksheet", { run_id, batch_id: +id, confirm: !!d.confirm });
        if (epoch !== window.enamelSessionEpoch || !$("#dialog").open) return;
        const rows = x.rows.map((e) => [e.reference, e.channel, e.destination, e.subject, e.body]);
        await download(
          "campaign-" + run_id + "-worksheet-" + id,
          [["Reference", "Channel", "Destination", "Subject", "Message"], ...rows],
          "csv",
        );
      },
      "Download CSV",
    );
  });
  action("cd-result", (id) => {
    const s = current,
      x = s.rows.find((r) => r.event_id === +id),
      req = requestId();
    dialog(
      "Record outside result",
      note(caption(x) + " · " + x.reference) +
        select(
          "stage",
          "Outside result",
          [["", "Choose an outcome"], ...outcomes],
          "",
          "required",
        ) +
        field("note", "Source or reason", "textarea", "", "required") +
        confirm("I verified this outside result against the worksheet reference."),
      (d) =>
        api("campaigns/outcome", {
          run_id: s.run_id,
          results: [{ reference: x.reference, stage: d.stage }],
          note: d.note,
          confirm: !!d.confirm,
          request_id: req,
        }),
      "Save result",
    );
  });
  action("cd-import", () => {
    const s = current,
      req = requestId();
    let results = null;
    dialog(
      "Import campaign results",
      note(
        "Use a CSV or tab file with only Reference and Result columns. Enter delivered, failed or not_sent. Include up to 100 rows from this campaign. The entire batch is checked before saving.",
      ) +
        `<label class="wide">Results file<input type="file" accept=".csv,.tsv" id="cd-file" required></label>
    <div class="wide">${actions(b("Download template", "cd-template"), b("Check results", "cd-parse"))}</div>
    <div class="wide" id="cd-preview"></div>` +
        field("note", "Batch source", "text", "", "required") +
        confirm("I checked each outside result and the matching recipient."),
      (d) => {
        if (!results) throw Error("Check this file first.");
        return api("campaigns/outcome", {
          run_id: s.run_id,
          results,
          note: d.note,
          request_id: req,
          confirm: !!d.confirm,
        });
      },
      "Record batch",
      true,
    );
    const input = $("#cd-file"),
      out = $("#cd-preview");
    input.onchange = () => {
      results = null;
      out.replaceChildren();
    };
    input.approve = (x, items) => {
      results = x;
      out.innerHTML = table(["Reference", "Chart", "Result"], items);
      $("#form-error").textContent = "";
    };
  });
  action("cd-template", () =>
    download(
      "campaign-result-template",
      [
        ["Reference", "Result"],
        ...current.rows
          .filter((r) => r.stage === "exported")
          .slice(0, 100)
          .map((e) => [e.reference, ""]),
      ],
      "csv",
    ),
  );
  action("cd-parse", async () => {
    const input = $("#cd-file"),
      file = input.files[0],
      snapshot = current;
    const { data } = await window.enamelMigration.fileData(input, 100);
    if (!input.isConnected || input.files[0] !== file || current !== snapshot) return;
    if (data.headers.map((h) => h.toLowerCase()).join("|") !== "reference|result")
      throw Error("Use Reference and Result as the two column headings.");
    const seen = new Set(),
      items = [];
    const rows = data.lines.map(([v, o], i) => {
      const ref = v.trim(),
        stage = o.trim().toLowerCase();
      const x = snapshot.rows.find((x) => x.reference === ref && x.stage === "exported");
      if (!x || seen.has(ref) || !outcomes.some(([k]) => k === stage))
        throw Error(
          `Check row ${i + 2} for a missing, unknown or repeated reference or invalid result.`,
        );
      seen.add(ref);
      items.push(row([esc(ref), esc(caption(x)), esc(status[stage])]));
      return { reference: ref, stage };
    });
    input.approve(rows, items);
  });
  window.addEventListener("enamel-logout", () => {
    current = null;
  });
  window.enamelCampaignDelivery = { draw };
})();
