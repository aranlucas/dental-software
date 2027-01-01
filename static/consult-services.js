"use strict";
(() => {
  const {
    button: b,
    role,
    byId: get,
    records: rows,
    section,
    action,
    select,
    notice,
    note,
    actions,
    paper,
    download,
    summary,
  } = workspace;
  const title = "Referred services",
    canWrite = () => role("admin", "clinician");
  const by = (id) => get("referral_reviews", id);
  const current = () => window.enamelConsults.currentReferral();
  const labels = {
    completed: "Completed",
    declined: "Declined",
    withdrawn: "Withdrawn",
    pending: "Outstanding",
  };
  function items(refs) {
    const reviews = new Map(rows("referral_reviews").map((i) => [i.id, i]));
    return refs.flatMap((r) =>
      (r.followup?.services || []).map((s) => {
        const request = reviews.get(s.service_id),
          outcome = reviews.get(s.result_id),
          order = request.detail,
          result = outcome?.detail;
        return {
          r,
          s,
          order,
          request,
          result,
          outcome,
          state: result?.result || "pending",
          late: !result && order.target_date < localDate(),
        };
      }),
    );
  }
  const area = (d) => [d.tooth && `#${d.tooth}`, d.surfaces].filter(Boolean).join(" ");
  const str = (d) => [d.code, d.description, area(d)].filter(Boolean).join(" · ");
  const line = (a, b) => `<b>${esc(a)}</b><small>${esc(b)}</small>`;
  function evidence(x) {
    if (!x.result) return x.late ? `<span class="consult-alert">Past target</span>` : "";
    const d = x.result;
    return `<div>${d.performed_on ? line(d.provider, d.performed_on) : ""}${d.procedure_id ? `Procedure #${d.procedure_id}` : esc(d.source || "")}${d.report_id ? ` · Report #${d.report_id}` : ""}</div>`;
  }
  function card(r) {
    const enabled = canWrite() && !window.enamelConsults.ended(r),
      services = items([r]);
    return panel(
      `Requested services · ${services.length}`,
      services.length
        ? table(
            ["Request", "Dates", "Outcome", "Source", "Action"],
            services.map((x) =>
              row([
                line(str(x.order), `Request #${x.request.id}`),
                line(x.order.requested_on, "Target " + x.order.target_date),
                line(labels[x.state], x.outcome?.recorded_by?.name || ""),
                evidence(x) || "—",
                !enabled
                  ? "—"
                  : x.result
                    ? b("Reopen service", `consult-service:reopen:${x.request.id}`)
                    : b("Record outcome", `consult-service:result:${x.request.id}`),
              ]),
            ),
          )
        : notice("Request care and record its outcome separately from treatment and billing."),
      enabled ? b("Request service", "consult-service:new") : "",
    );
  }
  const columns = [
    "Patient",
    "Chart",
    "Direction",
    "Referral",
    "Contact",
    "Specialty",
    "Owner",
    "Request",
    "Code",
    "Description",
    "Tooth",
    "Surfaces",
    "Requested",
    "Target",
    "Result",
    "Performed",
    "Provider",
    "Procedure",
    "Report",
  ];
  function values(x) {
    const { r, order: o, result: d } = x;
    return [
      patient(r.patient_id)?.name || "",
      r.patient_id,
      r.direction,
      r.id,
      r.contact,
      r.specialty,
      r.followup.owner?.name || "",
      x.request.id,
      o.code,
      o.description,
      o.tooth,
      o.surfaces,
      o.requested_on,
      o.target_date,
      labels[x.state],
      d?.performed_on || "",
      d?.provider || "",
      d?.procedure_id || "",
      d?.report_id || "",
    ];
  }
  const defaults = () => ({
    q: "",
    status: "pending",
    direction: "",
    from: "",
    through: "",
    owner: "",
  });
  let filters = defaults(),
    page = 0;
  function filtered() {
    const f = filters;
    return items(rows("referrals"))
      .filter(
        (x) =>
          (!f.status || f.status === x.state || (f.status === "late" && x.late)) &&
          (!f.direction || f.direction === x.r.direction) &&
          (!f.owner || +f.owner === x.r.followup.owner?.id) &&
          (!f.from || x.order.requested_on >= f.from) &&
          (!f.through || x.order.requested_on <= f.through) &&
          (!f.q ||
            [
              patient(x.r.patient_id)?.name,
              str(x.order),
              x.r.contact,
              x.r.specialty,
              x.result?.provider,
            ]
              .join(" ")
              .toLowerCase()
              .includes(f.q.toLowerCase())),
      )
      .sort(
        (a, b) =>
          a.order.target_date.localeCompare(b.order.target_date) || a.request.id - b.request.id,
      );
  }
  function grid(items, print = false) {
    if (!items.length) return notice("No service requests match.");
    return table(
      ["Patient", "Referral", "Requested care", "Dates", "Outcome", ...(print ? [] : ["Action"])],
      items.map((x) =>
        row([
          line(patient(x.r.patient_id)?.name || "", `#${x.r.patient_id}`),
          line(x.r.contact, `${x.r.direction} · #${x.r.id}`),
          esc(str(x.order)),
          line(x.order.requested_on, "Target " + x.order.target_date),
          "<b>" + esc(labels[x.state]) + "</b>" + evidence(x),
          ...(print ? [] : [b("Review", `consult-open:${x.r.id}`)]),
        ]),
      ),
    );
  }
  function draw() {
    const items = filtered(),
      f = filters,
      n = 30;
    page = Math.min(page, Math.max(0, Math.ceil(items.length / n) - 1));
    const owners = new Map(
      rows("referrals").flatMap((r) =>
        r.followup?.owner ? [[r.followup.owner.id, r.followup.owner.name]] : [],
      ),
    );
    return `<div class="consults">${toolbar(title, "Requests by date, service and clinical owner.", actions(b("Refresh", "refresh"), b("Export services", "consult-service-export"), b("Print services", "consult-service-print")))}
  ${summary([
    ["Requests", items.length, "Selected services"],
    ["Outstanding", items.filter((x) => !x.result).length, "Unresolved requests"],
    ["Past target", items.filter((x) => x.late).length, "Open requests"],
    ["Completed", items.filter((x) => x.state === "completed").length, "Local or reported care"],
  ])}
  <div class="rcm-filters" id="service-options">${select("status", "Outcome", [["", "All outcomes"], ["late", "Past target"], ...Object.entries(labels)], f.status)}${select("direction", "Direction", [["", "Both directions"], "incoming", "outgoing"], f.direction)}${select("owner", "Clinical owner", [["", "All owners"], ...owners], f.owner)}
  ${field("from", "Requested from", "date", f.from)}${field("through", "Requested through", "date", f.through)}${field("q", "Patient, practice or code", "search", f.q)}${actions(b("Apply filters", "consult-service-filter"), b("Reset", "consult-service-reset"))}</div>
  ${panel("Requests · " + items.length, grid(items.slice(page * n, (page + 1) * n)), actions(page ? b("Previous", "consult-service-page:-1") : "", items.length > (page + 1) * n ? b("Next", "consult-service-page:1") : ""))}</div>`;
  }
  section("Inbox", "Team tasks", title, draw, () => canWrite() || role("read_only"));
  action("consult-service-filter", () => {
    const next = defaults();
    for (const k in next) {
      const e = $(`#service-options [name=${k}]`);
      if (!e.reportValidity()) return;
      next[k] = e.value.trim();
    }
    if (next.from && next.through && next.from > next.through)
      throw Error("Choose a valid request date range.");
    filters = next;
    page = 0;
    render();
  });
  function clear() {
    filters = defaults();
    page = 0;
  }
  window.addEventListener("enamel-logout", clear);
  action("consult-service-reset", () => {
    clear();
    render();
  });
  action("consult-service-page", (n) => {
    page += +n;
    render();
  });
  action("consult-service-print", () =>
    paper(
      title,
      `<article class="consults"><h1>${title}</h1><p>Staff copy · ${esc(localDate())} · ${filtered().length} requests</p>${grid(filtered(), true)}</article>`,
    ),
  );
  action("consult-service-export", () =>
    download("referred-services", [columns, ...filtered().map(values)], "csv"),
  );
  function request(r) {
    const catalog = [
      ...new Map(rows("procedure_catalog_versions").map((v) => [v.code, v])).values(),
    ]
      .filter((v) => v.active)
      .sort((a, b) => a.code.localeCompare(b.code));
    const record = window.enamelConsults.record;
    record(
      r,
      "request_service",
      `<div class="wide">${select("catalog", "Procedure directory", [["", "Enter a service"], ...catalog.map((v) => [v.id, `${v.code} · ${v.description}`])])}</div>` +
        field("code", "Service code", "text", "", "maxlength=24") +
        field("description", "Service description", "text", "", "required maxlength=300") +
        field("tooth", "Tooth", "text", r.tooth) +
        field("surfaces", "Surfaces") +
        field(
          "requested_on",
          "Requested on",
          "date",
          localDate(),
          `required max="${localDate()}"`,
        ) +
        field(
          "target_date",
          "Target date",
          "date",
          r.due_date >= localDate() ? r.due_date : dayOffset(localDate(), 14),
          "required",
        ) +
        note("Creates a referral request only. No planned or billable treatment will be added."),
      (d) => ({
        code: d.code,
        description: d.description,
        tooth: d.tooth,
        surfaces: d.surfaces,
        requested_on: d.requested_on,
        target_date: d.target_date,
        catalog_version_id: +d.catalog || null,
      }),
      "Request service",
    );
    const form = $("#form").elements;
    form.catalog.onchange = () => {
      const item = catalog.find((x) => x.id === +form.catalog.value);
      for (const k of ["code", "description"]) {
        form[k].readOnly = !!item;
        form[k].value = item?.[k] || "";
      }
    };
  }
  function outcome(x) {
    const r = x.r,
      local = r.direction === "incoming",
      service_id = x.request.id;
    const choices = (r.followup.reports || [])
      .filter((s) => s.review_id && !s.withdrawal_id)
      .map((s) => by(s.report_id))
      .filter(Boolean);
    const procedures = related("procedures").filter((p) => p.status === "completed");
    const fields = local
      ? `<div class="wide">${select("procedure_id", "Completed procedure", [["", "Choose completed care"], ...procedures.map((p) => [p.id, `#${p.id} · ${str(p)} · ${p.provider}`])], "", "required")}</div>` +
        note(
          "The procedure must match the requested date range, code and tooth or surfaces. Linking it leaves the original and all charges intact.",
        )
      : field("provider", "Performing provider", "text", r.contact, "required") +
        field(
          "performed_on",
          "Performed on",
          "date",
          localDate(),
          `min="${x.order.requested_on}" max="${localDate()}" required`,
        ) +
        `<div class="wide">${select("report_id", "Reviewed source report", [["", "Other documented source"], ...choices.map((q) => [q.id, `Report #${q.id} · ${q.detail.author} · ${q.detail.report_date}`])])}</div>` +
        field("source", "Source of completion", "textarea", "", "required") +
        note(
          "Record outside completion here for follow-up. Use Prior care separately for charting.",
        );
    window.enamelConsults.record(
      r,
      "service_result",
      note(`Request #${service_id} · ${str(x.order)}`) +
        select(
          "result",
          "Service outcome",
          Object.entries(labels).filter(([k]) => k !== "pending"),
        ) +
        `<div class="wide" id="consult-done-fields">${fields}</div>`,
      (d) => {
        const base = { service_id, result: d.result };
        if (d.result !== "completed") return base;
        return local
          ? { ...base, procedure_id: +d.procedure_id }
          : {
              ...base,
              provider: d.provider,
              performed_on: d.performed_on,
              source: d.source,
              report_id: +d.report_id || null,
            };
      },
      "Record outcome",
    );
    const selectResult = $("#fields [name=result]"),
      host = $("#consult-done-fields");
    selectResult.onchange = () => {
      host.hidden = selectResult.value !== "completed";
      for (const e of host.querySelectorAll("input,select,textarea")) e.disabled = host.hidden;
    };
  }
  action("consult-service", (event, id) => {
    const r = current();
    if (!r || !canWrite() || window.enamelConsults.ended(r))
      throw Error("Refresh this referral before continuing.");
    if (event === "new") return request(r);
    const x = items([r]).find((x) => x.request.id === +id);
    if (!x) throw Error("Check the current referral.");
    if (event === "result") return outcome(x);
    window.enamelConsults.record(
      r,
      "reopen_service",
      note(
        `Reopen ${str(x.order)}. This retains the previous result and any original completed treatment or report.`,
      ),
      () => ({ service_id: +id, result_id: x.outcome.id }),
      "Reopen service",
    );
  });
  window.enamelConsultServices = { card };
})();
