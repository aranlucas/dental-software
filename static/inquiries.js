"use strict";
(() => {
  const {
    role,
    section,
    records: rows,
    byId: get,
    action,
    button: b,
    notice,
    note,
    dialog,
    confirm,
    requestId,
    paper,
    summary,
    select,
    facts,
    events,
    actions,
    go,
    download,
  } = workspace;
  const title = "Status inquiries",
    kind = "status_inquiries",
    apiPath = "exchange/inquiries";
  const edit = () => role("admin", "billing");
  const path = (q) => `${apiPath}/${q.id}`;
  const name = (c) => patient(c.patient_id)?.name || `Patient #${c.patient_id}`;
  const claim = (id) => get("claims", id),
    inquiry = (id) => get(kind, id);
  const list = (c) =>
    rows(kind)
      .filter((q) => q.claim_id === c.id)
      .reverse();
  const profile = (c) => rows("exchange_profiles").findLast((p) => c.plan_id === p.plan_id);
  const follow = (c) => rows("claim_activities").findLast((x) => x.claim_id === c.id);
  const active = (q) => q && ["prepared", "sent"].includes(q.status);
  const due = (q) => q?.status === "sent" && q.follow_up <= localDate();
  const reported = (n) => (Number.isInteger(n) ? money(n) : "Unspecified");
  const codes = (s) => [s.category, s.code, s.entity].filter(Boolean).join(" · ");
  const tone = (status) =>
    ["denied", "rejected", "cannot process", "not found", "inquiry error"].includes(status)
      ? "ci-alert"
      : status.startsWith("pending") ||
          [
            "administrative hold",
            "information requested",
            "split claim",
            "sent",
            "prepared",
          ].includes(status)
        ? "ci-wait"
        : "";
  function states(values) {
    return values
      .map(
        (s) =>
          `<div class="ci-state ${tone(s.status)}"><span><b>${esc(s.status)}</b> <small>${esc(codes(s))}</small></span><span>As of ${esc(s.as_of)}</span>${s.reported_cents != null ? `<span>Reported ${money(s.reported_cents)}</span>` : ""}${s.remittance_date ? `<span>Remittance ${esc(s.remittance_date)}</span>` : ""}${s.check_date ? `<span>Check ${esc(s.check_date)}</span>` : ""}</div>`,
      )
      .join("");
  }
  function reply(result) {
    return `<div class="ci-reply">
      <h4>277 · ${esc(result.number)} · ${esc(result.date)}</h4>
      ${result.payer_control ? `<p>Payer control ${esc(result.payer_control)}</p>` : ""}
      ${result.historical ? notice("Historical reply. The request closed or the claim has changed. Current claim activity stays as recorded.") : ""}
      ${states(result.states)}
      ${result.lines.map((l) => `<div class="ci-line"><b>${esc(window.enamelProfessional.paymentLabel(l))}</b> · Procedure #${l.procedure_id} · Billed ${money(l.fee_cents)} · Reported ${reported(l.reported_cents)}${states(l.states)}</div>`).join("")}
      ${notice("Status only. Verify payment separately in Electronic advice or Remittances. No money will be posted.")}
    </div>`;
  }
  function request(q) {
    return facts({
      Claim: `#${q.claim_id} · ${q.name}`,
      "Date of service": q.service_date,
      ...(q.format === "837P"
        ? {
            "Professional services": q.lines
              .map(window.enamelProfessional.paymentLabel)
              .join(" / "),
          }
        : {}),
      "Submitted fee": money(q.fee_cents),
      Carrier: q.carrier,
      Member: q.member,
      Trace: q.trace,
      "Payer control": q.details.payer_control,
      "Billing provider": q.route.organization,
      "Payer ID": q.route.payer_id,
      Routing: `${q.route.sender} → ${q.route.receiver}`,
    });
  }
  function inquiryTools(q) {
    if (!edit()) return "";
    const change = (label, status, cls = "secondary") =>
      b(label, `ci-change:${q.id}:${status}`, cls);
    if (q.status === "prepared")
      return change("Record 276 handoff", "sent", "") + change("Retire 276", "retired");
    if (q.status === "sent")
      return b("Import status 277", `ci-import:${q.id}`, "") + change("Close inquiry", "closed");
    if (q.status === "closed") return b("Record late reply", `ci-import:${q.id}`);
    return "";
  }
  function timeline(q) {
    return `<article class="ci-history">
    <div class="ci-trace"><b>276 · ${esc(q.request.trace)}</b> ${badge(q.status)} <small>${esc(date(q.created_at))}</small></div>
    ${q.reply ? reply(q.reply) : ""}
    ${actions(inquiryTools(q), b("Inspect 276", `ci-inspect:${q.id}`), b("Download 276", `ci-download:${q.id}`), b("Print history", `ci-print:${q.id}`))}
    <details><summary>Request and activity</summary>${request(q.request)}${events(q)}</details>
    </article>`;
  }
  let category = "all",
    payer = "",
    pin = null,
    opened = null;
  function reset() {
    category = "all";
    payer = "";
    opened = pin = null;
  }
  window.addEventListener("enamel-logout", reset);
  function start(c) {
    if (!edit() || c.status !== "submitted") return "";
    const p = profile(c);
    if (
      !p ||
      (p.format === "837P") !== !!c.plan_snapshot.is_medical ||
      p.carrier !== c.plan_snapshot.carrier ||
      p.plan_name !== c.plan_snapshot.plan_name
    ) {
      return (
        notice("Review the test payer profile before preparing a status file.") +
        (role("admin") ? b("Set up test profile", `ex-profile:${c.plan_id}`) : "")
      );
    }
    return b("New 276 inquiry", `ci-new:${c.id}`, "");
  }
  function entry({ c, history, latest }) {
    const a = follow(c),
      status = latest?.reply?.states[0]?.status || latest?.status || "available";
    const pending = active(latest),
      focus = opened === c.id || pin === c.id;
    return `<details class="ci-row work-details" ${focus ? "open" : ""}>
      <summary><span><b>${esc(name(c))}</b><small>#${c.id} · ${esc(c.plan_snapshot.carrier)}${c.plan_snapshot.is_medical ? " · 837P" : ""}</small></span>
      <span>${money(c.total_cents)}<small>Service ${esc(c.service_date)}</small></span>
      <span class="${tone(status)}">${badge(status)}<small>${latest ? esc(latest.request.trace) : "No previous request"}</small></span>
      <span class="${due(latest) ? "rcm-warning" : ""}">${latest?.status === "sent" ? `Review ${esc(latest.follow_up)}` : `${esc(c.status)}`}<small>${esc(a?.open_issue || "")}</small></span></summary>
      <div class="ci-detail">${a ? `<p>Last activity · ${esc(a.kind)} ${esc(a.reference || "")} ${a.follow_up ? " · Follow up " + esc(a.follow_up) : ""}</p>` : ""}
      <div class="actions">${pending ? "" : start(c)}${b("Open claim", `oc-worklist:${c.id}`)}${edit() ? b("Log activity", `revenue-activity:${c.id}`) : ""}</div>
      ${history.map(timeline).join("")}</div></details>`;
  }
  function draw() {
    const data = rows("claims")
      .filter(
        (c) =>
          (c.status === "submitted" && (!c.plan_snapshot?.is_medical || c.exchange_file_id)) ||
          rows(kind).some((q) => q.claim_id === c.id),
      )
      .map((c) => {
        const history = list(c);
        return { c, history, latest: history[0] };
      });
    const shown = data.filter(
      ({ c, latest, history }) =>
        (!payer || c.plan_snapshot.carrier === payer) &&
        (!pin || pin === c.id) &&
        (category === "all" ||
          (category === "patient" && c.patient_id === patientId) ||
          (category === "due" && due(latest)) ||
          (category === "eligible" && !active(latest) && c.status === "submitted") ||
          (category === "history" && history.length > 0) ||
          category === latest?.status),
    );
    const rank = (x) =>
      due(x.latest) ? 0 : active(x.latest) ? 1 : x.c.status === "submitted" ? 2 : 3;
    shown.sort(
      (a, b) =>
        rank(a) - rank(b) || a.c.service_date.localeCompare(b.c.service_date) || a.c.id - b.c.id,
    );
    return (
      toolbar(
        title,
        "Track test 276 requests and claim-level 277 replies. No data is sent.",
        actions(b("Claim files", "ci-files"), b("Refresh", "refresh")),
      ) +
      summary([
        [
          "Available",
          data.filter((x) => x.c.status === "submitted" && !active(x.latest)).length,
          "Submitted claims",
        ],
        [
          "Prepared",
          data.filter((x) => x.latest?.status === "prepared").length,
          "Awaiting handoff",
        ],
        [
          "Awaiting reply",
          data.filter((x) => x.latest?.status === "sent").length,
          "Recorded handoffs",
        ],
        ["Review due", data.filter((x) => due(x.latest)).length, "Including today"],
      ]) +
      panel(
        "Claim status",
        `<div id="ci-filters" class="rcm-filters">
      ${select(
        "ci-category",
        "Show",
        [
          ["all", "All claims"],
          ["patient", current()?.name || "Current patient"],
          ["eligible", "Available"],
          ["prepared", "Prepared"],
          ["sent", "Awaiting reply"],
          ["due", "Review due"],
          ["answered", "Answered"],
          ["history", "With history"],
        ],
        category,
      )}
      ${select("ci-carrier", "Carrier", [["", "All carriers"], ...Array.from(new Set(data.map((x) => x.c.plan_snapshot.carrier))).sort()], payer)}
      ${pin ? b("Show all claims", "ci-clear") : ""}</div>` +
          (shown.map(entry).join("") ||
            `<div class="body">${notice("No claims in this view. Submit a completed-service claim to check its status. Medical claims need a recorded 837P file.")}</div>`),
      ) +
      notice(
        "Use Claim files for 999 and 277CA acknowledgments. Use Electronic advice for 835 payments.",
      )
    );
  }
  section("Claims", "Claim worklist", title, draw, () => role("admin", "billing", "read_only"));
  action("ci-files", () => go("Claims", "Claim files"));
  action("ci-jump", (id) => {
    reset();
    pin = Number(id);
    go("Claims", title, claim(id).patient_id);
  });
  action("ci-clear", () => {
    reset();
    render();
  });
  document.addEventListener("change", (e) => {
    if (!e.target.closest("#ci-filters")) return;
    pin = opened = null;
    if (e.target.name === "ci-category") category = e.target.value;
    if (e.target.name === "ci-carrier") payer = e.target.value;
    render();
  });
  function focus(id) {
    opened = id;
    category = "all";
  }
  action("ci-print", (id) => {
    const q = inquiry(id);
    paper(
      "Status history",
      `<article><h2>Claim status · Test only</h2>${request(q.request)}${q.reply ? reply(q.reply) : ""}${events(q)}</article>`,
    );
  });
  async function showFile(id, inspect) {
    const q = inquiry(id),
      epoch = window.enamelSessionEpoch;
    const data = await api(path(q), undefined, "GET");
    if (epoch !== window.enamelSessionEpoch || !$("#ci-filters")) return;
    if (!inspect) return download(`test-276-${q.request.control}`, data.data, "edi");
    paper(
      "Test 276",
      `<article class="ex-snapshot"><h2>Claim status request</h2>${request(q.request)}<pre>${esc(data.data)}</pre></article>`,
    );
  }
  action("ci-inspect", (id) => showFile(id, true));
  action("ci-download", (id) => showFile(id, false));
  action("ci-change", (id, target) => {
    const q = inquiry(id),
      send = target === "sent",
      retire = target === "retired";
    const label = send ? "Record 276 handoff" : retire ? "Retire 276" : "Close inquiry";
    dialog(
      label,
      `<div class="wide">${request(q.request)}</div>` +
        note(
          send
            ? "Record today's simulated handoff and add a follow-up to the claim. No data leaves this practice."
            : retire
              ? "Release the unsent request and keep its file history."
              : "Late replies will remain in history only. Update any open follow-up separately in the claim.",
        ) +
        field("note", send ? "Handoff reference" : "Reason", "text", "", "required maxlength=200") +
        (send
          ? field(
              "follow_up",
              "Review on",
              "date",
              q.request.follow_up >= localDate() ? q.request.follow_up : dayOffset(localDate(), 7),
              `required min="${localDate()}"`,
            )
          : "") +
        confirm("I checked the request and patient."),
      async (d) => {
        await api(path(q) + "/status", {
          patient_id: q.patient_id,
          revision: q.revision,
          target,
          note: d.note,
          confirm: !!d.confirm,
          ...(send ? { follow_up: d.follow_up } : {}),
        });
        focus(q.claim_id);
      },
      send ? "Save 276 handoff" : retire ? "Retire file" : "Save closure",
      true,
    );
  });
  // Keep response contents inside the open dialog and invalidate reviews on edit.
  function review({ title, markup, preview, assemble, save, label }) {
    let ready = null,
      serial = 0;
    const epoch = window.enamelSessionEpoch;
    dialog(
      title,
      `<div id="ci-source" class="wide">${markup}</div><div class="wide"><button type="button" id="ci-preview" class="secondary">${esc(preview)}</button></div><div class="wide" id="ci-output" aria-live="polite"></div>`,
      async (d) => {
        if (!ready || !d.confirm) throw Error("Review the current preview before saving.");
        await save(ready, d);
      },
      label,
      true,
    );
    const form = $("#form"),
      source = $("#ci-source"),
      button = $("#ci-preview"),
      output = $("#ci-output");
    const reset = () => {
      serial++;
      ready = null;
      output.replaceChildren();
      $("#form-error").textContent = "";
    };
    source.addEventListener("input", reset);
    $("#dialog").addEventListener(
      "close",
      () => {
        serial++;
        ready = null;
        source.replaceChildren();
        output.replaceChildren();
      },
      { once: true },
    );
    button.addEventListener("click", async () => {
      reset();
      if (!form.reportValidity()) return;
      const stamp = serial;
      const current = () =>
        stamp === serial &&
        epoch === window.enamelSessionEpoch &&
        output.isConnected &&
        $("#dialog").open;
      button.disabled = true;
      try {
        const d = Object.fromEntries(new FormData(form));
        const file = source.querySelector("input[type=file]");
        if (file) {
          const selected = file.files[0];
          if (!!selected === !!d.content.trim())
            throw Error("Choose a file or paste one transaction.");
          if (selected?.size > 1000000) throw Error("Choose a file up to 1 MB.");
          if (selected) d.content = await selected.text();
        }
        if (!current()) return;
        const { data, html } = await assemble(d);
        if (!current()) return;
        ready = data;
        output.innerHTML = html;
        output.scrollIntoView({ block: "nearest" });
      } catch (err) {
        if (current()) $("#form-error").textContent = err.message;
      } finally {
        button.disabled = false;
      }
    });
  }
  function names(name) {
    const parts = (name || "").trim().split(/\s+/);
    return [parts.shift(), parts.join(" ")];
  }
  action("ci-new", (id) => {
    const c = claim(id),
      p = profile(c),
      pt = patient(c.patient_id),
      cov = c.enrollment_snapshot,
      self = cov.relationship === "self";
    const [given, family] = names(pt.name),
      [sg, sf] = names(cov.subscriber_name);
    const req = requestId();
    review({
      title: "New claim status inquiry",
      preview: "Preview 276",
      label: "Prepare 276",
      markup:
        note(
          `Claim #${c.id} · ${pt.name} · ${c.plan_snapshot.carrier} · ${c.service_date} · ${money(c.total_cents)}. Check the spelling used on the original submission.`,
        ) +
        field(
          "given",
          "Patient given name",
          "text",
          pt.first_name || given,
          "required maxlength=35",
        ) +
        field(
          "family",
          "Patient family name",
          "text",
          pt.last_name || family,
          "required maxlength=60",
        ) +
        (self
          ? ""
          : field(
              "subscriber_given",
              "Subscriber given name",
              "text",
              sg,
              "required maxlength=35",
            ) +
            field(
              "subscriber_family",
              "Subscriber family name",
              "text",
              sf,
              "required maxlength=60",
            )) +
        select(
          "sex",
          "Sex on file",
          [
            ["U", "Unknown"],
            ["F", "Female"],
            ["M", "Male"],
          ],
          "U",
        ) +
        field("payer_control", "Payer claim number if known", "text", "", "maxlength=50") +
        note(
          `Subscriber ${cov.subscriber_name} · Member ${cov.subscriber_id} · Date of birth ${pt.dob || "missing"}. Test mode only.`,
        ),
      assemble: async (details) => {
        const selection = { patient_id: c.patient_id, claim_id: c.id, profile_id: p.id, details };
        const result = await api(apiPath + "/preview", selection);
        const q = result.request;
        return {
          data: { selection, request_id: req, date: q.date, time: q.time, digest: result.digest },
          html:
            `<div class="wide ex-snapshot">${request(q)}<details><summary>Test 276 interchange</summary><pre>${esc(result.data)}</pre></details></div>` +
            confirm("I verified this claim, provider and test payer."),
        };
      },
      save: async (data, d) => {
        await api(apiPath + "/prepare", { ...data, confirm: !!d.confirm });
        focus(c.id);
      },
    });
  });
  action("ci-import", (id) => {
    const q = inquiry(id);
    review({
      title: "Import claim status",
      preview: "Match 277",
      label: "Record status response",
      markup:
        note(
          `${q.request.name} · ${q.request.carrier} · ${q.request.trace}. Use one fictional 005010X212 claim reply. The original file is discarded.`,
        ) +
        `<label class="wide">Status file<input type="file" accept=".277,.edi,.txt"></label>` +
        field("content", "Or paste 277", "textarea", "", "rows=6 maxlength=1000000"),
      assemble: async ({ content }) => {
        const subject = { patient_id: q.patient_id, revision: q.revision, content };
        const { result, digest } = await api(path(q) + "/reply-preview", subject);
        const next = result.historical
          ? ""
          : select(
              "kind",
              "Follow-up category",
              result.choices.map((k) => [
                k,
                k === "note"
                  ? "Keep current issue"
                  : k === "denial"
                    ? "Record denial"
                    : k === "more information"
                      ? "Information requested"
                      : "Record rejection",
              ]),
              "note",
            ) +
            field(
              "follow_up",
              "Next review",
              "date",
              result.prior_due >= localDate() ? result.prior_due : localDate(),
              `required min="${localDate()}"`,
            );
        return {
          data: { subject, digest, historical: result.historical },
          html:
            `<div class="wide">${reply(result)}</div>` +
            (result.open_issue ? note("Current issue · " + result.open_issue) : "") +
            next +
            field("note", "Staff review note", "textarea", "", "required rows=2 maxlength=800") +
            confirm("I verified the claim, status and follow-up."),
        };
      },
      save: async ({ subject, digest, historical }, d) => {
        await api(path(q) + "/reply", {
          ...subject,
          digest,
          confirm: !!d.confirm,
          note: d.note,
          ...(historical ? {} : { kind: d.kind, follow_up: d.follow_up }),
        });
        focus(q.claim_id);
      },
    });
  });
})();
