"use strict";
(() => {
  const {
    role,
    section,
    action,
    button: b,
    confirm,
    dialog,
    download,
    paper,
    summary,
    remote,
    records: rows,
    byId: get,
    go,
    select,
    notice,
    facts,
    actions,
    note,
    events,
    requestId,
  } = workspace;
  const write = () => role("admin", "billing", "receptionist");
  const allowed = () => write() || role("read_only");
  const inquiry = "eligibility_inquiries",
    reply = "eligibility_replies";
  const names = {
    1: "Active coverage",
    6: "Inactive",
    A: "Coinsurance",
    B: "Copay",
    C: "Deductible",
    F: "Limit",
    G: "Out of pocket",
    I: "Exclusion",
    L: "Primary provider",
  };
  const periods = {
    23: "Calendar year",
    27: "Visit",
    29: "Remaining",
    32: "Lifetime",
    33: "Lifetime remaining",
  };
  let mode = "visits",
    from = "",
    to = "",
    historyFilter = "",
    work = [];
  window.addEventListener("enamel-logout", () => {
    mode = "visits";
    from = "";
    to = "";
    historyFilter = "";
    work = [];
  });
  const chosen = (id) => get(inquiry, id);
  const response = (q) => get(reply, q.response_id);
  const route = (q, op) => `eligibility/${q.id}/${op}`;
  const closed = (q) => ["reviewed", "retired"].includes(q.status);
  const personTitle = (q) =>
    `<b>${esc(q.name)}</b><p>${esc(q.carrier || "")} ${esc(q.plan_name || "")}</p><small>${esc(q.member || "")}</small>`;
  function controls(q) {
    const can = write() && !closed(q);
    return actions(
      b("Details", `elig-read:${q.id}`),
      window.enamelPayerBenefits?.button(q) || "",
      b("Download 270", `elig-file:${q.id}`),
      can && q.status === "prepared" ? b("Import 271", `elig-import:${q.id}`, "") : "",
      can && q.status === "review" ? b("Review response", `elig-review:${q.id}`, "") : "",
      can ? b("Retire", `elig-retire:${q.id}`) : "",
    );
  }
  window.enamelVisitInsurance = (pid, when) => {
    from = when;
    to = when;
    mode = "member";
    go("Schedule", "Eligibility", pid);
  };
  function draw() {
    from = from || day || localDate();
    to = to || dayOffset(from, 6);
    work = [];
    const history = mode === "history";
    const filters = history
      ? select(
          "elig_history",
          "Show",
          [
            ["", "All inquiries"],
            ["prepared", "Awaiting response"],
            ["review", "Needs review"],
            ["reviewed", "Reviewed"],
            ["retired", "Retired"],
          ],
          historyFilter,
        )
      : field("elig_date_from", mode === "visits" ? "From" : "Service date", "date", from) +
        (mode === "visits" ? field("elig_date_to", "Through", "date", to) : "") +
        b("Apply", "elig-dates");
    const toggles = actions(
      ...[
        ["visits", "By appointment"],
        ["member", "Selected patient"],
        ["history", "Inquiry history"],
      ].map(([key, label]) =>
        b(label, `elig-mode:${key}`, "secondary", `aria-pressed="${mode === key}"`),
      ),
    );
    const params = new URLSearchParams({ date_from: from, date_to: mode === "visits" ? to : from });
    if (mode === "member") params.set("patient_id", patientId);
    const content = history
      ? ledger()
      : mode === "member" && !current()
        ? notice("Choose a patient.")
        : remote("eligibility/queue?" + params, queue);
    return `<div class="elig-page">${toolbar("Dental eligibility", "Compare fictional coverage on each date of service. Preparing a 270 creates a local test file.", actions(b("Manual verification", "elig-manual"), b("Refresh", "refresh")))}
     <div class="elig-nav">${toggles}<div>${filters}</div></div>${content}
     ${notice("No eligibility request is sent. A reviewed response applies only to its service date. Benefit information is an estimate and does not guarantee payment.")}</div>`;
  }
  function ledger() {
    const history = rows(inquiry)
      .filter((x) => !historyFilter || historyFilter === x.status)
      .slice()
      .reverse();
    return panel(
      "Inquiries and replies",
      history.length
        ? table(
            ["Patient", "Service date", "Trace", "Status", "Actions"],
            history.map((q) =>
              row([
                personTitle(q),
                esc(q.service_date),
                esc(q.trace),
                badge(q.status) +
                  `<p>${esc(q.status === "reviewed" ? q.events.at(-1).note.replaceAll("_", " ") : response(q)?.indication || "")}</p>`,
                controls(q),
              ]),
            ),
          )
        : `<div class="body">${notice("No inquiries for this filter.")}</div>`,
    );
  }
  function queue(data) {
    work = data;
    const totals = summary([
      ["Checks", data.length, "Members and service dates"],
      ["Verified", data.filter((v) => v.status === "verified").length, "For the requested date"],
      [
        "Awaiting review",
        data.filter((v) => chosen(v.inquiry_id)?.status === "review").length,
        "271 responses",
      ],
      [
        "Missing coverage",
        data.filter((v) => v.status === "missing coverage").length,
        "No active dental plan",
      ],
    ]);
    const body = data.length
      ? table(
          ["Patient and plan", "Service date", "Eligibility", "Next step"],
          data.map((x, i) => {
            const q = chosen(x.inquiry_id),
              profiles = role("admin", "billing") && !x.profile_id && !!x.enrollment_id;
            const next = q
              ? controls(q)
              : actions(
                  write() && x.enrollment_id && !x.issue
                    ? b("Prepare 270", `elig-new:${i}`, "")
                    : "",
                  profiles ? b("Payer profiles", "elig-profiles") : "",
                  window.enamelPayerBenefits?.queue(x) || "",
                  b("Patient", `jump:Patients:${x.patient_id}:Overview`),
                );
            return row([
              personTitle(x),
              `${esc(x.service_date)}<p>${esc(x.times.join(" · "))}</p>`,
              badge(x.status.replaceAll("_", " ")) +
                `<p>${esc(x.issue || (x.stale ? "Details changed. Retire the previous inquiry." : q?.status === "prepared" ? "Awaiting 271" : q?.status === "review" ? "Response ready" : ""))}</p>`,
              next,
            ]);
          }),
        )
      : `<div class="body">${notice("No visits in this range. Search by selected patient to check a different service date.")}</div>`;
    return totals + panel(mode === "member" ? "Patient coverage" : "Appointment checks", body);
  }
  section("Schedule", "Appointments", "Eligibility", draw, allowed);
  action("elig-mode", (key) => {
    mode = key;
    render();
  });
  action("elig-dates", () => {
    const a = $(".elig-page [name=elig_date_from]").value,
      b = $(".elig-page [name=elig_date_to]")?.value;
    if (!a || (mode === "visits" && !b)) throw Error("Complete the date selection.");
    from = a;
    to = b || dayOffset(a, 6);
    render();
  });
  document.addEventListener("change", (e) => {
    if (e.target.name === "elig_history") {
      historyFilter = e.target.value;
      render();
    }
  });
  action("elig-manual", () => {
    go("Schedule", "Appointments");
    return act("verification-open");
  });
  action("elig-profiles", () => {
    go("Claims", "Claim files");
    document.querySelector('[data-work="ex-tab:Payer profiles"]')?.click();
  });
  action("elig-new", (i) => {
    const {
      patient_id,
      enrollment_id,
      service_date,
      profile_id,
      snapshot_digest,
      last_review_id,
      ...x
    } = work[Number(i)];
    const parts = x.name.split(/\s+/),
      given = parts.shift(),
      family = parts.join(" "),
      request_id = requestId();
    dialog(
      "Prepare eligibility inquiry",
      note(
        `${x.name} · ${x.dob} · ${x.carrier} · ${x.plan_name} · ${service_date}. Member ${x.member} · ${x.subscriber} (${x.relationship}).`,
      ) +
        field("given", "Patient first name", "text", given, "required maxlength=35") +
        field("family", "Patient last name", "text", family, "required maxlength=60") +
        note(
          "Check the patient name spelling used by the test payer. These fields only apply to this request.",
        ) +
        confirm("I verified the fictional patient, payer and service date."),
      async (d) => {
        await api("eligibility/prepare", {
          patient_id,
          enrollment_id,
          service_date,
          profile_id,
          snapshot_digest,
          last_review_id,
          request_id,
          given: d.given.trim(),
          family: d.family.trim(),
          confirm: !!d.confirm,
        });
      },
      "Prepare inquiry",
    );
  });
  action("elig-file", (id) => download(`eligibility-test-${id}`, chosen(id).content, "edi"));
  action("elig-import", (id) => {
    const q = chosen(id),
      epoch = window.enamelSessionEpoch;
    dialog(
      "Import benefit response",
      note(
        `${q.name} · ${q.carrier} · ${q.trace}. Choose one matching 271 transaction. The response will wait for your review.`,
      ) +
        `<label class="wide">Benefit file<input id="elig-file" type="file" accept=".271,.edi,.txt"></label>` +
        field("contents", "Or paste 271", "textarea", "", "rows=5 maxlength=1000000") +
        confirm("I verified the response contains only fictional test data."),
      async (d) => {
        const file = $("#elig-file").files?.[0];
        if (!!file === !!d.contents?.trim()) throw Error("Choose a file or paste a response.");
        if (file && file.size > 1000000) throw Error("Choose a file up to 1 MB.");
        const content = file ? await file.text() : d.contents;
        if (epoch !== window.enamelSessionEpoch)
          throw Error("Your session changed. Reopen the import.");
        await api(route(q, "import"), { content, revision: q.revision, confirm: !!d.confirm });
        historyFilter = "";
      },
      "Import for review",
      true,
    );
  });
  function dates(d) {
    return d
      .map(
        (x) =>
          `<small>${esc(x.kind)} · ${esc(x.from || "…")} ${x.to === x.from ? "" : " – " + esc(x.to || "…")}</small>`,
      )
      .join("");
  }
  function report(q) {
    const r = response(q);
    const meta = facts({
      Patient: `${q.name} · ${q.dob}`,
      Plan: `${q.carrier} · ${q.plan_name}`,
      Member: `${q.member} · ${q.relationship}`,
      "Service date": q.service_date,
      Trace: q.trace,
      "Response control": r?.control,
      "Payer date": r?.received_on,
      "Dental indication": r?.indication,
    });
    if (!r) return meta;
    const detail = r.benefits.length
      ? table(
          ["Benefit", "Service codes", "Amount / rate", "Limit or period", "Network"],
          r.benefits.map((x, i) => {
            const description = Object.hasOwn(names, x.code) ? names[x.code] : `EB ${x.code}`;
            const values = [
              x.amount_cents === null ? "" : money(x.amount_cents),
              x.rate_basis_points === null ? "" : `${x.rate_basis_points / 100}%`,
              x.quantity ? `${x.quantity} ${x.quantity_kind}` : "",
            ].filter(Boolean);
            return row([
              `<b>EB ${i + 1} · ${esc(description)}</b><small>${esc(x.insurance_type || "")} ${esc(x.plan)} ${esc(x.level)}</small>${x.qualified ? "<small>Additional qualifier · manual review</small>" : ""}${x.notes.map((n) => `<p>${esc(n)}</p>`).join("")}`,
              esc(
                x.services
                  .map((code) =>
                    code === "35" ? "35 · Dental" : code === "30" ? "30 · Plan" : code,
                  )
                  .join(", ") || "—",
              ),
              esc(values.join(" · ") || "—"),
              `${esc(periods[x.period] || x.period || "—")}${dates(x.dates)}`,
              `${x.network === "Y" ? "In" : x.network === "N" ? "Out" : esc(x.network || "—")}${x.authorization ? `<small>Auth · ${esc(x.authorization)}</small>` : ""}`,
            ]);
          }),
        )
      : "";
    return (
      meta +
      r.errors
        .map((e) => notice(`Payer error · ${e.reason} · Action ${e.action || "—"}`))
        .join("") +
      dates(r.dates) +
      r.notes.map(notice).join("") +
      detail
    );
  }
  action("elig-read", (id) => {
    const q = chosen(id);
    paper(
      "Eligibility record",
      `<article class="elig-report"><h2>Dental eligibility · ${esc(q.status)}</h2>${report(q)}${events(q)}<details><summary>Test request</summary><pre>${esc(q.content)}</pre></details></article>`,
      b("Export review", `elig-export:${id}`),
    );
  });
  action("elig-export", (id) => {
    const q = chosen(id);
    return download(`test-eligibility-${id}`, { inquiry: q, reply: response(q) });
  });
  action("elig-review", (id) => {
    const q = chosen(id),
      r = response(q);
    const choices = [["", "Choose a result"]];
    if (r.indication === "active") choices.push(["verified", "Verified for this date"]);
    if (r.indication === "inactive") choices.push(["not_eligible", "Not eligible on this date"]);
    choices.push(["needs_follow_up", "Needs follow-up"]);
    dialog(
      "Review dental eligibility",
      `<div class="wide elig-report" tabindex="0" autofocus aria-label="Payer response">${report(q)}</div>` +
        note(
          r.indication === "review"
            ? "The file does not establish a single dental status for this date. Record follow-up and contact the test payer separately."
            : "Check the dates, network, code 35 and all limitations. Only this date is affected. This review cannot update shared plan benefits.",
        ) +
        select("status", "Review result", choices, "", "required") +
        field("note", "Verification note", "textarea", "", "required maxlength=3000") +
        confirm("I reviewed the member, service date and benefit details."),
      async (d) =>
        api(route(q, "review"), {
          response_id: r.id,
          revision: q.revision,
          status: d.status,
          note: d.note,
          confirm: !!d.confirm,
        }),
      "Record review",
      true,
    );
    $("#fields").scrollTop = 0;
  });
  action("elig-retire", (id) => {
    const q = chosen(id);
    dialog(
      "Retire eligibility inquiry",
      note(`${q.name} · ${q.trace}. The inquiry and any response will remain in history.`) +
        field("note", "Reason for retirement", "textarea", "", "required maxlength=600"),
      async (d) => api(route(q, "retire"), { revision: q.revision, note: d.note }),
      "Retire inquiry",
    );
  });
})();
