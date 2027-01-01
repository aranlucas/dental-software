"use strict";
(() => {
  const {
    role,
    section,
    button: b,
    action,
    dialog,
    select,
    records: rows,
    byId: get,
    remote,
    summary,
    note,
    notice,
    check,
    actions,
    cents,
    confirm,
    requestId,
    paper,
    download,
    facts,
  } = workspace;
  const write = () => role("admin", "billing");
  const labels = {
    primary: "Next payer available",
    waiting: "Waiting for results",
    review: "Ready for review",
    changed: "Review changed",
    reviewed: "Reviewed",
    blocked: "Check coverage",
  };
  const sourceNames = {
    missing: "Outside EOB needed",
    waiting: "Waiting for response",
    breakdown: "Needs breakdown",
    mismatch: "Check coverage or date",
    external: "Outside EOB",
    recorded: "Payer response",
    replace: "Replace outside EOB",
  };
  let queue = [],
    status = "all",
    mine = false;
  window.addEventListener("enamel-logout", () => {
    queue = [];
    status = "all";
    mine = false;
  });
  const ordinal = (n) => ["", "Primary", "Secondary", "Tertiary"][n] || `Payer ${n}`;
  const claim = (id) => get("claims", id);
  function info(id) {
    const row = queue.find((r) => r.claim_id === Number(id));
    if (!row) throw Error("Refresh the coordination list.");
    return row;
  }
  function supporting(pid) {
    const list = role("admin") ? rows("documents").filter((d) => d.patient_id === pid) : [];
    return list.length
      ? `<fieldset class="wide procedure-checks"><legend>Supporting documents · up to 10</legend>${list.map((d) => check(`support_${d.id}`, d.name)).join("")}</fieldset>`
      : "";
  }
  function ids(d) {
    return Object.keys(d)
      .filter((k) => k.startsWith("support_"))
      .map((k) => Number(k.slice(8)));
  }
  function detail(a, editable = false) {
    const serviceRows = a.lines.flatMap((l) =>
      l.prior.map((prior, i) => {
        const payer = a.coverage[i],
          amounts = prior.amounts;
        return row([
          `${esc(l.code)}<p>#${l.procedure_id} · ${money(l.fee_cents)}</p>`,
          `${esc(payer.carrier)}<p>${esc(ordinal(i + 1))} · ${esc(payer.member_id)}</p>`,
          `${esc(sourceNames[prior.status])}<p>${prior.claim_id ? `Claim #${prior.claim_id}` : esc(prior.reference || "")}</p>${editable && write() && ["waiting", "breakdown"].includes(prior.status) && ["submitted", "received"].includes(prior.claim_status) ? b("Payer breakdown", `revenue-breakdown:${prior.claim_id}`) : ""}`,
          amounts ? money(amounts.payment_cents) : "—",
          amounts ? money(amounts.writeoff_cents) : "—",
          amounts ? money(amounts.deductible_cents) : "—",
        ]);
      }),
    );
    return (
      table(
        ["Procedure", "Earlier payer", "Source", "Paid", "Write-off", "Deductible"],
        serviceRows,
      ) +
      `<p class="cob-amounts"><span>Billed <b>${money(a.total_cents)}</b></span><span>Earlier payments <b>${money(a.prior_paid_cents)}</b></span><span>Before adjustments <b>${a.complete ? money(a.remaining_cents) : "Pending"}</b></span></p>` +
      notice(
        "The remaining figure subtracts earlier payments from each fee, with a minimum of zero. Check reported write-offs, deductibles and the ledger separately. This figure does not predict payer benefits or the patient's balance.",
      )
    );
  }
  function externalLines(a, payer) {
    return a.lines.filter((l) =>
      l.prior.some(
        (r) =>
          r.enrollment_id === payer.enrollment_id &&
          ["external", "missing", "replace"].includes(r.status),
      ),
    );
  }
  function card(r) {
    const c = claim(r.claim_id);
    if (!c) return "";
    const a = r.assessment,
      p = patient(c.patient_id),
      payer = c.plan_snapshot?.carrier;
    const past = rows("coordination_reviews")
      .filter((e) => e.claim_id === r.claim_id)
      .reverse();
    const header = `<div class="cob-header"><div>${person(p)}<p>Claim #${c.id} · ${esc(c.service_date)} · ${esc(c.status)}</p></div><div><b>${esc(payer)}</b><p>${esc(ordinal(a?.ordinal || 1))} · ${money(c.total_cents)}</p></div><span class="cob-status cob-${r.status}">${esc(labels[r.status])}</span></div>`;
    const buttons = [];
    if (r.next && write())
      buttons.push(
        b(`Draft ${ordinal(r.next.ordinal).toLowerCase()} claim`, `cob-next:${c.id}`, ""),
      );
    if (write() && a)
      for (const payer of a.coverage.slice(0, -1)) {
        const missing = externalLines(a, payer);
        if (missing.length)
          buttons.push(
            b(`Outside EOB · ${payer.carrier}`, `cob-external:${c.id}:${payer.enrollment_id}`),
          );
      }
    if (a?.complete && write())
      buttons.push(
        b(
          r.status === "reviewed" ? "Revise review" : "Review results",
          `cob-review:${c.id}`,
          r.status === "reviewed" ? "secondary" : "",
        ),
      );
    if (a) buttons.push(b("Print review", `cob-print:${c.id}`));
    buttons.push(b("Account", `jump:Account:${c.patient_id}`));
    return `<section class="panel cob-entry">${header}
 ${r.reason ? notice(r.reason) : ""}
 ${r.next ? `<div class="cob-next"><small>Next payer</small><b>${esc(r.next.payer.carrier)}</b> · ${esc(r.next.payer.plan)} · ${r.next.lines.length} unclaimed services</div>` : ""}
 ${a ? detail(a, true) : ""}
 ${past.length ? `<details class="cob-history"><summary>Review history (${past.length})</summary>${past.map((e) => `<div class="work-event"><b>${esc(date(e.created_at))} · ${esc(e.recorded_by?.name)}</b><p>${esc(e.note)}</p><p>${e.attachments.map((d) => esc(d.name)).join(", ")}</p>${b("Previous figures", `cob-snapshot:${e.id}`)}</div>`).join("")}</details>` : ""}
 ${actions(...buttons)}</section>`;
  }
  function view(data) {
    queue = data.items;
    const filtered = queue.filter(
      (r) =>
        (!mine || claim(r.claim_id)?.patient_id === patientId) &&
        (status === "all" || (status === "next" && r.next) || status === r.status),
    );
    const selected = queue.filter((r) => !mine || claim(r.claim_id)?.patient_id === patientId);
    return (
      summary([
        ["Next payer", selected.filter((r) => r.next).length, "Services available"],
        ["Waiting", selected.filter((r) => r.status === "waiting").length, "Earlier results"],
        [
          "To review",
          selected.filter((r) => ["review", "changed"].includes(r.status)).length,
          "Ready for staff",
        ],
        ["Reviewed", selected.filter((r) => r.status === "reviewed").length, "Current figures"],
      ]) +
      `<div class="cob-tools">${select("cob_status", "Filter claims", [["all", "All coordination"], ["next", "Next payer available"], ...Object.entries(labels).filter(([k]) => k !== "primary")], status)}
 ${current() ? check("cob_mine", `Only ${current().name}`, mine ? "checked" : "") : ""}${filtered.length ? b("Export list", "cob-export") : ""}</div>` +
      (filtered.length
        ? filtered.map(card).join("")
        : notice(
            "No coordination items match. Claims with more than one active payer on their service date appear here.",
          ))
    );
  }
  function draw() {
    return `<div class="cob-page">${toolbar("Coordination of benefits", "Review earlier payer responses before releasing secondary and later claims.", b("Refresh", "refresh"))}${remote("cob/queue", view)}</div>`;
  }
  section("Claims", "Claim worklist", "Coordination", draw, () =>
    role("admin", "billing", "read_only"),
  );
  document.addEventListener("change", (e) => {
    if (!e.target.closest(".cob-tools")) return;
    if (e.target.name === "cob_status") status = e.target.value;
    else if (e.target.name === "cob_mine") mine = e.target.checked;
    else return;
    render();
  });
  action("cob-export", async () => {
    const filtered = queue.filter(
      (r) =>
        (!mine || claim(r.claim_id)?.patient_id === patientId) &&
        (status === "all" || (status === "next" && r.next) || status === r.status),
    );
    await download(
      "coordination",
      [
        ["Claim", "Patient", "Date", "Payer", "Review", "Earlier payments (cents)", "Next payer"],
        ...filtered.map((r) => {
          const c = claim(r.claim_id);
          return [
            c.id,
            patient(c.patient_id)?.name,
            c.service_date,
            c.plan_snapshot?.carrier,
            labels[r.status],
            r.assessment?.prior_paid_cents,
            r.next?.payer.carrier,
          ];
        }),
      ],
      "csv",
    );
  });
  action("cob-next", (id) => {
    const { next: n } = info(id),
      key = requestId();
    dialog(
      `Draft ${ordinal(n.ordinal).toLowerCase()} claim`,
      note(`${patient(n.patient_id).name} · ${n.service_date} · from claim #${id}`) +
        `<div class="wide">${facts({ Payer: n.payer.carrier, Plan: n.payer.plan, Member: n.payer.member, "Member ID": n.payer.member_id })}</div>` +
        `<div class="wide procedure-checks">${n.lines.map((l) => check(`proc_${l.procedure_id}`, `${l.code} · ${l.description} · ${money(l.fee_cents)}`, "checked")).join("")}</div>` +
        note(
          "This creates a draft at the billed fees. Review the prior payer breakdown before marking it ready. No additional charge or submission is created.",
        ) +
        confirm("I verified the services and next payer."),
      async (d) => {
        await api("cob/next", {
          patient_id: n.patient_id,
          claim_id: n.claim_id,
          expected: n,
          procedure_ids: n.lines
            .filter((l) => d[`proc_${l.procedure_id}`])
            .map((l) => l.procedure_id),
          confirm: !!d.confirm,
          request_id: key,
        });
        status = "all";
      },
      "Create next claim",
      true,
    );
  });
  action("cob-external", (id, enrollment) => {
    const { assessment: a } = info(id);
    const payer = a.coverage.find((p) => p.enrollment_id === Number(enrollment));
    const services = externalLines(a, payer);
    const key = requestId();
    const moneyField = (line, prefix, label, amount) =>
      field(
        `${prefix}_${line.procedure_id}`,
        label,
        "number",
        ((amount || 0) / 100).toFixed(2),
        `min=0 max=${line.fee_cents / 100} step=0.01 required`,
      );
    const inputs = services
      .map((l) => {
        const p = l.prior.find((x) => x.enrollment_id === payer.enrollment_id);
        return `<div class="wide cob-fields">${check("service_" + l.procedure_id, `${l.code} · ${money(l.fee_cents)} · #${l.procedure_id}`, p.eob_id ? "" : "checked")}${moneyField(l, "paid", "Payment ($)", p.amounts?.payment_cents)}${moneyField(l, "off", "Write-off ($)", p.amounts?.writeoff_cents)}${moneyField(l, "ded", "Deductible ($)", p.amounts?.deductible_cents)}</div>`;
      })
      .join("");
    dialog(
      "Earlier payer · outside EOB",
      note(
        `${patient(a.patient_id).name} · ${payer.carrier} · ${a.service_date}. Only include lines covered by the outside explanation of benefits. Selecting a previous line records a correction. This does not post money.`,
      ) +
        field("reference", "EOB reference", "text", "", "required maxlength=100") +
        field(
          "response_date",
          "Response date",
          "date",
          localDate(),
          `min="${esc(a.service_date)}" max="${localDate()}" required`,
        ) +
        inputs +
        supporting(a.patient_id) +
        field("note", "Source or correction reason", "textarea", "", "required maxlength=1200") +
        confirm("I checked these amounts against an outside EOB."),
      async (d) => {
        const lines = services
          .filter((l) => d["service_" + l.procedure_id])
          .map((l) => ({
            procedure_id: l.procedure_id,
            payment_cents: cents(d["paid_" + l.procedure_id]),
            writeoff_cents: cents(d["off_" + l.procedure_id]),
            deductible_cents: cents(d["ded_" + l.procedure_id]),
          }));
        await api("cob/external", {
          claim_id: a.claim_id,
          patient_id: a.patient_id,
          enrollment_id: payer.enrollment_id,
          response_date: d.response_date,
          reference: d.reference,
          note: d.note,
          expected: a,
          lines,
          document_ids: ids(d),
          confirm: !!d.confirm,
          request_id: key,
        });
        status = "all";
      },
      "Record EOB",
      true,
    );
  });
  action("cob-review", (id) => {
    const { assessment: a, review_id } = info(id),
      key = requestId(),
      c = claim(id);
    const change = c.status === "draft";
    dialog(
      `Review ${ordinal(a.ordinal).toLowerCase()} claim #${id}`,
      note(`${patient(a.patient_id).name} · ${a.coverage.at(-1).carrier} · ${a.service_date}`) +
        `<div class="wide">${detail(a)}</div>` +
        supporting(a.patient_id) +
        field("note", "Coordination review note", "textarea", "", "required maxlength=1200") +
        confirm(
          "I verified the coverage order and earlier payer results for every listed service.",
        ),
      async (d) => {
        await api("cob/review", {
          patient_id: a.patient_id,
          claim_id: a.claim_id,
          prior_id: review_id ?? null,
          expected: a,
          document_ids: ids(d),
          note: d.note,
          request_id: key,
          confirm: !!d.confirm,
        });
        status = "all";
      },
      change ? "Review and mark ready" : "Save review",
      true,
    );
  });
  function print(a, record) {
    const p = patient(a.patient_id),
      payer = a.coverage.at(-1);
    paper(
      `Coordination · claim #${a.claim_id}`,
      `<article><h2>${esc(ordinal(a.ordinal))} claim #${a.claim_id}</h2><p>${esc(p.name)} · ${esc(a.service_date)} · ${esc(payer.carrier)} · ${esc(payer.plan)} · ${esc(payer.member_id)}</p>
 ${detail(a)}${record ? `<p>Review #${record.id} · ${esc(date(record.created_at))} · ${esc(record.recorded_by?.name)}</p><p>${esc(record.note)}</p>` : "<p>Current review worksheet</p>"}</article>`,
    );
  }
  action("cob-print", (id) => print(info(id).assessment));
  action("cob-snapshot", (id) => {
    const record = get("coordination_reviews", id);
    print(record.assessment, record);
  });
})();
