"use strict";
(() => {
  const {
    role,
    section,
    button: b,
    select,
    notice,
    note,
    summary,
    actions,
    requestId,
    confirm,
    dialog,
    remote,
    byId: get,
    action,
    go,
    download,
    facts,
  } = workspace;
  const name = "Ortho claims",
    canWrite = () => role("admin", "billing"),
    personName = (id) => patient(id)?.name || `Patient #${id}`;
  const categories = {
    ready: "Ready to draft",
    future: "Upcoming",
    review: "Needs review",
    paused: "Paused",
    claimed: "Claimed",
  };
  const intervals = [
    [0, "Per service"],
    [1, "Monthly"],
    [2, "Every two months"],
    [3, "Quarterly"],
    [4, "Every four months"],
    [6, "Twice yearly"],
    [12, "Yearly"],
  ];
  const rule = (id) => get("ortho_payer_rules", id);
  let data = null,
    mode = "list",
    scope = "",
    status = "",
    carrier = "",
    query = "",
    focus = 0,
    noticeIds = [];
  const picked = new Map();
  function reset() {
    data = null;
    mode = "list";
    scope = "";
    status = "";
    query = "";
    carrier = "";
    focus = 0;
    noticeIds = [];
    picked.clear();
  }
  window.addEventListener("enamel-logout", reset);
  const ref = (r) => `${r.rule_id}-${r.key}`;
  const labelDate = (s) => (s ? date(s) : "—");
  const rowInput = (r) => ({
    rule_id: r.rule_id,
    key: r.key,
    procedure_id: r.service.id,
    claim_id: r.claim_id,
    remaining: r.remaining,
  });
  function visibleRows() {
    return data.rows.filter(
      (r) =>
        (!scope || r.patient_id === patientId) &&
        (!status || r.status === status) &&
        (!carrier || r.carrier === carrier) &&
        [personName(r.patient_id), r.carrier, r.provider, r.service?.code, `#${r.case_id}`]
          .join(" ")
          .toLowerCase()
          .includes(query.trim().toLowerCase()),
    );
  }
  function options() {
    const all = [...new Set(data.rows.map((r) => r.carrier))].sort();
    if (!all.includes(carrier)) carrier = "";
    return `<div id="oc-filter" class="rcm-filters">${field("oc_query", "Patient, carrier or code", "search", query)}
    ${select("oc_status", "Worklist", [["", "All stages"], ...Object.entries(categories)], status)}
    ${select(
      "oc_scope",
      "Patient scope",
      [
        ["", "All patients"],
        ["patient", "Current patient"],
      ],
      scope,
    )}
    ${select("oc_carrier", "Carrier", [["", "All carriers"], ...all], carrier)}</div>`;
  }
  function numberLabel(n) {
    return `${n} ${n === 1 ? "claim" : "claims"}`;
  }
  function workrows() {
    const list = visibleRows();
    const allowed = canWrite(),
      ready = list.filter((r) => r.status === "ready");
    const control = actions(
      allowed && ready.length ? b(`Select ready (${Math.min(50, ready.length)})`, "oc-select") : "",
      list.length ? b("Export worklist", "oc-export") : "",
    );
    const rows = list.map((r) => {
      const eligibility = r.status === "ready" && allowed;
      const selected = picked.get(ref(r));
      const input = eligibility
        ? `<input type="checkbox" aria-label="${esc(`Select ${r.title} for ${personName(r.patient_id)}`)}" data-oc-pick="${ref(r)}" ${selected ? "checked" : ""}>`
        : "";
      const left = eligibility
        ? `<input type="number" min="0" max="${r.months}" step="1" aria-label="${esc(`Months remaining for ${r.title}`)}" data-oc-months="${ref(r)}" value="${selected?.remaining ?? r.remaining}" ${selected ? "" : "disabled"}>`
        : esc(r.remaining ?? "—");
      return row([
        `${input}<b>${esc(personName(r.patient_id))}</b><small>#${r.case_id} · ${esc(r.provider)}</small>`,
        `<b>${esc(r.carrier)}</b><small>Priority ${r.priority} · ${esc(r.title)}</small>`,
        `<b>${esc(labelDate(r.due))}</b><small>Service · ${esc(labelDate(r.service_date))}</small>`,
        r.service
          ? `<b>${esc(r.service.code)}</b><small>${money(r.service.fee_cents)} · ${esc(r.service.status)}</small>`
          : `<span class="muted">No link</span>`,
        `${left}<small>of ${r.months} mo.</small>`,
        `${badge(categories[r.status])}<small>${esc(r.message)}</small>`,
        actions(
          r.claim_id ? b(`Claim #${r.claim_id}`, `oc-worklist:${r.claim_id}`) : "",
          b("Billing", `ob-open:${r.case_id}:${r.patient_id}`),
        ),
      ]);
    });
    return panel(
      `Stages · ${list.length}`,
      !list.length
        ? notice(
            "No stages match. Review the filters or set up a claim rule for an orthodontic fee schedule.",
          )
        : `<div class="oc-rows">${table(["Patient", "Carrier & stage", "Due", "Procedure", "Remaining", "Status", ""], rows)}</div>`,
      control,
    );
  }
  function selection() {
    const selected = data.rows.filter((r) => picked.has(ref(r)));
    return !selected.length
      ? ""
      : `<div class="oc-select"><div><b>${esc(numberLabel(selected.length))} selected · ${money(selected.reduce((sum, x) => sum + x.service.fee_cents, 0))}</b><small>Check remaining months before previewing the batch.</small></div>${actions(b("Clear", "oc-clear"), b("Preview drafts", "oc-preview", ""))}</div>`;
  }
  function payerSettings() {
    const subset = data.setups.filter((s) => !focus || s.case_id === focus);
    return (
      toolbar(
        "Claim schedules",
        "Add one rule per case and dental enrollment. Changing a rule preserves previous drafts.",
        focus ? b("Show all cases", "oc-all") : "",
      ) +
      (subset
        .map((s) =>
          panel(
            `${esc(personName(s.patient_id))} · Case #${s.case_id} ${s.closed ? badge("Billing closed") : ""}`,
            `<div class="body oc-date">${esc(s.provider)} · ${s.transfer ? "Transfer" : "Placement target"} ${esc(date(s.start))} · Expected removal ${esc(date(s.end))}</div>` +
              (s.payers.length
                ? table(
                    ["Coverage", "Timing", "Placement", "Status", ""],
                    s.payers.map((p) => {
                      const r = rule(p.rule_id),
                        gap = r && intervals.find(([n]) => n === r.interval)?.[1],
                        stale =
                          r &&
                          (r.coverage_version !== p.version || r.schedule_id !== s.schedule_id);
                      return row([
                        `<b>${esc(p.carrier)}</b><small>Priority ${p.priority} · Enrollment #${p.enrollment_id}</small>`,
                        r
                          ? `${esc(gap)}<small>${r.first_due ? `First due ${esc(date(r.first_due))}` : `${r.months} months`}</small>`
                          : "—",
                        r ? `${esc(date(r.placement_date))}<small>${r.months} months</small>` : "—",
                        badge(
                          p.medical
                            ? "Medical plan"
                            : stale
                              ? "Review changes"
                              : !r
                                ? "Not set"
                                : r.active
                                  ? "Active"
                                  : "Paused",
                        ),
                        actions(
                          canWrite() && !s.closed && !p.medical
                            ? b(
                                r ? "Edit rule" : "Set rule",
                                `oc-rule:${s.case_id}:${p.enrollment_id}`,
                                r ? "secondary" : "",
                              )
                            : "",
                          r ? b("History", `oc-history:${s.case_id}:${p.enrollment_id}`) : "",
                        ),
                      ]);
                    }),
                  )
                : notice(
                    "Add this patient’s dental coverage from the account to set a claim schedule.",
                  )),
            b("Billing", `ob-open:${s.case_id}:${s.patient_id}`),
          ),
        )
        .join("") ||
        notice("Start a case in Chart and save its fee schedule in Account to add a payer rule."))
    );
  }
  function display(response) {
    data = response;
    const head = toolbar(
      "Orthodontic claims",
      "Review completed, billed services against each carrier’s timetable.",
      b("Refresh", "refresh") + b(mode === "list" ? "Claim schedules" : "Due list", "oc-mode", ""),
    );
    if (mode === "settings") return head + payerSettings();
    const count = (k) => data.rows.filter((x) => x.status === k).length;
    const totals = summary([
      ["Ready to draft", count("ready"), "Completed services"],
      ["Upcoming", count("future"), "Waiting for due date"],
      ["Needs review", count("review"), "Open stages"],
      ["Claimed", count("claimed"), "Non-void claims"],
    ]);
    const saved = noticeIds.length
      ? `<div class="oc-select"><b>Saved ${esc(numberLabel(noticeIds.length))} as drafts</b>${actions(...noticeIds.slice(0, 4).map((id) => b(`Open #${id}`, `oc-worklist:${id}`)), b("Dismiss", "oc-dismiss"))}</div>`
      : "";
    return (
      head +
      saved +
      totals +
      options() +
      `<div id="oc-selected" aria-live="polite">${selection()}</div><div id="oc-results">${workrows()}</div>`
    );
  }
  function draw() {
    data = null;
    picked.clear();
    return remote("ortho-claims/queue", display);
  }
  section("Claims", "Claim worklist", name, draw, () => role("admin", "billing", "read_only"));
  function updateRows() {
    $("#oc-results").innerHTML = workrows();
    $("#oc-selected").innerHTML = selection();
  }
  action("oc-mode", () => {
    mode = mode === "list" ? "settings" : "list";
    focus = 0;
    render();
  });
  action("oc-open", (id) => {
    reset();
    mode = "settings";
    focus = Number(id);
    go("Claims", name);
  });
  action("oc-dismiss", () => {
    noticeIds = [];
    render();
  });
  action("oc-all", () => {
    focus = 0;
    render();
  });
  action("oc-select", () => {
    picked.clear();
    for (const r of visibleRows()
      .filter((r) => r.status === "ready")
      .slice(0, 50))
      picked.set(ref(r), rowInput(r));
    updateRows();
  });
  action("oc-clear", () => {
    picked.clear();
    updateRows();
  });
  document.addEventListener("input", (e) => {
    if (!$("#oc-results") || !data) return;
    const el = e.target;
    if (el.closest("#oc-filter")) {
      if (el.name === "oc_query") query = el.value;
      if (el.name === "oc_status") status = el.value;
      if (el.name === "oc_scope") scope = el.value;
      if (el.name === "oc_carrier") carrier = el.value;
      picked.clear();
      updateRows();
      return;
    }
    const id = el.dataset?.ocPick,
      k = el.dataset?.ocMonths;
    if (k && picked.has(k)) picked.get(k).remaining = el.value ? Number(el.value) : null;
    if (!id) return;
    const r = data.rows.find((x) => ref(x) === id);
    if (!el.checked) picked.delete(id);
    else if (picked.size < 50) picked.set(id, rowInput(r));
    else {
      el.checked = false;
      notify("Select up to 50 claims for one batch.");
    }
    const input = el.closest("tr").querySelector("[data-oc-months]");
    input.disabled = !picked.has(id);
    input.value = r.remaining;
    $("#oc-selected").innerHTML = selection();
  });
  action("oc-rule", (id, coverage) => {
    const s = data.setups.find((x) => x.case_id === Number(id)),
      p = s?.payers.find((x) => x.enrollment_id === Number(coverage));
    if (!p || !canWrite() || p.medical || s.closed)
      throw Error("Refresh and select an open case with dental coverage.");
    const r = rule(p.rule_id) || {},
      request_id = requestId();
    const prior = r.placement_date || (!s.transfer && s.start <= data.date ? s.start : "");
    dialog(
      r.id ? "Review payer schedule" : "Set orthodontic claim rule",
      note(
        `${personName(s.patient_id)} · Case #${s.case_id} · ${p.carrier} · Coverage #${p.enrollment_id}. Check the original placement date${s.transfer ? " at the previous office" : ""} and total treatment duration.`,
      ) +
        field(
          "placement_date",
          "Appliance placement",
          "date",
          prior,
          `required max="${data.date}"`,
        ) +
        field(
          "months",
          "Treatment months",
          "number",
          r.months || "",
          "min=1 max=240 step=1 required",
        ) +
        select("interval", "Interim claim timing", intervals, r.interval || 0, 'id="oc-interval"') +
        field("first_due", "First periodic claim", "date", r.first_due || "", 'id="oc-due"') +
        note(
          "Per service uses each charge date. Periodic targets start at visit 1 and repeat on the chosen interval. Placement and removal follow their charge dates. Only billed, completed work can produce a draft.",
        ) +
        (r.id
          ? select(
              "active",
              "Rule status",
              [
                ["yes", "Active"],
                ["no", "Paused"],
              ],
              r.active ? "yes" : "no",
            )
          : "") +
        field("reason", "Reason for this rule", "textarea", "", "required") +
        confirm("I verified the actual placement date and reviewed this coverage and schedule."),
      (d) =>
        api("ortho-claims/rules", {
          ...d,
          months: Number(d.months),
          interval: Number(d.interval),
          first_due: d.interval === "0" ? "" : d.first_due,
          patient_id: s.patient_id,
          case_id: s.case_id,
          schedule_id: s.schedule_id,
          enrollment_id: p.enrollment_id,
          coverage_version: p.version,
          active: d.active !== "no",
          last_id: p.rule_id,
          confirm: Boolean(d.confirm),
          request_id,
        }),
      "Save rule",
      true,
    );
    const toggle = () => {
      const periodic = $("#oc-interval").value !== "0";
      $("#oc-due").disabled = !periodic;
      $("#oc-due").required = periodic;
    };
    $("#oc-interval").addEventListener("change", toggle);
    toggle();
  });
  action("oc-history", (id, coverage) => {
    const history = (state.ortho_payer_rules || [])
      .filter((r) => r.case_id === Number(id) && r.enrollment_id === Number(coverage))
      .reverse();
    if (!history.length) throw Error("Refresh the schedule to review changes.");
    workspace.paper(
      "Payer schedule history",
      `<article><h2>${esc(personName(history[0].patient_id))} · Case #${Number(id)}</h2>${history.map((r) => `<h3>#${r.id} · ${esc(r.carrier)} · ${r.active ? "Active" : "Paused"}</h3>${facts({ Placement: r.placement_date, Months: r.months, Timing: intervals.find(([x]) => x === r.interval)?.[1], "First due": r.first_due, Reason: r.reason, "Entered by": r.recorded_by?.name, Recorded: date(r.created_at) })}`).join("")}</article>`,
    );
  });
  action("oc-preview", async () => {
    if (!canWrite() || !picked.size) return;
    const before = data,
      items = Array.from(picked.values(), (row) => ({ ...row })),
      epoch = window.enamelSessionEpoch;
    const p = await api("ortho-claims/preview", { items });
    if (
      !$("#oc-results") ||
      epoch !== window.enamelSessionEpoch ||
      before !== data ||
      JSON.stringify(items) !== JSON.stringify([...picked.values()])
    )
      return;
    const request_id = requestId();
    dialog(
      "Review orthodontic claims",
      note(
        `${numberLabel(items.length)} · ${money(p.total_cents)}. Creates drafts or adds orthodontic details to the listed drafts. No new services, charges or transmissions.`,
      ) +
        `<div class="wide oc-drafts">${table(
          ["Patient & carrier", "Service", "Placement", "Remaining", "Draft"],
          p.rows.map((r) =>
            row([
              `<b>${esc(personName(r.patient_id))}</b><small>${esc(r.carrier)} · Case #${r.case_id}</small>`,
              `${esc(r.service.code)} · ${money(r.service.fee_cents)}<small>${esc(r.service_date)}</small>`,
              esc(r.placement_date),
              `${r.remaining} of ${r.months} mo.`,
              r.claim_id ? `Update #${r.claim_id}` : "New draft",
            ]),
          ),
        )}</div>` +
        confirm("I checked the coverage, service dates and months remaining for every draft."),
      async (d) => {
        const result = await api("ortho-claims/create", {
          items,
          digest: p.digest,
          confirm: Boolean(d.confirm),
          request_id,
        });
        if (epoch === window.enamelSessionEpoch) {
          noticeIds = result.claim_ids;
          status = "";
          picked.clear();
        }
      },
      "Save drafts",
      true,
    );
  });
  action("oc-export", () =>
    download(
      `ortho-claims-${data.date}`,
      [
        [
          "Patient",
          "Case",
          "Carrier",
          "Priority",
          "Stage",
          "Due",
          "Service date",
          "Service code",
          "Fee cents",
          "Placement",
          "Total months",
          "Months remaining",
          "Status",
          "Action",
          "Claim",
        ],
        ...visibleRows().map((r) => [
          personName(r.patient_id),
          r.case_id,
          r.carrier,
          r.priority,
          r.title,
          r.due,
          r.service_date,
          r.service?.code,
          r.service?.fee_cents,
          r.placement_date,
          r.months,
          r.remaining,
          categories[r.status],
          r.message,
          r.claim_id,
        ]),
      ],
      "csv",
    ),
  );
})();
