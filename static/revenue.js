"use strict";
(() => {
  const {
    role,
    addTab,
    section,
    action,
    button: b,
    go,
    dialog,
    select,
    facts,
    events,
    notice,
    cents,
    download,
  } = workspace;
  const visible = () => role("admin", "billing", "read_only"),
    write = () => role("admin", "billing");
  const rows = (k) => state[k] || [],
    services = () => state.billable_services || rows("procedures");
  const byId = (k, id) => rows(k).find((i) => i.id === Number(id));
  const getClaim = (id) => byId("claims", id),
    getAuth = (id) => byId("preauthorizations", id);
  const pName = (id) => patient(id)?.name || `Patient #${id}`;
  const activityFor = (id) => rows("claim_activities").filter((a) => a.claim_id === id);
  const latest = (id) => activityFor(id).at(-1);
  const historyDate = (i) => i.updated_at || i.created_at;
  const localDay = (value) => {
    const d = new Date(value);
    return (
      d.getFullYear() +
      "-" +
      String(d.getMonth() + 1).padStart(2, "0") +
      "-" +
      String(d.getDate()).padStart(2, "0")
    );
  };
  const age = (s) => Math.max(0, Math.floor((Date.parse(localDate()) - Date.parse(s)) / 86400000));
  const total = (items, key = "total_cents") => items.reduce((n, i) => n + (i[key] || 0), 0);
  const due = (d) => d && d <= localDate();
  const lineText = (l) => `${l.code} · ${l.description}${l.tooth ? ` · #${l.tooth}` : ""}`;
  const linesTable = (lines) =>
    table(
      ["Service", "Site", "Billed"],
      lines.map((l) =>
        row([
          `${esc(l.code)} · ${esc(l.description)}`,
          esc([l.tooth, l.surfaces].filter(Boolean).join(" ") || "—"),
          money(l.fee_cents),
        ]),
      ),
    );
  const note = (text) => `<div class="wide">${notice(text)}</div>`;
  const dollars = (key, label, v = "") =>
    field(key, label, "number", v, 'min="0" max="1000000" step="0.01" required');
  const checkbox = (id, label, required = "") =>
    `<label class="rcm-check"><input type="checkbox" name="${esc(id)}" ${required}>${esc(label)}</label>`;
  const card = (label, main, extra) =>
    `<div><small>${esc(label)}</small><b>${esc(main)}</b><span>${esc(extra)}</span></div>`;
  let filterKey = "open",
    query = "",
    carrier = "",
    scope = "all",
    selection = new Set(),
    preFilter = "open",
    review = null;
  window.addEventListener("enamel-logout", () => {
    filterKey = preFilter = "open";
    query = carrier = "";
    scope = "all";
    selection.clear();
    review = null;
  });
  function enrollments(pid) {
    return rows("enrollments")
      .filter((e) => e.patient_id === pid)
      .sort((a, b) => a.priority - b.priority);
  }
  const coverageLabel = (e) =>
    `${insurancePlan(e.plan_id)?.carrier || "Plan"} · ${e.subscriber_id} · priority ${e.priority}`;
  function coverageFor(p) {
    const day = localDay(p.completed_at || p.created_at);
    return enrollments(p.patient_id).filter(
      (e) => e.effective_date <= day && (!e.end_date || e.end_date >= day),
    );
  }
  function alreadyBilled(p, e) {
    const ids = enrollmentMemberAliases(e);
    return rows("claims").some((c) => {
      if (
        c.patient_id !== p.patient_id ||
        c.status === "void" ||
        !c.lines.some((l) => l.procedure_id === p.id)
      )
        return false;
      if (c.enrollment_id === e.id) return true;
      const prior = byId("enrollments", c.enrollment_id) || c.enrollment_snapshot;
      const aliases = enrollmentMemberAliases(prior);
      aliases.add(c.enrollment_snapshot?.subscriber_id);
      return (
        (c.plan_id ?? prior?.plan_id) === e.plan_id && [...aliases].some((id) => id && ids.has(id))
      );
    });
  }
  function unbilled() {
    return services()
      .filter((p) => p.status === "completed" && p.fee_cents > 0)
      .flatMap((p) =>
        coverageFor(p)
          .filter((e) => !alreadyBilled(p, e))
          .map((e) => ({ p, e })),
      );
  }
  const isSubmitted = (c) => c.status === "submitted";
  const paid = (c) => c.status === "received";
  const outstanding = (c) => ["draft", "ready", "submitted"].includes(c.status);
  const reconcile = (c) => paid(c) && (c.outcome_reconciliation_required || !c.outcome_id);
  const needsFollow = (c) =>
    c.status !== "void" &&
    (!!latest(c.id)?.open_issue ||
      due(latest(c.id)?.follow_up) ||
      (isSubmitted(c) && age(localDay(historyDate(c))) >= 30));
  const carrierOf = (c) => c.plan_snapshot?.carrier || "Unknown carrier";
  const accounts = (id, label = "Open account") => b(label, `jump:Account:${id}`);
  function docs(pid) {
    const files = role("admin")
      ? rows("documents").filter(
          (d) => d.patient_id === Number(pid) && d.media_type !== "application/dicom",
        )
      : [];
    return files.length
      ? `<fieldset class="procedure-checks"><legend>Attachments · up to 10</legend>${files.map((f) => checkbox(`document_${f.id}`, f.name))}</fieldset>`
      : "";
  }
  const docIds = (d) =>
    Object.keys(d)
      .filter((k) => k.startsWith("document_"))
      .map((k) => Number(k.slice(9)));
  const attachmentList = (files) =>
    files?.length
      ? `<p class="muted">Attachments · ${files.map((f) => esc(f.name)).join(", ")}</p>`
      : "";
  const workTitle = () =>
    `<span class="rcm-patient">${esc(current()?.name || "Select a patient")} · </span>`;
  const planAction = () =>
    write()
      ? btn("New plan", "insurance-plan", "secondary") +
        (current() && rows("insurance_plans").length
          ? btn("Enroll patient", "enrollment", "secondary")
          : "")
      : "";
  function lineSnapshot(p) {
    return {
      procedure_id: p.id,
      code: p.code,
      description: p.description,
      tooth: p.tooth ?? "",
      surfaces: p.surfaces ?? "",
      fee_cents: p.fee_cents,
    };
  }
  function servicesDialog(pid, prior, id, focus) {
    const p = patient(pid);
    if (!p) throw Error("Choose a patient first.");
    const enroll = enrollments(p.id);
    if (!enroll.length) throw Error("Add an insurance plan and enroll this patient first.");
    const list = services().filter(
      (i) =>
        i.patient_id === p.id &&
        (prior ? ["planned", "accepted", "proposed"].includes(i.status) : i.status === "completed"),
    );
    const initial = list.find((s) => s.id === Number(focus));
    const stamp =
      initial && !prior ? localDay(initial.completed_at || initial.created_at) : localDate();
    dialog(
      `${prior ? "Request preauthorization" : "Create claim"} · ${p.name}`,
      select(
        "enrollment_id",
        "Coverage",
        enroll.map((e) => [e.id, coverageLabel(e)]),
        id || enroll[0].id,
        "required",
      ) +
        field(
          "service_date",
          prior ? "Proposed service date" : "Service date",
          "date",
          stamp,
          `required ${prior ? "min" : "max"}="${localDate()}"`,
        ) +
        '<div id="revenue-services" class="procedure-checks"></div>' +
        (prior
          ? field(
              "follow_up",
              "Check with payer on",
              "date",
              dayOffset(localDate(), 7),
              `required min="${localDate()}"`,
            ) +
            field("narrative", "Narrative", "textarea", "", "required maxlength=4000") +
            docs(p.id)
          : "") +
        note(
          prior
            ? "Records a local request and a snapshot of proposed services. Contact the payer separately."
            : "Review the service date and active coverage. A draft includes completed treatment only.",
        ),
      (d) => {
        const selected = list.filter((s) => d[`service_${s.id}`]);
        if (!selected.length) throw Error("Select at least one service.");
        const body = {
          patient_id: p.id,
          enrollment_id: Number(d.enrollment_id),
          procedure_ids: selected.map((l) => l.id),
          service_date: d.service_date,
          expected_lines: selected.map(lineSnapshot),
        };
        if (prior)
          Object.assign(body, {
            follow_up: d.follow_up,
            narrative: d.narrative,
            document_ids: docIds(d),
          });
        return api(prior ? "revenue/preauthorizations" : "claims/create", body).then((saved) => {
          if (!prior) {
            filterKey = "draft";
            scope = "all";
            query = carrier = "";
            selection.clear();
            go("Claims", "Claim worklist");
          } else preFilter = "open";
          return saved;
        });
      },
      prior ? "Save request" : "Save draft",
      true,
    );
    const picker = $("#fields [name=enrollment_id]");
    function choices() {
      const e = enroll.find((i) => i.id === Number(picker.value));
      const offered = list.filter((i) => prior || !alreadyBilled(i, e));
      $("#revenue-services").innerHTML = offered.length
        ? offered
            .map((i) =>
              checkbox(
                `service_${i.id}`,
                `${lineText(i)} · ${money(i.fee_cents)} · ${prior ? i.status : localDay(i.completed_at || i.created_at)}`,
                i.id === initial?.id ? "checked" : "",
              ),
            )
            .join("")
        : notice(
            prior
              ? "Add planned treatment before requesting coverage."
              : "No unclaimed completed services for this coverage.",
          );
    }
    picker.addEventListener("change", choices);
    choices();
  }
  action("revenue-create", (pid, id, focus) => servicesDialog(pid || patientId, false, id, focus));
  action("prior-create", () => servicesDialog(patientId, true));
  action("revenue-breakdown", (id) => {
    const c = getClaim(id);
    go("Account", "", c.patient_id);
    return act(`claim-outcomes:${id}`);
  });
  action("revenue-void", (id) => {
    const c = getClaim(id);
    dialog(
      `Void claim #${id}`,
      note(
        `${pName(c.patient_id)} · ${money(c.total_cents)}. This voids the pending claim. Completed services and charges stay on the account.`,
      ),
      () => api(`claims/${id}/status`, { status: "void" }, "PUT"),
      "Void claim",
    );
  });
  action("revenue-activity", (id) => {
    const c = getClaim(id);
    const options = [
      "note",
      ...(role("admin") ? ["attachment"] : []),
      ...(["submitted", "received"].includes(c.status)
        ? ["inquiry", "more information", "rejected", "denial", "appeal", "resubmitted", "resolved"]
        : []),
    ];
    const prior = latest(c.id);
    dialog(
      `Claim #${id} · ${pName(c.patient_id)}`,
      select("kind", "Follow-up type", options) +
        field("reference", "Payer reference", "text", "", "maxlength=150") +
        field("follow_up", "Next follow-up", "date", "", `min="${localDate()}"`) +
        field("note", "Activity note", "textarea", "", "required maxlength=4000") +
        docs(c.patient_id) +
        note(
          "Inquiries and unresolved issues need a next follow-up date. Appeals and resubmissions need a reference. Record external activity only. This will not move money or transmit a claim.",
        ),
      (d) =>
        api(`revenue/claims/${id}/activities`, {
          patient_id: c.patient_id,
          expected_status: c.status,
          last_activity_id: prior?.id ?? null,
          kind: d.kind,
          note: d.note,
          follow_up: d.follow_up,
          reference: d.reference,
          document_ids: docIds(d),
        }),
      "Record activity",
      true,
    );
  });
  function detail(c) {
    const history = activityFor(c.id).reverse();
    return `<div class="rcm-detail">${facts({ Subscriber: c.enrollment_snapshot?.subscriber_name, "Member ID": c.enrollment_snapshot?.subscriber_id, Plan: c.plan_snapshot?.plan_name, Priority: c.priority, "Net received": money(c.paid_cents), Recorded: date(c.created_at) })}${c.orthodontics ? notice(`Orthodontics · Case #${c.orthodontics.case_id} · Placed ${c.orthodontics.placement_date} · ${c.orthodontics.remaining} of ${c.orthodontics.months} months remaining`) : ""}${linesTable(c.lines)}${(c.authorizations || []).map((a) => `<p>Authorization ${esc(a.reference)} · ${esc(a.status)} · Expires ${esc(a.expires)}</p>`).join("")}
      ${(c.predeterminations || []).map((e) => `<p>Predetermination ${esc(e.reference)} · Expires ${esc(e.expires)} · Services ${e.procedure_ids.map((id) => `#${id}`).join(", ")}</p>`).join("")}
      <div class="actions">${accounts(c.patient_id)}${(c.status === "submitted" && (!c.plan_snapshot?.is_medical || c.exchange_file_id)) || rows("status_inquiries").some((q) => q.claim_id === c.id) ? b("Check payer status", `ci-jump:${c.id}`) : ""}${b("Claim worksheet", `cw-claim:${c.id}`)}${c.plan_snapshot?.is_medical && c.exchange_file_id ? b("Recorded 837P worksheet", `cw-recorded:${c.id}`) : ""}${paid(c) || isSubmitted(c) ? b("Payer breakdown", `revenue-breakdown:${c.id}`) : ""}${write() && ["draft", "ready"].includes(c.status) ? b("Void", `revenue-void:${c.id}`) : ""}</div>
      ${history.length ? history.map((e) => `<div class="work-event">${badge(e.kind)} ${esc(e.reference)} <span class="muted">${esc(date(e.created_at))} · ${esc(e.recorded_by?.name)}</span><p>${esc(e.note)}</p>${attachmentList(e.attachments)}</div>`).join("") : notice("No follow-up activity recorded.")}
      </div>`;
  }
  function claimRow(c) {
    const m = latest(c.id),
      n = age(localDay(historyDate(c)));
    const marker =
      m?.open_issue ||
      (reconcile(c) ? "Needs breakdown" : isSubmitted(c) && n >= 30 ? "Check status" : "");
    const label = `Claim #${c.id} for ${pName(c.patient_id)}`;
    return `<div class="rcm-entry"><div>${write() && outstanding(c) ? `<input class="rcm-select" type="checkbox" aria-label="${esc(label)}" data-claim-id="${c.id}" ${selection.has(c.id) ? "checked" : ""}>` : ""}</div>
    <details><summary><span><b>${esc(pName(c.patient_id))}</b><small>#${c.id} · ${esc(carrierOf(c))} · ${esc(c.service_date)}</small></span>
    <span>${badge(c.status)}<small>${isSubmitted(c) ? `${n} days since submission` : esc(c.plan_snapshot?.plan_name)}</small></span>
    <span><b>${money(c.total_cents)}</b><small>${money(c.paid_cents)} received</small></span>
    <span>${marker ? `<b class="rcm-warning">${esc(marker)}</b>` : ""}<small>${m?.follow_up ? `Follow up ${esc(m.follow_up)}` : ""}</small></span>
    </summary>${detail(c)}</details><div class="actions">${write() && c.status !== "void" ? b("Activity", `revenue-activity:${c.id}`) : ""}</div></div>`;
  }
  function matches(text) {
    return text.toLowerCase().includes(query.toLowerCase());
  }
  function considered(c) {
    if (
      (scope === "patient" && c.patient_id !== patientId) ||
      (carrier && carrier !== carrierOf(c)) ||
      !matches(
        `${pName(c.patient_id)} ${carrierOf(c)} #${c.id} ${c.enrollment_snapshot?.subscriber_id}`,
      )
    )
      return false;
    switch (filterKey) {
      case "open":
        return outstanding(c) || needsFollow(c) || reconcile(c);
      case "follow":
        return needsFollow(c);
      case "reconcile":
        return reconcile(c);
      case "all":
        return true;
      default:
        return c.status === filterKey;
    }
  }

  window.enamelWorkday?.source(
    "claims",
    "Claim worklist",
    "Billing",
    () => {
      const history = new Map(rows("claim_activities").map((x) => [x.claim_id, x]));
      return rows("claims").flatMap((r) => {
        const h = history.get(r.id);
        if (
          r.status === "void" ||
          (!outstanding(r) && !reconcile(r) && !h?.open_issue && !h?.follow_up)
        )
          return [];
        const target = isSubmitted(r) ? dayOffset(localDay(historyDate(r)), 30) : "";
        return [
          {
            id: r.id,
            pid: r.patient_id,
            label: reconcile(r)
              ? "Reconcile claim"
              : h?.open_issue
                ? "Open claim issue"
                : `Claim · ${r.status}`,
            detail: carrierOf(r),
            due: [target, h?.follow_up].filter(Boolean).sort()[0],
            priority: h?.open_issue ? "urgent" : "",
            action: `oc-worklist:${r.id}`,
          },
        ];
      });
    },
    visible,
  );
  window.enamelWorkday?.source(
    "preauth",
    "Preauthorizations",
    "Billing",
    () =>
      rows("preauthorizations")
        .filter((r) => ["pending", "more information"].includes(r.status))
        .map((r) => ({
          id: r.id,
          pid: r.patient_id,
          due: r.follow_up,
          label: r.status === "pending" ? "Pending authorization" : "Information requested",
          detail: r.carrier,
          action: `wd-auth:${r.id}`,
        })),
    visible,
  );
  action("wd-auth", (id) => {
    const r = getAuth(id);
    if (!r) return;
    preFilter = "patient";
    go("Claims", "Preauthorizations", r.patient_id);
    const box = document.querySelector(`[data-preauth-id="${r.id}"] details`);
    if (box) {
      box.open = true;
      box.scrollIntoView({ block: "start" });
    }
  });
  action("oc-worklist", (id) => {
    const c = getClaim(id);
    if (!c) throw Error("Refresh the claim list.");
    scope = "patient";
    carrier = "";
    filterKey = "all";
    query = `#${c.id}`;
    selection.clear();
    go("Claims", "Claim worklist", c.patient_id);
  });
  function worklist() {
    const all = rows("claims");
    const claims = all.filter(considered).reverse();
    const payers = [...new Set(all.map(carrierOf))].sort();
    const submitted = all.filter(isSubmitted);
    const pending = all.filter((c) => ["draft", "ready"].includes(c.status));
    const newClaims =
      write() && current() && enrollments(patientId).length
        ? b("New claim", "revenue-create", "")
        : "";
    const controls =
      select(
        "claim_status",
        "View",
        [
          ["open", "Outstanding & action needed"],
          ["draft", "Drafts"],
          ["ready", "Ready"],
          ["submitted", "Awaiting payment"],
          ["follow", "Follow-up"],
          ["reconcile", "Needs breakdown"],
          ["received", "Received"],
          ["void", "Voided"],
          ["all", "All claims"],
        ],
        filterKey,
      ) +
      select("claim_payer", "Carrier", [["", "All carriers"], ...payers], carrier) +
      select(
        "claim_scope",
        "Patients",
        [
          ["all", "All patients"],
          ["patient", "Current patient"],
        ],
        scope,
      ) +
      field("claim_search", "Search", "search", query, 'placeholder="Patient, claim or member ID"');
    return (
      toolbar(
        "Claims & follow-up",
        "Office-wide · Manual submission and remittance records",
        b("Refresh", "refresh") + b("Export list", "revenue-export-list") + newClaims,
      ) +
      `<div class="rcm-summary">${card("Draft or ready", pending.length, money(total(pending)))}${card("Awaiting payment", money(total(submitted)), `${submitted.length} submitted ${submitted.length === 1 ? "claim" : "claims"}`)}${card("Needs follow-up", all.filter(needsFollow).length, "Issues, due or 30+ days")}${card("Unbilled", unbilled().length, "Services by coverage")}</div>` +
      panel(
        `${claims.length} ${claims.length === 1 ? "claim" : "claims"}`,
        `<div class="rcm-filters">${controls}</div><div class="rcm-commands" id="claim-bulk"></div>${claims.map(claimRow).join("") || notice(all.length ? "No claims match these filters." : "Choose a patient, enroll them in a plan, then review completed treatment in Unbilled.")}`,
        write() ? `<div class="actions">${planAction()}</div>` : "",
      )
    );
  }
  addTab(
    "Claims",
    '<path d="M5 3h14v18l-3.5-2-3.5 2-3.5-2L5 21V3ZM9 8h6M9 12h4"/>',
    worklist,
    visible,
  );
  const claimSet = () =>
    rows("claims").filter((c) => selection.has(c.id) && considered(c) && outstanding(c));
  action("revenue-export-list", () =>
    download(
      `claims-${localDate()}`,
      [
        [
          "Claim",
          "Patient",
          "Service date",
          "Carrier",
          "Status",
          "Billed dollars",
          "Net paid dollars",
          "Issue",
          "Next follow-up",
        ],
        ...rows("claims")
          .filter(considered)
          .map((c) => [
            c.id,
            pName(c.patient_id),
            c.service_date,
            carrierOf(c),
            c.status,
            c.total_cents / 100,
            (c.paid_cents || 0) / 100,
            latest(c.id)?.open_issue,
            latest(c.id)?.follow_up,
          ]),
      ],
      "csv",
    ),
  );
  function bulkBar() {
    const bar = $("#claim-bulk");
    if (!bar || !write()) return;
    const chosen = claimSet();
    const statuses = new Set(chosen.map((c) => c.status));
    const action =
      statuses.size === 1
        ? {
            draft: b("Mark ready", "revenue-batch:ready", ""),
            ready: b("Record submission", "revenue-batch:submitted", ""),
            submitted: b("Post remittance", "remit-entry", ""),
          }[chosen[0].status]
        : "";
    bar.innerHTML = chosen.length
      ? `<b>${chosen.length} selected · ${money(total(chosen))}</b>${action || "Choose claims at the same stage."}${b("Print selected", "cw-selection")}${b("Clear", "revenue-clear")}`
      : `<span class="muted">Select claims at one stage for batch actions. Expand a patient for details.</span>`;
    if (!chosen.length && ["draft", "ready", "submitted"].includes(filterKey))
      bar.innerHTML += b("Select visible", "revenue-select");
  }
  const observer = new MutationObserver(() => {
    if ($("#claim-bulk")) bulkBar();
  });
  observer.observe($("#content"), { childList: true });

  action("cw-selection", () => window.enamelClaimPaper.live(claimSet()));
  action("revenue-select", () => {
    selection = new Set(
      rows("claims")
        .filter(considered)
        .map((i) => i.id),
    );
    render();
  });
  action("revenue-clear", () => {
    selection.clear();
    render();
  });
  document.addEventListener("change", (e) => {
    if (tab !== "Claims") return;
    const el = e.target;
    if (el.matches("[data-claim-id]")) {
      const n = Number(el.dataset.claimId);
      if (el.checked) selection.add(n);
      else selection.delete(n);
      bulkBar();
      return;
    }
    if (el.name === "claim_status") filterKey = el.value;
    else if (el.name === "claim_payer") carrier = el.value;
    else if (el.name === "claim_scope") scope = el.value;
    else if (el.name === "prior_state") preFilter = el.value;
    else return;
    selection.clear();
    render();
  });

  document.addEventListener("input", (event) => {
    const el = event.target;
    if (tab !== "Claims" || el.name !== "claim_search") return;
    const position = el.selectionStart;
    query = el.value;
    selection.clear();
    render();
    const next = $("#content input[name=claim_search]");
    if (next) {
      next.focus({ preventScroll: true });
      next.setSelectionRange(position, position);
    }
  });
  action("revenue-batch", (target) => {
    const chosen = claimSet(),
      ready = target === "ready";
    dialog(
      ready ? "Review claim batch" : "Record manual submission",
      `<div class="wide">${facts({ Claims: chosen.length, Billed: money(total(chosen)) })}${table(
        ["Patient", "Carrier", "Claim", "Billed"],
        chosen.map((c) =>
          row([esc(pName(c.patient_id)), esc(carrierOf(c)), `#${c.id}`, money(c.total_cents)]),
        ),
      )}</div>` +
        field("reference", "Batch reference", "text", "", "required maxlength=150") +
        checkbox(
          "ack",
          ready
            ? "I reviewed the selected claims."
            : "I recorded submission outside Enamel. No claims will be sent by the app.",
          "required",
        ),
      async (d) => {
        await api("revenue/batches", {
          target,
          reference: d.reference,
          acknowledged: !!d.ack,
          items: chosen.map((c) => ({
            id: c.id,
            patient_id: c.patient_id,
            total_cents: c.total_cents,
            last_activity_id: latest(c.id)?.id ?? null,
          })),
        });
        selection.clear();
        filterKey = target;
      },
      ready ? "Save ready batch" : "Save submission",
      true,
    );
  });
  function unbilledList() {
    const items = unbilled(),
      resolved = new Set(rows("discount_corrections").map((r) => r.approval_id)),
      selfPay = new Set(
        rows("procedure_discounts")
          .filter((d) => !resolved.has(d.id))
          .map((d) => d.procedure_id),
      ),
      reversed = new Set(rows("membership_returns").map((r) => r.use_id)),
      discounted = new Set(
        rows("membership_uses")
          .filter((u) => u.discount_cents > 0 && !reversed.has(u.id))
          .map((u) => u.procedure_id),
      );
    return (
      toolbar(
        "Unbilled services",
        "Completed treatment with coverage on the completion date. Review each priority before billing.",
        planAction(),
      ) +
      panel(
        `${items.length} ${items.length === 1 ? "covered service" : "covered services"}`,
        items.length
          ? table(
              ["Patient", "Service", "Completed", "Coverage", "Amount", ""],
              items.map(({ p, e }) =>
                row([
                  esc(pName(p.patient_id)),
                  esc(lineText(p)),
                  esc(localDay(p.completed_at || p.created_at)),
                  esc(coverageLabel(e)),
                  money(p.fee_cents),
                  selfPay.has(p.id)
                    ? b("Review discount", "jump:Account:" + p.patient_id + ":Case discounts")
                    : discounted.has(p.id)
                      ? b(
                          "Review discount",
                          "jump:Account:" + p.patient_id + ":Membership benefits",
                        )
                      : write()
                        ? b("Draft claim", `revenue-create:${p.patient_id}:${e.id}:${p.id}`)
                        : accounts(p.patient_id),
                ]),
              ),
            )
          : notice(
              "No unbilled covered services. Only active coverage on the completion date is considered.",
            ),
      )
    );
  }
  section("Claims", "Claim worklist", "Unbilled", unbilledList);
  function priorRequests() {
    const records = rows("preauthorizations")
      .slice()
      .reverse()
      .filter((a) => {
        const pending = ["pending", "more information"].includes(a.status),
          expired = a.expires && a.expires < localDate();
        if (preFilter === "open") return pending;
        if (preFilter === "due") return pending && due(a.follow_up);
        if (preFilter === "approved") return ["approved", "partial"].includes(a.status) && !expired;
        if (preFilter === "patient") return a.patient_id === patientId;
        return true;
      });
    const start =
      write() && current() && enrollments(patientId).length
        ? b("Request preauthorization", "prior-create", "")
        : planAction();
    return (
      toolbar(
        "Preauthorizations",
        `${workTitle()}Record a request, attach evidence and track the payer response.`,
        start,
      ) +
      panel(
        `${records.length} ${records.length === 1 ? "request" : "requests"}`,
        records
          .map((a) => {
            const open = ["pending", "more information"].includes(a.status);
            const approved = ["approved", "partial"].includes(a.status);
            return `<div class="rcm-entry prior-request" data-preauth-id="${a.id}"><details><summary><span><b>${esc(pName(a.patient_id))}</b><small>#${a.id} · ${esc(a.carrier)}</small></span>
      <span>${badge(approved && a.expires < localDate() ? "expired" : a.status)}<small>${open ? `Follow up ${esc(a.follow_up)}` : esc(a.reference || "")}</small></span>
      <span><b>${money(a.total_cents)}</b><small>${approved ? `${money(a.approved_cents)} approved` : "Requested"}</small></span>
      <span class="${open && due(a.follow_up) ? "rcm-warning" : ""}">${open && due(a.follow_up) ? "Follow up due" : approved ? `Until ${esc(a.expires)}` : esc(a.service_date)}</span></summary>
       <div class="rcm-detail">${facts({ "Estimated date": a.service_date, Plan: a.plan_name, "Member ID": a.subscriber_id, Effective: a.effective, Expires: a.expires, Narrative: a.narrative })}${attachmentList(a.attachments)}${linesTable(a.lines)}${events(a)}${a.events.map((e) => attachmentList(e.attachments)).join("")}
       <div class="actions">${accounts(a.patient_id)}${b("Request worksheet", `cw-request:${a.id}`)}${b("Export request", `rcm-export:preauthorizations:${a.id}`)}</div></div></details>
       ${write() && (open || approved) ? b(open ? "Record response" : "Withdraw", `prior-update:${a.id}`) : ""}</div>`;
          })
          .join("") ||
          notice("No requests here. Select an enrolled patient with planned treatment to begin."),
        select(
          "prior_state",
          "Show requests",
          [
            ["open", "Awaiting response"],
            ["due", "Follow-up due"],
            ["approved", "Approved or partial"],
            ["patient", "Current patient"],
            ["all", "All requests"],
          ],
          preFilter,
        ),
      )
    );
  }
  section("Claims", "Claim worklist", "Preauthorizations", priorRequests);
  action("prior-update", (id) => {
    const a = getAuth(id),
      open = ["pending", "more information"].includes(a.status);
    dialog(
      `Request #${id} · ${pName(a.patient_id)}`,
      note(
        `${a.carrier} · ${a.subscriber_id} · ${money(a.total_cents)} requested. Approved amounts are estimates only.`,
      ) +
        select(
          "status",
          "Response",
          open ? ["approved", "partial", "more information", "denied", "withdrawn"] : ["withdrawn"],
        ) +
        field("reference", "Authorization or reference", "text", "", "maxlength=160") +
        dollars("amount", "Approved amount ($)", (a.total_cents / 100).toFixed(2)) +
        field("effective", "Valid from", "date", localDate(), "required") +
        field("expires", "Valid through", "date", dayOffset(localDate(), 90), "required") +
        field("follow_up", "Next follow-up", "date", dayOffset(localDate(), 7), "required") +
        field("note", "Payer response or reason", "textarea", "", "required maxlength=4000") +
        docs(a.patient_id),
      async (d) => {
        const approved = ["approved", "partial"].includes(d.status);
        await api(`revenue/preauthorizations/${id}/status`, {
          patient_id: a.patient_id,
          revision: a.revision,
          status: d.status,
          note: d.note,
          reference: d.reference,
          approved_cents: approved ? cents(d.amount) : null,
          effective: d.effective,
          expires: d.expires,
          follow_up: d.follow_up,
          document_ids: docIds(d),
        });
        preFilter = "all";
      },
      "Save response",
      true,
    );
    const type = $("#fields [name=status]");
    function update() {
      const accepted = ["approved", "partial"].includes(type.value);
      for (const key of ["amount", "effective", "expires", "follow_up"]) {
        const input = $(`#fields [name=${key}]`);
        input.disabled = key === "follow_up" ? type.value !== "more information" : !accepted;
        input.parentElement.hidden = input.disabled;
      }
      $("#fields [name=reference]").required = accepted;
    }
    type.addEventListener("change", update);
    update();
  });
  const fileInfo = {
    preauthorizations: ["preauthorization", "preauthorization"],
    claim_batches: ["claims", "manual claim batch"],
    remittances: ["remittance", "posted remittance"],
  };
  action("rcm-export", (kind, id) => {
    const [name, label] = fileInfo[kind];
    return download(`${name}-${id}`, {
      format: `Enamel ${label} · fictional records`,
      version: 1,
      record: byId(kind, id),
    });
  });
  section("Claims", "Claim worklist", "Batches", () => {
    const items = rows("claim_batches").slice().reverse();
    return (
      toolbar(
        "Claim batches",
        "Manual tracking · JSON contains the claim and attachment manifest. File contents stay in the chart.",
        b("Open worklist", "jump:Claims"),
      ) +
      panel(
        `${items.length} recorded ${items.length === 1 ? "batch" : "batches"}`,
        items
          .map(
            (batch) =>
              `<details class="work-details"><summary>${esc(batch.reference)} · ${batch.count} claims · ${money(batch.total_cents)} · ${esc(batch.status)} · ${esc(date(batch.created_at))}</summary>${table(
                ["Claim", "Patient", "Carrier", "Attachments", "Total"],
                batch.claims.map((c) =>
                  row([
                    `#${c.claim_id}`,
                    esc(c.name),
                    esc(c.carrier),
                    esc(c.attachments.map((a) => a.name).join(", ") || "—"),
                    money(c.total_cents),
                  ]),
                ),
              )}<div class="actions">${b("Batch worksheets", `cw-batch:${batch.id}`)}${b("Export batch", `rcm-export:claim_batches:${batch.id}`)}</div></details>`,
          )
          .join("") ||
          notice("Select one or more drafts on the claim worklist to review and record a batch."),
      )
    );
  });
  function remitTemplate(claims) {
    return {
      reference: "",
      method: "eft",
      received_on: localDate(),
      deposit_cents: 0,
      post_writeoffs: false,
      claims: claims.map((c) => ({
        claim_id: c.id,
        lines: c.lines.map((l) => ({
          procedure_id: l.procedure_id,
          payment_cents: 0,
          writeoff_cents: 0,
          deductible_cents: 0,
        })),
      })),
    };
  }
  async function preview(request) {
    const epoch = window.enamelSessionEpoch;
    const result = await api("revenue/remittances/preview", request);
    if (epoch !== window.enamelSessionEpoch) return;
    review = { request, review: result };
    go("Claims", "Remittances");
    return { skipReload: true };
  }
  function entry(claims, draft) {
    if (!claims.length) throw Error("Select submitted claims on the claim worklist.");
    if (new Set(claims.map(carrierOf)).size > 1) throw Error("Choose claims for the same carrier.");
    const data = draft || remitTemplate(claims);
    const input = (k, label, amount) =>
      `<label><small>${esc(label)}</small><input name="${k}" type="number" aria-label="${esc(label)}" min="0" max="1000000" required step="0.01" value="${(amount / 100).toFixed(2)}"></label>`;
    const serviceEntries = claims
      .map(
        (
          c,
          ci,
        ) => `<fieldset class="wide rcm-lines"><legend>Claim #${c.id} · ${esc(pName(c.patient_id))} · ${money(c.total_cents)}</legend>
       ${c.lines
         .map((l, li) => {
           const prior = data.claims[ci].lines.find((x) => x.procedure_id === l.procedure_id);
           return `<div class="rcm-line"><div><b>${esc(l.code)} · ${money(l.fee_cents)}</b><small>${esc(l.description)}</small></div>${input(`pay_${ci}_${li}`, "Payment ($)", prior.payment_cents)}${input(`off_${ci}_${li}`, "Write-off ($)", prior.writeoff_cents)}${input(`ded_${ci}_${li}`, "Deductible ($)", prior.deductible_cents)}</div>`;
         })
         .join("")}</fieldset>`,
      )
      .join("");
    dialog(
      `Payer remittance · ${carrierOf(claims[0])}`,
      field(
        "reference",
        "Check or EFT reference",
        "text",
        data.reference,
        "required maxlength=150",
      ) +
        select(
          "method",
          "Received by",
          [
            ["eft", "Electronic transfer"],
            ["check", "Check"],
            ["other", "Other"],
          ],
          data.method,
        ) +
        field(
          "received_on",
          "Received on",
          "date",
          data.received_on,
          `required max="${localDate()}"`,
        ) +
        dollars(
          "control",
          "Deposit total ($)",
          draft ? (data.deposit_cents / 100).toFixed(2) : "",
        ) +
        serviceEntries +
        `<div class="wide">${checkbox("adjust", "Post reported write-offs as separate ledger adjustments", data.post_writeoffs ? "checked" : "")}</div>` +
        note(
          "The next step previews all account changes. Zero-payment responses post no receipt. Correct a posted credit with a refund or adjustment.",
        ) +
        `<div class="actions wide">${b("Download JSON template", "remit-template")}</div>`,
      (d) =>
        preview({
          reference: d.reference,
          received_on: d.received_on,
          method: d.method,
          deposit_cents: cents(d.control),
          post_writeoffs: !!d.adjust,
          claims: claims.map((c, ci) => ({
            claim_id: c.id,
            lines: c.lines.map((l, li) => ({
              procedure_id: l.procedure_id,
              payment_cents: cents(d[`pay_${ci}_${li}`]),
              writeoff_cents: cents(d[`off_${ci}_${li}`]),
              deductible_cents: cents(d[`ded_${ci}_${li}`]),
            })),
          })),
        }),
      "Preview posting",
      true,
    );
    $("#fields [data-work=remit-template]").dataset.work =
      `remit-template:${claims.map((c) => c.id).join(",")}`;
  }
  action("remit-template", (ids) =>
    download(`remittance-template-${localDate()}`, remitTemplate(ids.split(",").map(getClaim))),
  );
  action("remit-entry", () => entry(claimSet()));
  action("remit-revise", () =>
    entry(
      review.request.claims.map((c) => getClaim(c.claim_id)),
      review.request,
    ),
  );
  action("remit-import", () => {
    dialog(
      "Load remittance JSON",
      note(
        "Use the local template from Post remittance on the claim worklist. Amounts in JSON must be integer cents. Use fictional records only.",
      ) +
        '<label class="wide">Remittance file<input type="file" accept=".json,application/json" id="remit-upload" required></label>',
      async () => {
        const f = $("#remit-upload").files[0];
        if (!f || f.size > 1000000) throw Error("Select a JSON file up to 1 MB.");
        let data;
        try {
          data = JSON.parse(await f.text());
        } catch {
          throw Error("Could not read this JSON. Check the remittance template.");
        }
        return preview(data);
      },
      "Preview file",
    );
  });
  function receiptTable(s) {
    return (
      facts({
        Payer: s.carrier,
        Reference: s.reference,
        Deposit: money(s.deposit_cents),
        Method: s.method,
        Received: s.received_on,
        "Payment allocated": money(s.allocated_cents),
        "Unallocated credit": money(s.unallocated_cents),
        "Write-offs reported": money(s.reported_writeoff_cents),
        "Adjustments posted on confirmation": money(s.adjustment_cents),
      }) +
      (s.unallocated_cents
        ? notice("Some credit will remain unallocated. Review the account after posting.")
        : "") +
      s.claims
        .map(
          (c) =>
            `<div class="rcm-balance"><b>${esc(c.name)} · Claim #${c.claim_id}</b> <span>Balance ${money(c.balance_before_cents)} → ${money(c.balance_after_cents)}</span></div>${table(
              ["Service", "Open", "Paid", "Applied", "Write-off", "Deductible"],
              c.lines.map((l) =>
                row([
                  esc(l.code),
                  money(l.open_cents),
                  money(l.payment_cents),
                  money(l.allocated_cents),
                  money(l.reported_writeoff_cents),
                  money(l.deductible_cents),
                ]),
              ),
            )}`,
        )
        .join("")
    );
  }
  window.enamelReceiptTable = receiptTable;
  function remittances() {
    const history = rows("remittances").slice().reverse();
    return (
      toolbar(
        "Payer remittances",
        "Review a payment across claims, including zero responses and reported write-offs.",
        write() ? b("Load JSON", "remit-import") + b("Choose claims", "remit-choose", "") : "",
      ) +
      (review && write()
        ? panel(
            "Review before posting",
            `<div class="body">${notice("Preview only. No payment, adjustment or allocation has been saved.")}${receiptTable(review.review)}
     <div class="actions">${b("Discard preview", "remit-cancel")}${b("Edit amounts", "remit-revise")}${b("Confirm posting", "remit-confirm", "")}</div></div>`,
          )
        : "") +
      panel(
        "Posting history",
        history.length
          ? history
              .map(
                (r) =>
                  `<details class="work-details"><summary>${esc(r.reference)} · ${esc(r.carrier)} · ${money(r.deposit_cents)} · ${esc(r.received_on)}</summary>${receiptTable(r.review)}<div class="actions">${b("Export remittance", `rcm-export:remittances:${r.id}`)}</div></details>`,
              )
              .join("")
          : notice(
              "Select submitted claims in the worklist to post a payment or download a template.",
            ),
      )
    );
  }
  action("remit-choose", () => {
    selection.clear();
    query = carrier = "";
    filterKey = "submitted";
    scope = "all";
    go("Claims", "Claim worklist");
  });
  action("remit-cancel", () => {
    review = null;
    render();
  });
  action("remit-confirm", () => {
    const current = review;
    dialog(
      "Post payer remittance",
      note(
        `${current.review.carrier} · ${current.review.reference} · ${money(current.review.deposit_cents)} in payments and ${money(current.review.adjustment_cents)} in adjustments. Entries are permanent. Corrections use adjustments or refunds.`,
      ) + checkbox("confirm", "I reviewed the receipt and procedure amounts.", "required"),
      async (d) => {
        await api("revenue/remittances", { ...current, confirm: !!d.confirm });
        review = null;
        selection.clear();
      },
      "Post to ledger",
    );
  });
  section("Claims", "Claim worklist", "Remittances", remittances);
})();
