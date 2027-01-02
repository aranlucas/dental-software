"use strict";
(() => {
  const {
    section,
    go,
    role,
    action,
    dialog,
    button: b,
    actions,
    check,
    confirm,
    notice,
    note,
    facts,
    summary,
    select,
    requestId,
    byId: get,
    records: rows,
  } = workspace;
  const title = "Coverage intake";
  const permitted = () => role("admin", "billing");
  const writable = () =>
    permitted() && !state.my_permissions?.blocked?.some((r) => r.key === "insurance");
  const status = { enroll: "Enrolled", link: "Linked", decline: "Declined", pending: "Pending" };
  const levels = { 1: "Primary", 2: "Secondary" };
  const relationships = { self: "Self", spouse: "Spouse", child: "Child", other: "Other" };
  const label = (plan) =>
    plan
      ? `${plan.carrier} · ${plan.name || plan.plan_name} · #${plan.id}${plan.group ? " · Group " + plan.group : ""}${plan.retired ? " · Closed to enrollment" : ""}`
      : "Unavailable plan";
  const span = (r) =>
    `${r.effective_date || "Start not reported"}${r.end_date ? " through " + r.end_date : ""}`;
  const masked = (value) => (value.length > 4 ? "••••" + value.slice(-4) : "••••");
  const showDate = (iso) => new Date(iso).toLocaleString();
  let filter = "pending",
    search = "",
    page = 0,
    serial = 0;
  const limit = 24;
  function data() {
    const decisions = new Map(rows("coverage_reviews").map((r) => [r.submission_id, r]));
    const patients = new Map(rows("patients").map((p) => [p.id, p]));
    return rows("coverage_submissions")
      .map((ticket) => {
        const outcome = decisions.get(ticket.id);
        return {
          ticket,
          outcome,
          person: patients.get(ticket.patient_id),
          decision: outcome?.decision || "pending",
        };
      })
      .reverse();
  }
  function matches(item) {
    const { ticket: s, person: p, decision } = item;
    if (filter === "current" && s.patient_id !== patientId) return false;
    if (!["all", "current"].includes(filter) && decision !== filter) return false;
    const v = s.values;
    return (
      !search ||
      [
        s.id,
        p?.name,
        s.identity.name,
        v.carrier,
        v.group_number,
        v.plan_name,
        v.subscriber_name,
        v.subscriber_id,
        v.employer,
      ].some((x) =>
        String(x || "")
          .toLowerCase()
          .includes(search.trim().toLowerCase()),
      )
    );
  }
  function queue() {
    const results = data().filter(matches);
    page = Math.min(Math.max(page, 0), Math.max(0, Math.ceil(results.length / limit) - 1));
    const range = results.slice(page * limit, (page + 1) * limit);
    const controls =
      results.length > limit
        ? `<div class="actions">${page ? b("Previous", "coverage-page:-1") : ""}<span>${page * limit + 1}–${page * limit + range.length} of ${results.length}</span>${(page + 1) * limit < results.length ? b("Next", "coverage-page:1") : ""}</div>`
        : "";
    const records = table(
      ["Received", "Patient", "Plan reported", "Subscriber", "Card", "Status", ""],
      range.map(({ ticket: s, person: p, decision, outcome }) => {
        const v = s.values;
        const buttons = outcome
          ? actions(
              b("Review history", "coverage-history:" + s.id),
              outcome.enrollment_id ? b("Check eligibility", "coverage-eligibility:" + s.id) : "",
              outcome.enrollment_id && s.front && writable()
                ? b("Insurance cards", "ic-go:" + s.patient_id)
                : "",
            )
          : actions(
              b("Review plan", "coverage-review:" + s.id, ""),
              s.front && role("admin") ? b("Review files", "upload-patient:" + s.patient_id) : "",
              s.front && writable() ? b("Insurance cards", "ic-go:" + s.patient_id) : "",
            );
        return row([
          `${esc(showDate(s.created_at))}<small>Request #${s.id}</small>`,
          `${esc(p?.name || s.identity.name)}<small>Chart #${s.patient_id} · ${esc(p?.dob || "No birth date")}</small>`,
          `${esc(v.carrier)}<small>${levels[s.priority]} · ${esc(v.group_number || "No group number")}</small>`,
          `${esc(v.subscriber_name)}<small>${esc(masked(v.subscriber_id))} · ${relationships[v.relationship]}</small>`,
          s.back ? "Both sides" : s.front ? "Attached" : "None",
          `<span class="badge ${decision === "pending" ? "warm" : decision === "decline" ? "gray" : ""}">${esc(status[decision])}</span>`,
          buttons,
        ]);
      }),
    );
    return panel(
      "Insurance submissions",
      results.length ? records : notice("No submissions match these filters."),
      controls,
    );
  }
  function draw() {
    const all = data();
    return `<section id="coverage-intake">${toolbar(title, "Review dental plans submitted on personal patient passes.", actions(role("admin") && current() ? b("Request insurance", "insurance-pass", "") : "", b("Payer directory", "coverage-directory"), b("Refresh", "refresh")))}
    ${summary([
      ["Awaiting review", all.filter((x) => !x.outcome).length, "Submitted plans"],
      [
        "With files",
        all.filter((x) => x.ticket.front && !x.outcome).length,
        "Pending with attached cards",
      ],
      ["Coverage added", all.filter((x) => x.decision === "enroll").length, "New enrollments"],
      ["Already on file", all.filter((x) => x.decision === "link").length, "Linked after review"],
    ])}
    <div class="coverage-filter"><label>Search submissions<input id="coverage-query" type="search" autocomplete="off" placeholder="Patient, carrier, subscriber, ID or group" value="${esc(search)}"></label>${select("coverage_status", "Review status", [...Object.entries(status), ["all", "All submissions"], ["current", "Selected patient · all statuses"]], filter, 'id="coverage-status"')}</div>
    ${!writable() ? notice("Your group can inspect submissions. An authorized insurance reviewer must sign changes.") : ""}
    ${role("admin") && current() ? `<p class="muted">Request insurance for <b>${esc(current().name)}</b> · patient #${patientId}. Select file uploads on the pass to accept card images.</p>` : ""}
    <div id="coverage-results">${queue()}</div></section>`;
  }
  function refresh() {
    const area = $("#coverage-results");
    if (area) {
      area.innerHTML = queue();
    }
  }
  document.addEventListener("input", (event) => {
    if (event.target.id !== "coverage-query") return;
    search = event.target.value;
    page = 0;
    refresh();
  });
  document.addEventListener("change", (event) => {
    if (event.target.id !== "coverage-status") return;
    filter = event.target.value;
    page = 0;
    refresh();
  });
  action("coverage-page", (n) => {
    page += Number(n);
    refresh();
  });
  action("coverage-directory", () => go("Manage", "Payer directory"));
  action("coverage-eligibility", (id) => {
    const s = get("coverage_submissions", id);
    if (s) window.enamelVisitInsurance(s.patient_id, localDate());
  });
  const cardStatus = (cards) =>
    cards.length
      ? cards
          .map(
            (c) =>
              `${c.side === "front" ? "Front or complete card" : "Back"} · ${c.status === "filed" ? "Filed as document #" + c.document_id : c.status === "pending" ? "Awaiting file review" : "Declined in file review"}`,
          )
          .join(" · ")
      : "No files submitted";
  function details(s, cards) {
    const v = s.values;
    return `<div class="wide coverage-preview"><h3>${levels[s.priority]} plan · ${esc(s.identity.name)} · #${s.patient_id}</h3>${facts({ "Birth date": s.identity.dob || "Unknown", Reported: showDate(s.created_at), Carrier: v.carrier, Plan: v.plan_name || "Unspecified", Group: v.group_number || "Unspecified", Employer: v.employer, "Subscriber name": v.subscriber_name, "Subscriber ID": v.subscriber_id, "Subscriber birth date": v.subscriber_dob, Relationship: relationships[v.relationship], "Reported dates": span(v), "Signed by": `${s.signer.name} · ${s.signer.relationship || s.signer.role}`, "Card files": cardStatus(cards) })}</div>`;
  }
  function record(r) {
    const x = r.coverage;
    return `<div class="wide coverage-preview"><h3>${esc(r.created_at ? status[r.decision] : "Review before signing")}${r.enrollment_id ? " · Enrollment #" + r.enrollment_id : ""}</h3>${facts({ Patient: `${r.patient.name} · #${r.patient_id}`, Priority: levels[r.priority], Relationship: relationships[x?.relationship], Reviewer: r.recorded_by?.name, Reviewed: r.created_at ? showDate(r.created_at) : "", Plan: r.plan ? label(r.plan) : "", Subscriber: x?.subscriber_name, "Member ID": x?.subscriber_id, Dates: x ? span(x) : "", Reason: r.reason })}${r.warnings.map(notice).join("")}</div>`;
  }
  action("coverage-history", (id) => {
    const item = data().find((x) => x.ticket.id === +id);
    if (!item?.outcome) return;
    const r = item.outcome;
    dialog(
      "Signed coverage review",
      details(item.ticket, r.cards) + record(r),
      () => ({ skipReload: true }),
      "Done",
      true,
    );
  });
  function options(d) {
    const s = d.ticket,
      css = "coverage-preview";
    const exact = d.plans.filter((p) => p.exact);
    const suggestions =
      exact.length === 1
        ? `One carrier and group match · ${label(exact[0])}`
        : exact.length
          ? `${exact.length} plans share this carrier and group. Select the correct plan after checking the details.`
          : "No unique carrier and group match. Check the payer directory.";
    const people = d.subscribers
      .map((p) => `${p.name} · #${p.id}${p.dob ? " · " + p.dob : ""}`)
      .join(", ");
    const subscriber = !people
      ? "No matching subscriber on an active chart in this household."
      : s.values.relationship === "self"
        ? "Patient is the reported subscriber."
        : "Possible subscriber in this household · " + people;
    const current = d.existing.map((x) => [
      x.id,
      `${label(d.plans.find((p) => p.id === x.plan_id))} · Priority ${x.priority} · ${x.subscriber_name} · ${masked(x.subscriber_id)} · ${span(x)}`,
    ]);
    const choices = [
      ["", "Choose decision"],
      ["enroll", "Add a new enrollment"],
      ...(current.length ? [["link", "Link matching coverage"]] : []),
      ["decline", "Decline this submission"],
    ];
    const hold = d.identity_changed
      ? "The patient identity or household changed. Decline and request current information."
      : d.patient.status !== "active"
        ? "Activate this chart and request current details before enrolling."
        : d.cards.some((c) => c.status === "pending")
          ? "An administrator or clinician must review the card in File intake first."
          : "";
    return (
      details(s, d.cards) +
      (d.release
        ? note(
            d.release.status === "active"
              ? "Billing access to the released card ends when this review is signed."
              : "No active billing release for this card. An administrator can review access under Insurance cards.",
          )
        : "") +
      `<div class="wide ${css}"><h3>Office records</h3>${notice(suggestions)}${notice(subscriber)}${hold ? notice(hold) : ""}${current.length ? `<details><summary>Existing enrollments · ${current.length}</summary>${current.map(([id, desc]) => `<p>#${id} · ${esc(desc)}</p>`).join("")}</details>` : "<p>No enrollment on this chart.</p>"}</div>` +
      `<div class="wide" id="coverage-draft">
        ${select("decision", "Coverage decision", hold ? [choices[0], choices.at(-1)] : choices, "", "required")}
        <div id="coverage-existing">${select("enrollment_id", "Existing enrollment", [["", "Choose coverage"], ...current])}</div>
        <div id="coverage-new">
          ${field("query", "Filter available plans", "search", "", "autocomplete=off")}
          ${select("plan_id", "Office dental plan", [], null)}
          <div class="coverage-period">${field("effective_date", "First day covered", "date", s.values.effective_date, "required")}${field("end_date", "Last day covered", "date", s.values.end_date)}</div>
        </div>
        <label>Review reason<textarea name="reason" maxlength="500" required rows="2"></textarea></label>
        <div class="actions">${b("Preview decision", "coverage-preview")}</div>
      </div><div id="coverage-preview-result" class="wide" role="status"></div>`
    );
  }
  let stage = null;
  async function open(id) {
    const s = get("coverage_submissions", id);
    if (!permitted() || !s) return;
    const epoch = window.enamelSessionEpoch;
    if (s.patient_id !== patientId || !$("#coverage-intake")) go("Schedule", title, s.patient_id);
    const key = ++serial;
    const d = await api("coverage-intake/open", { patient_id: s.patient_id, submission_id: +id });
    if (
      key !== serial ||
      epoch !== window.enamelSessionEpoch ||
      s.patient_id !== patientId ||
      !$("#coverage-intake") ||
      $("#dialog").open
    )
      return;
    const request = requestId();
    if (!writable()) {
      dialog(
        "Reported coverage",
        details(d.ticket, d.cards) + note("Your permission group cannot change insurance."),
        () => ({ skipReload: true }),
        "Done",
        true,
      );
      return;
    }
    let reviewed = null,
      version = 0;
    dialog(
      "Review dental coverage",
      options(d),
      (data) => {
        if (!reviewed || !data.confirm)
          throw Error("Preview this decision and check the details before signing.");
        return api("coverage-intake/save", {
          draft: reviewed.draft,
          stamp: reviewed.output.stamp,
          request_id: request,
          confirm: true,
          accept_warnings: !!data.accept_warnings,
        });
      },
      "Sign coverage review",
      true,
    );
    const root = $("#coverage-draft"),
      fields = $("#form").elements,
      output = $("#coverage-preview-result");
    const selected = fields.namedItem("decision");
    const plans = d.plans.filter((p) => !p.retired);
    const exact = plans.filter((p) => p.exact);
    const plan = fields.namedItem("plan_id");
    function planOptions(id) {
      const query = fields.namedItem("query").value.trim().toLowerCase();
      const found = plans.filter(
        (p) =>
          !query ||
          [label(p), p.group_name, p.payer, p.network].some((s) =>
            String(s || "")
              .toLowerCase()
              .includes(query),
          ),
      );
      const matches = found.slice(0, 150);
      const preferred = found.find((p) => p.id === Number(id));
      if (preferred && !matches.includes(preferred)) matches.unshift(preferred);
      plan.replaceChildren(
        new Option(
          matches.length
            ? found.length > 150
              ? "First 150 · refine your search"
              : "Choose a dental plan"
            : "No matching plans",
          "",
        ),
        ...matches.map((p) => new Option((p.exact ? "Matched · " : "") + label(p), String(p.id))),
      );
      plan.value = preferred ? String(id) : "";
    }
    function show(id, visible) {
      const block = $(id);
      block.hidden = !visible;
      for (const input of block.querySelectorAll("select,input,textarea"))
        input.disabled = !visible;
    }
    function invalidate() {
      version++;
      reviewed = null;
      output.replaceChildren();
      $("#form-error").textContent = "";
    }
    function update() {
      const mode = selected.value;
      show("#coverage-new", mode === "enroll");
      show("#coverage-existing", mode === "link");
    }
    planOptions(exact.length === 1 ? exact[0].id : null);
    root.addEventListener("input", (event) => {
      invalidate();
      if (event.target.name === "query") planOptions(plan.value);
    });
    root.addEventListener("change", () => {
      invalidate();
      update();
    });
    update();
    const current = () =>
      epoch === window.enamelSessionEpoch &&
      patientId === s.patient_id &&
      root.isConnected &&
      $("#dialog").open &&
      key === serial;
    stage = async () => {
      if (!current()) return;
      invalidate();
      const marker = version;
      const data = Object.fromEntries(new FormData($("#form")));
      const draft = {
        patient_id: s.patient_id,
        submission_id: s.id,
        stamp: d.stamp,
        decision: data.decision,
        reason: data.reason,
      };
      if (!draft.decision || !draft.reason.trim())
        throw Error("Choose a decision and enter a reason for this review.");
      if (data.decision !== "decline") {
        const link = data.decision === "link";
        const existing = link ? d.existing.find((x) => x.id === Number(data.enrollment_id)) : null;
        const x = d.plans.find((p) => p.id === (link ? existing?.plan_id : Number(data.plan_id)));
        if (!x) throw Error("Choose a dental plan or an existing dental enrollment.");
        draft.plan_id = x.id;
        draft.plan_stamp = x.stamp;
        if (link) draft.enrollment_id = existing.id;
        else {
          draft.effective_date = data.effective_date;
          draft.end_date = data.end_date;
        }
      }
      try {
        const result = await api("coverage-intake/preview", draft);
        if (!current() || marker !== version) return;
        reviewed = { draft, output: result };
        const msg = {
          enroll: "One new enrollment will be created.",
          link: "The submission will link to the existing enrollment.",
          decline: "The office will retain this submission and decline it.",
        }[result.decision];
        output.innerHTML =
          notice(msg + " Eligibility and benefits are checked separately.") +
          record(result) +
          (result.warnings.length
            ? check("accept_warnings", "I verified the exceptions listed above.", "required")
            : "") +
          confirm("I checked this patient, subscriber and plan decision.");
        output.scrollIntoView({ block: "nearest" });
      } catch (e) {
        if (current() && marker === version) throw e;
      }
    };
    $("#dialog").addEventListener(
      "close",
      () => {
        if (key === serial) {
          stage = null;
          serial++;
        }
      },
      { once: true },
    );
  }
  action("coverage-review", open);
  action("coverage-preview", () => stage?.());
  window.addEventListener("enamel-logout", () => {
    serial++;
    stage = null;
    search = "";
    filter = "pending";
    page = 0;
  });
  window.enamelWorkday?.source(
    "coverage_intake",
    "Coverage intake",
    "Finance",
    () =>
      data()
        .filter((x) => !x.outcome)
        .map(({ ticket: s }) => {
          const created = new Date(s.created_at);
          const due = new Date(created.getTime() - created.getTimezoneOffset() * 60000)
            .toISOString()
            .slice(0, 10);
          return {
            id: s.id,
            pid: s.patient_id,
            due,
            label: `Review ${levels[s.priority].toLowerCase()} dental plan`,
            detail: `${s.values.carrier} · ${s.front ? "Card file attached" : "No files attached"}`,
            action: "coverage-review:" + s.id,
            open: "Review plan",
          };
        }),
    permitted,
  );
  section("Schedule", "Appointments", title, draw, permitted);
})();
