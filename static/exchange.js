"use strict";
(() => {
  const {
    role,
    section,
    action,
    button: b,
    go,
    confirm,
    check,
    dialog,
    select,
    notice,
    note,
    facts,
    events,
    remote,
    download,
    paper,
    summary,
    actions,
    records: rows,
    byId: get,
    cents,
    requestId,
  } = workspace;
  const allowed = () => role("admin", "billing"),
    admin = () => role("admin");
  const file = (id) => get("claim_files", id);
  const profileFor = (plan) =>
    rows("exchange_profiles").findLast((v) => v.plan_id === Number(plan));
  const professional = window.enamelProfessional;
  const plans = () => rows("insurance_plans");
  const planFormat = (p) => (p?.is_medical ? "837P" : "837D");
  const selectPlan = (p) => `${p.carrier} · ${p.plan_name} · ${planFormat(p)}`;
  let queue = [],
    view = "Validation",
    planFilter = "",
    generation = 0;
  window.addEventListener("enamel-logout", () => {
    queue = [];
    view = "Validation";
    planFilter = "";
    generation++;
  });
  const inputs = [
    ["sender", "Submitter ID", 15],
    ["receiver", "Receiver ID", 15],
    ["receiver_name", "Receiver name", 60],
    ["payer_id", "Payer ID", 15],
    ["organization", "Billing organization", 60],
    ["tax_id", "Test tax ID", 9],
    ["billing_npi", "Billing NPI", 10],
    ["phone", "Billing phone", 10],
    ["street", "Practice street", 55],
    ["city", "Practice city", 30],
    ["region", "Practice state", 2],
    ["zip", "Practice ZIP", 9],
    ["dentist_given", "Rendering first name", 35],
    ["dentist_family", "Rendering last name", 60],
    ["dentist_npi", "Rendering NPI", 10],
    ["taxonomy", "Provider taxonomy", 10],
  ];
  const sectionTitle = (title, context = "") =>
    `<div class="wide ex-heading"><h3>${esc(title)}</h3>${context ? `<p>${esc(context)}</p>` : ""}</div>`;
  const entry = (k, label, value, max = 50, attrs = "required") =>
    field(k, esc(label), "text", value || "", `${attrs} maxlength=${max} autocomplete=off`);
  const sample = [
    "TESTOFFICE",
    "TESTRECEIVER",
    "Fictional Clearing",
    "TESTPAY",
    "Practice Example",
    "000000000",
    "0000000000",
    "2025550124",
    "12 Example Ave",
    "Example",
    "CA",
    "900009999",
    "Morgan",
    "Test",
    "0000000010",
    "000000000X",
  ];
  function draw() {
    generation++;
    queue = [];
    const nav = ["Validation", "Payer profiles", "File history", "Responses"]
      .map((s) => b(s, "ex-tab:" + s, "secondary", `aria-pressed="${view === s}"`))
      .join("");
    return `<div class="ex-page">${toolbar("Claim files", "Review fictional dental (837D) and professional (837P) test files. No payer or clearinghouse is connected.", b("Refresh", "refresh"))}
   <div class="ex-tabs">${nav}</div>${view === "Validation" ? remote("exchange/queue", validation) : view === "Payer profiles" ? profiles() : view === "Responses" ? window.enamelAcknowledgments.draw() : history()}</div>`;
  }
  section("Claims", "Claim worklist", "Claim files", draw, () =>
    role("admin", "billing", "read_only"),
  );
  action("ex-tab", (s, id) => {
    window.enamelAcknowledgments.reset(id);
    view = s;
    render();
  });
  function profiles() {
    return (
      panel(
        "Dental and medical plans",
        plans().length
          ? table(
              ["Plan", "Test endpoint", "Billing organization", "Rendering dentist", "Actions"],
              plans().map((p) => {
                const profile = profileFor(p.id),
                  v = profile?.values;
                return row([
                  `<b>${esc(p.carrier)}</b><p>${esc(p.plan_name)} · ${planFormat(p)}</p>`,
                  v
                    ? `${esc(v.receiver_name)}<p>${esc(v.receiver)} · Payer ${esc(v.payer_id)}</p>`
                    : badge("Missing"),
                  esc(v?.organization || "—"),
                  v ? esc(`${v.dentist_given} ${v.dentist_family}`) : "—",
                  actions(
                    admin()
                      ? b(
                          v ? "Edit profile" : "Add profile",
                          `ex-profile:${p.id}`,
                          v ? "secondary" : "",
                        )
                      : "",
                    v ? b("Versions", `ex-versions:${p.id}`) : "",
                  ),
                ]);
              }),
            )
          : `<div class="body">${notice("Add an insurance plan before configuring a test file.")}</div>`,
        b("Payer directory", "pyd-directory"),
      ) +
      notice(
        "Settings are versioned by plan. Stored files keep the profile used when prepared. Only administrators can edit test identifiers.",
      )
    );
  }
  action("ex-profile", (id) => {
    const p = get("insurance_plans", id),
      profile = profileFor(id),
      directory = window.enamelPayers?.payerFor(id),
      v = profile?.values || { payer_id: directory?.payer_id };
    const sections = { 0: "Test routing", 4: "Billing provider", 12: "Rendering dentist" };
    dialog(
      `Test profile · ${p.carrier}`,
      note(
        `${p.plan_name} · ${planFormat(p)}. Use fictional values only. Enter ID, tax, phone and ZIP digits without spaces or punctuation.`,
      ) +
        (directory?.payer_id
          ? note(
              `Directory · ${directory.name} · ${directory.payer_id}. Check the test route independently.`,
            )
          : "") +
        `<div class="wide">${b("Use fictional example", "ex-sample")}</div>` +
        inputs
          .map(
            ([key, label, max], i) =>
              (sections[i] ? sectionTitle(sections[i]) : "") + entry(key, label, v[key], max),
          )
          .join("") +
        confirm("These are fictional routing and provider details for local testing."),
      async (d) => {
        const values = Object.fromEntries(inputs.map(([k]) => [k, d[k].trim()]));
        await api("exchange/profiles", {
          plan_id: p.id,
          format: planFormat(p),
          last_id: profile?.id || null,
          values,
          confirm: !!d.confirm,
        });
      },
      "Save test profile",
      true,
    );
  });
  action("ex-sample", () =>
    inputs.forEach(([k], i) => {
      $(`#fields input[name=${k}]`).value = sample[i];
    }),
  );
  action("ex-versions", (id) => {
    paper(
      "Payer profile history",
      rows("exchange_profiles")
        .filter((s) => s.plan_id === Number(id))
        .reverse()
        .map(
          (s) =>
            `<article><h2>${esc(s.carrier)} · ${esc(s.plan_name)}</h2><p>Version #${s.id} · ${esc(s.recorded_by?.name)}</p>${facts(Object.fromEntries(inputs.map(([k, label]) => [label, s.values[k]])))}</article>`,
        )
        .join(""),
    );
  });
  function validation(data) {
    queue = data;
    const ready = data.filter((x) => !x.issues.length);
    const list = data.filter(
      (x) => !planFilter || String(get("claims", x.claim_id)?.plan_id) === planFilter,
    );
    const filter = select(
      "ex_filter",
      "Insurance plan",
      [["", "All plans"], ...plans().map((p) => [p.id, selectPlan(p)])],
      planFilter,
    );
    const grid = list.map((x) => {
      const c = get("claims", x.claim_id);
      if (!c) return "";
      const held = rows("claim_files").some(
        (f) => f.status === "prepared" && f.claims.includes(c.id),
      );
      const title = `${x.source?.resubmission_of ? "Correction · " : ""}#${c.id} · ${patient(c.patient_id)?.name || "Unknown patient"}`;
      return row([
        !x.issues.length && allowed()
          ? check("ex_claim", `#${c.id}`, `value="${c.id}"`)
          : badge(c.status),
        `<b>${esc(title)}</b><p>${esc(c.service_date)} · ${money(c.total_cents)}</p>`,
        `${esc(c.plan_snapshot.carrier)}<p>${esc(c.plan_snapshot.plan_name)} · ${planFormat(c.plan_snapshot)}</p>`,
        x.issues.length ? x.issues.map((m) => `<p>${esc(m)}</p>`).join("") : badge("Validated"),
        actions(
          allowed() && x.source && !held ? b("Claim details", `ex-detail:${c.id}`) : "",
          x.source?.packet.professional && !x.issues.length && allowed()
            ? b("Review worksheet", `ex-pro-worksheet:${c.id}`)
            : "",
          admin() && !x.profile_id ? b("Add profile", `ex-profile:${c.plan_id}`) : "",
          held ? b("Open files", "ex-tab:File history") : b("Worklist", `ex-work:${c.patient_id}`),
        ),
      ]);
    });
    return (
      summary([
        ["Open", data.length, "Draft, ready or rejected"],
        ["Needs review", data.length - ready.length, "Includes held files"],
        ["Validated", ready.length, "Eligible to prepare"],
        [
          "Ready value",
          money(ready.reduce((a, x) => a + x.source.packet.total_cents, 0)),
          "All plans",
        ],
      ]) +
      panel(
        "Validate claims",
        `<div class="ex-filters">${filter}${allowed() ? `<span id="ex-selected" aria-live="polite">0 selected</span>${b(list.length && list.every((c) => c.source?.packet?.professional) ? "Preview 837P" : "Preview 837D", "ex-preview", "", `disabled`)}` : ""}</div>` +
          (list.length
            ? table(["Select", "Claim", "Payer", "Checks", "Actions"], grid)
            : `<div class="body">${notice("No open claims for this filter. Create one from a completed, covered service in Unbilled.")}</div>`),
      ) +
      notice(
        "Choose up to 50 validated claims from one profile. Check attachment references separately. Preparing a file holds its selected claims until recorded or retired.",
      )
    );
  }
  action("ex-work", (pid) => go("Claims", "Claim worklist", Number(pid)));
  function selected() {
    return [...document.querySelectorAll(".ex-page [name=ex_claim]:checked")].map((input) =>
      queue.find((x) => x.claim_id === Number(input.value)),
    );
  }
  document.addEventListener("change", (e) => {
    if (e.target.name === "ex_filter") {
      planFilter = e.target.value;
      render();
    }
    if (e.target.name === "ex_claim") {
      const items = selected();
      $("#ex-selected").textContent =
        `${items.length} selected · ${money(items.reduce((n, x) => n + x.source.packet.total_cents, 0))}`;
      const preview = $(".ex-page [data-work=ex-preview]");
      const mixed = new Set(items.map((i) => i.profile_id)).size > 1;
      preview.disabled = !items.length || mixed;
      preview.textContent = items[0]?.source.packet.professional ? "Preview 837P" : "Preview 837D";
      if (mixed) $("#ex-selected").textContent += " · Choose one payer profile";
    }
  });
  function names(name) {
    const parts = (name || "").split(/\s+/);
    return [parts.shift(), parts.join(" ")];
  }
  function earlier(p, i, d, total) {
    const [first, last] = names(p.member),
      prior = d?.enrollment_id === p.enrollment_id ? d : null;
    const amount = total - p.paid_cents;
    return (
      sectionTitle(
        `Prior payer ${i + 1} · ${p.carrier}`,
        `${p.member} · ${p.member_id} · Paid ${money(p.paid_cents)} · Account for ${money(amount)} in adjustments.`,
      ) +
      entry(
        "payer_" + i,
        "Earlier payer ID",
        prior?.payer_id || profileFor(p.plan_id)?.values.payer_id,
        15,
      ) +
      field(
        "paid_" + i,
        "Earlier response date",
        "date",
        prior?.response_date || "",
        `required max="${localDate()}"`,
      ) +
      entry("pg_" + i, "Earlier subscriber first name", prior?.given || first, 35) +
      entry("pf_" + i, "Earlier subscriber last name", prior?.family || last, 60) +
      field(
        "adj_" + i,
        "Earlier adjustments · group, reason and dollars on each line",
        "textarea",
        prior?.adjustments
          ?.map((a) => `${a.group} ${a.reason} ${(a.amount_cents / 100).toFixed(2)}`)
          .join("\n") || "",
        `maxlength=1000 placeholder="PR 1 20.00" ${amount ? "required" : ""}`,
      )
    );
  }
  function adjustments(raw) {
    return raw.trim()
      ? raw
          .trim()
          .split(/\r?\n/)
          .map((line) => {
            const parts = line.trim().split(/\s+/);
            if (parts.length !== 3)
              throw Error("Use one earlier adjustment per line, for example PR 1 20.00.");
            return {
              group: parts[0].toUpperCase(),
              reason: parts[1],
              amount_cents: cents(parts[2]),
            };
          })
      : [];
  }
  const statusLabel = (f) =>
    `Tooth ${f.tooth} · ${f.code === "M" ? "Missing" : "Planned extraction"} · ${f.observed_date}`;

  function codingFields(p, v) {
    if (!p.lines.some((line) => line.coding))
      return p.professional ? professional.diagnosisHint(p) : "";
    const signed = [...new Set(p.lines.flatMap((l) => l.coding?.codes || []))];
    const byLine = p.lines
      .map(
        (l) =>
          `<li>Service #${l.procedure_id} · ${esc(l.coding?.stale ? "Treatment changed, request a clinical review" : l.coding?.codes?.join(", ") || "Uncoded")}</li>`,
      )
      .join("");
    const slots = ["A · Principal", "B", "C", "D"];
    if (p.professional) slots.push(...[..."EFGHIJKL"].slice(0, Math.max(0, signed.length - 4)));
    return `<fieldset class="wide ex-statuses"><legend>Signed diagnosis codes</legend>
       ${p.professional ? professional.diagnosisHint(p) : "<p>Leave blank to omit diagnosis coding. To include it, select each service’s first code below and arrange up to four codes in claim order. The service links keep the clinician’s order.</p>"}
       <ul class="ex-code-order">${byLine}</ul>
       <div class="ex-code-slots">${slots.map((slot, i) => select("report_code_" + i, `Claim diagnosis ${slot}`, [["", "Omit"], ...signed], v.diagnoses?.[i])).join("")}</div></fieldset>`;
  }
  function codeSelection(p, d) {
    if (!p.lines.some((line) => line.coding)) return {};
    const slots = Array.from(
      { length: p.professional ? 12 : 4 },
      (_, i) => d["report_code_" + i] || "",
    );
    const diagnoses = slots.filter(Boolean);
    if (new Set(diagnoses).size !== diagnoses.length || diagnoses.some((v, i) => slots[i] !== v))
      throw Error("Use distinct codes in order, starting with diagnosis A.");
    return { diagnoses };
  }
  function supplementalFields(p, v) {
    const options = p.tooth_statuses || [];
    const selected = new Set(v.tooth_status_ids);
    return (
      (p.estimate_id || p.professional
        ? ""
        : entry("predetermination", "Predetermination reference", v.predetermination, 50, "")) +
      entry("referral", "Referral reference", v.referral, 50, "") +
      `<div class="wide">${entry("claim_note", p.estimate_id ? "File note (up to 80 characters)" : "Claim note (up to 80 characters)", v.claim_note, 80, "")}</div>` +
      (options.length
        ? `<fieldset class="wide ex-statuses"><legend>${p.estimate_id ? "Tooth status at estimate review" : "Tooth status at claim review"}</legend><p>Select up to 35 applicable observations. Only selected teeth will be reported. The list excludes entries dated after this service.</p>
       <div>${options.map((f) => check(`report_${f.finding_id}`, statusLabel(f), selected.has(f.finding_id) ? "checked" : "")).join("")}</div>
       ${selected.size && [...selected].some((id) => !options.some((f) => f.finding_id === id)) ? notice("A prior selection changed. Review the current observations.") : ""}</fieldset>`
        : "")
    );
  }
  function supplementalValues(p, d) {
    const values = {};
    for (const key of ["predetermination", "referral", "claim_note"]) {
      if (d[key]?.trim()) values[key] = d[key].trim();
    }
    if (p.tooth_statuses?.length)
      values.tooth_status_ids = p.tooth_statuses
        .filter((o) => d["report_" + o.finding_id])
        .map((f) => f.finding_id);
    return values;
  }
  function supplementalSummary(p, v) {
    const text = [
      v.predetermination && `Predetermination ${v.predetermination}`,
      v.referral && `Referral ${v.referral}`,
      v.claim_note,
      ...(v.diagnoses || []).map((code, i) => "Diagnosis " + "ABCDEFGHIJKL"[i] + " · " + code),
      ...(p.tooth_statuses || [])
        .filter((f) => v.tooth_status_ids?.includes(f.finding_id))
        .map(statusLabel),
    ].filter(Boolean);
    return text.map((line) => `<small class="ex-reported">${esc(line)}</small>`).join("");
  }
  const detailFields = [
    "given",
    "family",
    "subscriber_given",
    "subscriber_family",
    "street",
    "city",
    "region",
    "zip",
    "sex",
    "group",
    "assignment",
    "release",
    "authorization",
    "attachment_ref",
  ];
  const areas = [
    ["", "No area"],
    ["00", "00 · Entire oral cavity"],
    ["01", "01 · Upper arch"],
    ["02", "02 · Lower arch"],
    ["10", "10 · Upper right"],
    ["20", "20 · Upper left"],
    ["30", "30 · Lower left"],
    ["40", "40 · Lower right"],
  ];
  function serviceFields(line, i, old, serviceDate) {
    const linked = line.prosthesis;
    const fixed = /^D\d{4}$/.test(line.code);
    const n = i + 1;
    const current =
      old && (old.registration_id || null) === (linked?.registration_id || null) ? old : {};
    const choices = [["", linked ? "Choose for this service" : "No placement"]];
    if (linked) choices.push(["skip", "Does not apply to this service"]);
    if (linked?.placement !== "replacement") choices.push(["I", "Initial"]);
    if (linked?.placement !== "initial") choices.push(["R", "Replacement"]);
    const known = linked?.prior_date;
    const summary = linked
      ? [
          `Prosthesis #${linked.prosthesis_id}`,
          `${linked.arch} ${linked.kind}`,
          linked.placement,
          linked.placed_on,
          linked.sites.length ? `Sites ${linked.sites.join(", ")}` : "",
          linked.supports.length ? `Supports ${linked.supports.join(", ")}` : "",
          known ? `Prior placement ${known}` : "",
        ]
          .filter(Boolean)
          .join(" · ")
      : "";
    return `<div class="wide ex-service" data-service="${i}"><div><b>#${line.procedure_id} · ${esc(line.code)} · ${money(line.fee_cents)}</b><p>${esc(line.description)} ${esc([line.tooth, line.surfaces].filter(Boolean).join(" "))}</p></div>
      ${entry("code_" + i, `File code ${n}`, fixed ? line.code : old?.code, 5, `required pattern="D[0-9]{4}" placeholder="D0000" ${fixed ? "readonly" : ""}`)}
      ${linked ? `<p class="wide ex-registration">${esc(summary)}</p>` : ""}
      <div class="wide ex-anatomy">${select("area_" + i, `Oral area ${n}`, areas, current.area)}
      ${line.tooth ? `<div>Charted tooth ${esc(line.tooth)} ${esc(line.surfaces || "")}</div>` : entry("sites_" + i, `Tooth IDs ${n}`, current.sites?.join(", "), 126, `placeholder="Optional · 8, 9, 10"`)}
      ${select("placement_" + i, `Placement ${n}`, choices, current.placement, linked ? "required" : "")}</div>
      <div class="wide ex-previous" hidden>
      ${select(
        "kind_" + i,
        `Prior date type ${n}`,
        known
          ? [["actual", "Recorded date"]]
          : [
              ["", "Choose date type"],
              ["actual", "Actual"],
              ["estimated", "Estimated"],
            ],
        known ? "actual" : current.date_kind,
        "required",
      )}
      ${field("prior_" + i, `Prior placement date ${n}`, "date", known || current.prior_date || "", `required max="${esc(serviceDate)}" ${known ? "readonly" : ""}`)}</div></div>`;
  }
  function placementFields() {
    document.querySelectorAll("#fields .ex-service").forEach((root) => {
      const status = root.querySelector('[name^="placement_"]');
      const previous = root.querySelector(".ex-previous");
      function refresh() {
        previous.hidden = status.value !== "R";
        previous.querySelectorAll("input,select").forEach((el) => {
          el.disabled = previous.hidden;
        });
      }
      status.addEventListener("change", refresh);
      refresh();
    });
  }
  function fileLine(d, line, i) {
    const area = d["area_" + i],
      placement = d["placement_" + i];
    const sites = (d["sites_" + i] || "")
      .toUpperCase()
      .split(/[\s,]+/)
      .filter(Boolean);
    const values = { procedure_id: line.procedure_id, code: d["code_" + i].trim() };
    if (line.prosthesis) values.registration_id = line.prosthesis.registration_id;
    if (area) values.area = area;
    if (sites.length) values.sites = sites;
    if (placement) values.placement = placement;
    if (placement === "R") {
      values.date_kind = d["kind_" + i];
      values.prior_date = d["prior_" + i];
    }
    return values;
  }
  function lineText(s, line) {
    const chosen = s.sites?.join(", ") || [line.tooth, line.surfaces].filter(Boolean).join(" ");
    return `<div>${[
      s.code,
      s.area ? areas.find(([k]) => k === s.area)?.[1] : "",
      chosen ? `Teeth ${chosen}` : "",
      line.coding?.codes?.length ? `Linked ${line.coding.codes.join(", ")}` : "",
      s.placement === "I"
        ? "Initial"
        : s.placement === "R"
          ? `Replacement, prior ${s.date_kind} ${s.prior_date}`
          : s.placement === "skip"
            ? "Placement omitted"
            : "",
    ]
      .filter(Boolean)
      .map(esc)
      .join(" · ")}</div>`;
  }
  action("ex-detail", (id) => openDetails(queue.find((x) => x.claim_id === Number(id))));
  function openDetails(r, saveEstimate) {
    const { packet: p, contact, prior } = r.source,
      estimate = !!p.estimate_id;
    const [given, family] = names(p.name),
      [subGiven, subFamily] = names(p.subscriber_name);
    const v = r.values || {
      ...contact,
      given: contact.given || given,
      family: contact.family || family,
      subscriber_given: subGiven,
      subscriber_family: subFamily,
      sex: "U",
    };
    const services = p.lines
      .map((line, i) =>
        (p.professional ? professional.service : serviceFields)(
          line,
          i,
          v.codes?.find((x) => x.procedure_id === line.procedure_id),
          estimate ? localDate() : p.service_date,
        ),
      )
      .join("");
    const related = p.attachments.map((x) => x.name);
    const body =
      note(
        `${p.name} · DOB ${p.dob} · ${p.carrier} · ${p.service_date} · ${money(p.total_cents)}. This review only changes the test file.`,
      ) +
      (estimate
        ? note(
            "Review proposed services only. The file omits the service date and the internal request narrative.",
          )
        : "") +
      (p.orthodontics
        ? note(
            `Orthodontics · Placement ${p.orthodontics.placement_date} · ${p.orthodontics.remaining} of ${p.orthodontics.months} months remaining. Verify this against the orthodontic claim record.`,
          )
        : "") +
      sectionTitle(
        "Patient",
        `${p.name} · ${contact.street || "No street on file"} ${contact.city || ""} ${contact.region || ""} ${contact.zip || ""}`,
      ) +
      entry("given", "Patient first name", v.given, 35) +
      entry("family", "Patient last name", v.family, 60) +
      entry("street", "Patient street", v.street, 55) +
      entry("city", "Patient city", v.city, 30) +
      entry("region", "Patient state", v.region, 2) +
      entry("zip", "Patient ZIP", v.zip, 9) +
      select(
        "sex",
        "Sex code on test file",
        [
          ["U", "Unknown"],
          ["F", "Female"],
          ["M", "Male"],
        ],
        v.sex,
      ) +
      entry("group", "Group number (optional)", v.group, 30, "") +
      sectionTitle("Subscriber", `${p.subscriber_name} · ${p.subscriber_id} · ${p.relationship}`) +
      entry("subscriber_given", "Subscriber first name", v.subscriber_given, 35) +
      entry("subscriber_family", "Subscriber last name", v.subscriber_family, 60) +
      select(
        "assignment",
        "Benefits assigned",
        [
          ["", "Select from record"],
          ["Y", "Yes"],
          ["N", "No"],
        ],
        v.assignment,
        "required",
      ) +
      select(
        "release",
        "Release of information",
        [
          ["", "Select from record"],
          ["Y", "Signed authorization"],
          ["I", "Informed consent"],
        ],
        v.release,
        "required",
      ) +
      (p.professional ? professional.context(p, v) : "") +
      sectionTitle(
        "Services and references",
        related.length
          ? "Separate documents · " + related.join(", ")
          : p.professional
            ? "Use reviewed medical cross-codes for this professional test file. No licensed code set is included."
            : "Use D plus four digits. No code library or supporting files are embedded.",
      ) +
      (estimate ? "" : entry("authorization", "Prior authorization", v.authorization, 30, "")) +
      entry(
        "attachment_ref",
        "Separate attachment ID",
        p.support?.reference || v.attachment_ref,
        30,
        p.support?.reference ? "readonly" : related.length ? "required" : "",
      ) +
      (p.predeterminations?.length
        ? note(
            "Estimates at draft creation · " +
              p.predeterminations
                .map(
                  (q) =>
                    q.reference +
                    " through " +
                    q.expires +
                    " for " +
                    q.procedure_ids.map((id) => "#" + id).join(", "),
                )
                .join(" / ") +
              ". Confirm the applicable reference before including it.",
          )
        : "") +
      supplementalFields(p, v) +
      codingFields(p, v) +
      note(
        p.professional
          ? "Keep the total fee per line. Use up to four modifiers. Dental tooth and surface fields stay in the chart."
          : "Review the area, Universal tooth IDs and placement for each service. A charted tooth and surfaces are kept as entered. Each service represents one occurrence.",
      ) +
      services +
      prior.map((payer, i) => earlier(payer, i, v.prior?.[i], p.total_cents)).join("") +
      confirm(
        estimate
          ? "I reviewed the test request, subscriber and planned service codes."
          : "I reviewed the test claim, subscriber, references and service codes.",
      );
    dialog(
      estimate ? `Estimate file details · #${r.estimate_id}` : `Claim details · #${r.claim_id}`,
      body,
      async (d) => {
        const values = Object.fromEntries(detailFields.map((k) => [k, (d[k] || "").trim()]));
        Object.assign(values, supplementalValues(p, d), codeSelection(p, d));
        if (p.professional) values.professional = professional.details(d);
        values.codes = p.lines.map((l, i) =>
          (p.professional ? professional.line : fileLine)(d, l, i),
        );
        values.prior = prior.map((q, i) => ({
          enrollment_id: q.enrollment_id,
          payer_id: d["payer_" + i].trim(),
          given: d["pg_" + i].trim(),
          family: d["pf_" + i].trim(),
          response_date: d["paid_" + i],
          adjustments: adjustments(d["adj_" + i]),
        }));
        if (estimate) return saveEstimate(values, !!d.confirm);
        await api("exchange/details", {
          patient_id: r.patient_id,
          claim_id: r.claim_id,
          source_digest: r.source_digest,
          last_id: r.last_id,
          confirm: !!d.confirm,
          values,
        });
      },
      estimate ? "Save estimate details" : "Save claim details",
      true,
    );
    if (p.professional) professional.bind();
    else placementFields();
  }
  window.enamelFileReview = Object.freeze({
    openDetails,
    fileSummary,
    visit(next, id) {
      view = next;
      go("Claims", "Claim files", id);
    },
  });
  function fileSummary(batch, reviews = []) {
    const p = batch.profile,
      v = p.values;
    return (
      facts({
        Control: String(batch.control).padStart(9, "0"),
        Plan: `${p.carrier} · ${p.plan_name} · ${professional.label(p)}`,
        Receiver: `${v.receiver_name} · ${v.receiver}`,
        Billing: v.organization,
        Dentist: `${v.dentist_given} ${v.dentist_family}`,
        Total: money(batch.total_cents),
      }) +
      table(
        [
          batch.estimate_id ? "Request" : "Claim",
          "Patient",
          batch.estimate_id ? "Planned" : "Date",
          "Services",
          "Amount",
        ],
        batch.items.map((item) => {
          const q = item.source.packet;
          return row([
            `#${q.claim_id ?? q.estimate_id}`,
            esc(q.name),
            esc(q.service_date),
            (q.professional
              ? professional.summary(
                  item,
                  reviews.find(
                    (review) => review.claim_id === q.claim_id && review.last_id === item.detail_id,
                  )?.values,
                )
              : item.values.codes.map((o, i) => lineText(o, q.lines[i])).join("")) +
              supplementalSummary(q, item.values),
            money(q.total_cents),
          ]);
        }),
      ) +
      (window.enamel275?.summaryFor(batch) || "")
    );
  }

  action("ex-pro-worksheet", async (id) => {
    const entry = queue.find((x) => x.claim_id === Number(id));
    if (!allowed() || !entry?.source?.packet.professional || entry.issues.length)
      throw Error("Choose a validated professional claim.");
    const { claim_id, source_digest, last_id, profile_id } = entry;
    const request = { items: [{ claim_id, source_digest, last_id, profile_id }] };
    const epoch = window.enamelSessionEpoch,
      gen = generation;
    const preview = async () => (await api("exchange/preview", request)).batch;
    const batch = await preview();
    if (epoch !== window.enamelSessionEpoch || gen !== generation || !$(".ex-page")) return;
    window.enamelClaimPaper.professional(batch, async () => {
      const fresh = await preview();
      if (
        fresh.profile.id !== batch.profile.id ||
        JSON.stringify(fresh.items) !== JSON.stringify(batch.items)
      ) {
        throw Error("The professional claim changed. Review the current details before printing.");
      }
    });
  });
  action("ex-preview", async () => {
    const epoch = window.enamelSessionEpoch,
      gen = generation;
    const reviews = selected();
    const items = reviews.map(({ claim_id, source_digest, last_id, profile_id }) => ({
      claim_id,
      source_digest,
      last_id,
      profile_id,
    }));
    if (!items.length) throw Error("Select validated claims first.");
    const { batch, data, digest } = await api("exchange/preview", { items });
    if (epoch !== window.enamelSessionEpoch || generation !== gen || !$(".ex-page")) return;
    const request_id = requestId();
    dialog(
      `Preview ${professional.label(batch.profile)} test file`,
      `<div class="wide ex-snapshot">${fileSummary(batch, reviews)}<details><summary>Inspect test interchange</summary><pre>${esc(data)}</pre></details></div>` +
        note(
          "Saving holds these claims for review. Download the file from File history. Releasing it is a separate action.",
        ) +
        confirm("I verified the test file and the selected claims."),
      async (d) => {
        await api("exchange/prepare", {
          items,
          request_id,
          digest,
          date: batch.date,
          time: batch.time,
          confirm: !!d.confirm,
        });
        view = "File history";
      },
      "Prepare file",
      true,
    );
  });
  function history() {
    const files = rows("claim_files").slice().reverse();
    return (
      panel(
        "Test files",
        files.length
          ? table(
              ["Control", "Plan", "Claims", "Amount", "Status", "Actions"],
              files.map((f) =>
                row([
                  `<b>${String(f.control).padStart(9, "0")}</b><p>${esc(f.date)} · ${esc(f.time.slice(0, 2))}:${esc(f.time.slice(2))}</p>`,
                  `${esc(f.profile.carrier)}<p>${esc(f.profile.plan_name)} · ${professional.label(f.profile)}</p>`,
                  f.claims.length,
                  money(f.total_cents),
                  badge(f.status),
                  actions(
                    b("Inspect", `ex-read:${f.id}`),
                    b("File worksheets", `cw-file:${f.id}`),
                    f.status === "recorded" ? b("View responses", `ex-tab:Responses:${f.id}`) : "",
                    window.enamel275?.linked(f).length
                      ? b("View 275 files", "jump:Claims:0:Attachment files")
                      : "",
                    b(`Download ${professional.label(f.profile)}`, `ex-download:${f.id}`),
                    allowed() && f.status === "prepared"
                      ? b("Record submission", `ex-status:${f.id}:recorded`, "")
                      : "",
                    allowed() && f.status === "prepared"
                      ? b("Retire", `ex-status:${f.id}:retired`)
                      : "",
                  ),
                ]),
              ),
            )
          : `<div class="body">${notice("No test files yet. Review a ready claim in Validation to prepare a file.")}</div>`,
      ) +
      notice(
        "Every file is marked as test data. Record submission only after a simulated outside handoff. Retire an outdated file to free the claims for another review.",
      )
    );
  }
  async function read(id, fn) {
    const epoch = window.enamelSessionEpoch,
      gen = generation;
    const res = await fetch(`/api/exchange/files/${id}`);
    if (!res.ok) throw await responseError(res);
    const result = await res.json();
    if (epoch === window.enamelSessionEpoch && generation === gen && $(".ex-page"))
      await fn(file(id), result.data);
  }
  action("ex-read", (id) =>
    read(id, (f, data) => {
      const manifest = f.items.flatMap((item) =>
        item.source.packet.attachments.map((a) =>
          row([item.source.packet.claim_id, esc(a.name), esc(item.values.attachment_ref)]),
        ),
      );
      paper(
        f.profile.format === "837P" ? "Test professional claim file" : "Test dental claim file",
        `<article class="ex-snapshot"><h2>${professional.label(f.profile)} · ${esc(f.status)}</h2>${fileSummary(f)}${manifest.length ? table(["Claim", "Separate document", "Reference"], manifest) : ""}${events(f)}<h3>Test interchange</h3><pre>${esc(data)}</pre></article>`,
        b("Export manifest", `ex-manifest:${id}`),
      );
    }),
  );
  action("ex-download", (id) =>
    read(id, (f, data) =>
      download(`test-${professional.label(f.profile).toLowerCase()}-${f.control}`, data, "edi"),
    ),
  );
  action("ex-manifest", (id) =>
    download(
      `test-${professional.label(file(id).profile).toLowerCase()}-${file(id).control}-manifest`,
      { ...file(id), content: undefined },
    ),
  );
  action("ex-status", (id, target) => {
    const f = file(id),
      retire = target === "retired",
      attachments =
        window.enamel275
          ?.linked(f)
          .map(({ id, reference, digest }) => ({ id, reference, digest })) || [];
    dialog(
      retire ? "Retire file" : "Record outside submission",
      `<div class="wide ex-snapshot">${fileSummary(f)}</div>` +
        note(
          retire
            ? "Keep this historical file and release the claims for review."
            : "This records an outside test submission and marks every claim submitted. No data is sent.",
        ) +
        field(
          "note",
          retire ? "Reason for retirement" : "Submission reference",
          "text",
          "",
          "required maxlength=150",
        ) +
        confirm(
          retire
            ? attachments.length
              ? "I checked this 837D and all related 275 files to retire."
              : "I checked the file to retire."
            : attachments.length
              ? "I verified the joint test handoff of this 837D and every listed 275 file."
              : "I verified the outside test submission.",
        ),
      async (d) =>
        api(`exchange/files/${id}/status`, {
          target,
          revision: f.revision,
          ...(attachments.length && !retire ? { attachments } : {}),
          confirm: !!d.confirm,
          note: d.note,
        }),
      retire ? "Retire file" : "Record submission",
      true,
    );
  });
})();
