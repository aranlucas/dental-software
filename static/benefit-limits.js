"use strict";
(() => {
  const {
    role,
    byId,
    records,
    dialog,
    check,
    confirm,
    requestId,
    actions,
    button: b,
    action,
    select,
    notice,
    note,
  } = workspace;
  const write = () => role("admin", "billing");
  let expandedPlan = 0,
    expandedEnrollment = 0,
    account = null;
  function context(id) {
    const personal = id.startsWith("e");
    const target = byId(personal ? "enrollments" : "insurance_plans", +id.slice(1));
    if (!target || (personal && target.patient_id !== patientId))
      throw Error("Select a current coverage record.");
    const p = personal ? byId("insurance_plans", target.plan_id) : target;
    const find = (scope, id) =>
      records("benefit_limit_editions")
        .filter((v) => v.scope === scope && v.target_id === id)
        .reverse();
    const history = find(personal ? "enrollment" : "plan", target.id),
      version = history[0],
      plan = find("plan", p.id)[0];
    const inherit = personal && (!version || version.inherit);
    const active = inherit ? plan : version;
    const label = `${personal ? current().name + " · " : ""}${p.carrier} · ${p.plan_name}`;
    return {
      id,
      personal,
      target,
      version,
      plan,
      inherit,
      history,
      rules: active?.rules || [],
      label,
    };
  }
  const signed = (v) => `${v.recorded_by.name} · ${new Date(v.created_at).toLocaleString()}`;
  function group(r) {
    const m = r.matcher;
    return m.kind === "all"
      ? "All codes"
      : m.kind === "range"
        ? `${m.from} – ${m.to} (alphabetical)`
        : m.codes.join(", ");
  }
  function frequency(f) {
    if (!f) return "";
    return `${f.quantity} ${f.period === "lifetime" ? "per lifetime" : f.period === "rolling" ? `in ${f.months} rolling months` : "per benefit year"}${f.tooth ? " per tooth" : ""}`;
  }
  function terms(r) {
    return [
      frequency(r.frequency),
      r.wait_months ? `Wait ${r.wait_months} mo` : "",
      r.minimum_age != null ? `Minimum age ${r.minimum_age}` : "",
      r.through_age != null ? `Through age ${r.through_age}` : "",
      r.waive_deductible ? "Deductible waived" : "",
    ]
      .filter(Boolean)
      .join(" · ");
  }
  function rowText(r) {
    return `<b>${esc(r.label)}</b><p>${esc(terms(r))}</p><small>${esc(group(r))} · From ${r.start}${r.through ? " through " + r.through : ""}</small>`;
  }
  function outside(e, key) {
    const dates = related("benefit_service_dates");
    const rows = dates
      .filter((v) => !v.void_id && (v.enrollment_id === e.id || v.coverage_key === key))
      .sort((a, b) => b.day.localeCompare(a.day));
    const event = (v) => {
      const voided = dates.find((row) => row.void_id === v.id);
      return `<div class="by-rule"><div><b>${v.day} · ${esc(v.code)}${v.tooth ? " · Tooth " + esc(v.tooth) : ""}</b>
 ${v.coverage_key === key ? "" : " · Previous subscription"} · Enrollment #${v.enrollment_id}
 <p>${esc(v.source)}</p><small>${esc(signed(v))}</small>
 ${voided ? `<p>Voided · ${esc(voided.source)} · ${esc(signed(voided))}</p>` : ""}</div>
 ${!voided && write() && v.enrollment_id === e.id ? b("Void date", `bl-void:${v.id}`) : ""}</div>`;
    };
    return panel(
      "Outside covered services",
      `<div class="body">${notice("Used for frequency checks on this patient and subscription. Record amounts separately as outside usage. Omit services already on claims here.")}${rows.length ? rows.map(event).join("") : "<p>No outside dates recorded.</p>"}</div>`,
      write() ? b("Record covered date", `bl-date:${e.id}`) : "",
    );
  }
  function display(id, key) {
    const d = context(id);
    const count = d.rules.length;
    const mode = d.personal ? (d.inherit ? "Plan rules" : "Enrollment override") : "Plan rules";
    const rule = (r, i) =>
      `<div class="by-rule"><div>${rowText(r)}</div>${write() ? actions(b("Edit", `bl-edit:${id}:${i}`), b("Remove", `bl-remove:${id}:${i}`)) : ""}</div>`;
    const log = d.history
      .map(
        (v) =>
          `<div class="work-event"><b>Edition ${v.edition}</b> · ${esc(signed(v))}<p>${esc(v.source)}</p>${v.inherit ? "Inherit plan rules" : v.rules.length ? v.rules.map((r) => `<div class="by-rule"><div>${rowText(r)}</div></div>`).join("") : "No limits"}</div>`,
      )
      .join("");
    return (
      panel(
        `${mode} · ${esc(d.label)}`,
        `<div class="body">${notice(`These rules apply to dated office projections. All matching limits apply together. ${d.personal ? (d.inherit ? "Editing here creates a complete override for this enrollment." : "This enrollment replaces all plan rules until you restore them.") : "Updates apply to enrollments without an override."}`)}
 ${count ? d.rules.map(rule).join("") : "<p>No restrictions or waivers recorded.</p>"}
 ${log ? `<details class="work-details"><summary>Rule history (${d.history.length})</summary>${log}</details>` : ""}</div>`,
        actions(
          d.personal && !d.inherit && write() ? b("Restore plan rules", `bl-reset:${id}`) : "",
          write() ? b("Add rule", `bl-edit:${id}`, "") : "",
          b("Close rules", "bl-close:" + id),
        ),
      ) + (d.personal ? outside(d.target, key) : window.enamelSubstitutions.manage(d.target) + window.enamelCategories.rules(d.target))
    );
  }
  function manage() {
    return `<div id="bl-plan">${expandedPlan && byId("insurance_plans", expandedPlan) ? display("p" + expandedPlan) : ""}</div>`;
  }
  action("bl-substitutions", (id) => {
    expandedPlan = +id;
    const root = $("#bl-plan");
    root.innerHTML = display("p" + id);
    root.querySelector(".bs-sheet")?.scrollIntoView({ block: "start" });
  });
  action("bl-show", (id) => {
    expandedPlan = +id;
    const root = $("#bl-plan");
    root.innerHTML = display("p" + id);
    root.scrollIntoView({ block: "start" });
  });
  function patient(s, currentReview) {
    account = { s, currentReview };
    return `<div id="bl-coverage">${expandedEnrollment === s.enrollment_id ? display("e" + s.enrollment_id, s.member_key) : ""}</div>`;
  }
  action("bl-open", () => {
    const d = account?.currentReview();
    if (!d) throw Error("Review the current enrollment first.");
    expandedEnrollment = d.enrollment_id;
    const root = $("#bl-coverage");
    root.innerHTML = display("e" + d.enrollment_id, d.member_key);
    root.scrollIntoView({ block: "start" });
  });
  action("bl-close", (id) => {
    if (id.startsWith("e")) {
      expandedEnrollment = 0;
      $("#bl-coverage").innerHTML = "";
    } else {
      expandedPlan = 0;
      $("#bl-plan").innerHTML = "";
    }
  });
  function reason() {
    return field("source", "Source or correction reason", "textarea", "", "required maxlength=500");
  }
  function publish(d, req, source, rules, inherit = false) {
    return api("benefits/limits", {
      scope: d.personal ? "enrollment" : "plan",
      target_id: d.target.id,
      expected: d.target,
      previous_id: d.version?.id ?? null,
      plan_edition_id: d.plan?.id ?? null,
      inherit,
      rules,
      source,
      request_id: req,
      confirm: true,
    });
  }
  function apply(d) {
    return confirm(
      d.personal
        ? "I reviewed the full replacement policy for this enrollment."
        : "I reviewed the terms for all enrollments using this plan policy.",
    );
  }
  action("bl-reset", (id) => {
    const d = context(id),
      req = requestId();
    dialog(
      "Restore plan rules",
      note(
        `Remove the complete enrollment override for ${d.label}. The plan has ${d.plan?.rules.length || 0} current rules. Review pending estimates again.`,
      ) +
        reason() +
        confirm("Use the current plan terms for this enrollment."),
      (data) => publish(d, req, data.source, [], true),
      "Restore rules",
    );
  });
  action("bl-remove", (id, index) => {
    const d = context(id),
      req = requestId();
    dialog(
      "Remove coverage rule",
      note(d.label) + `<div class="wide">${rowText(d.rules[index])}</div>` + reason() + apply(d),
      (data) =>
        publish(
          d,
          req,
          data.source,
          d.rules.filter((r, i) => i !== +index),
        ),
      "Remove rule",
    );
  });
  const number = (name, label, value, min, max, required = false) =>
    field(
      name,
      label,
      "number",
      value ?? "",
      `min="${min}" max="${max}" step="1" ${required ? "required" : ""}`,
    );
  const optional = (n) => (n != null && n !== "" ? Number(n) : null);
  action("bl-edit", (id, index) => {
    const d = context(id),
      req = requestId(),
      r = d.rules[index] || {},
      m = r.matcher || { kind: "codes" },
      f = r.frequency || {};
    const intro = `${d.label} · ${d.personal ? "Saves a complete enrollment override." : "Applies to this plan."} Use all matching restrictions together.`;
    dialog(
      index == null ? "Add benefit rule" : "Edit benefit rule",
      note(intro) +
        field("label", "Rule name", "text", r.label || "", "required maxlength=100") +
        select(
          "kind",
          "Match procedures",
          [
            ["codes", "List of codes"],
            ["range", "Alphabetical range"],
            ["all", "All procedures"],
          ],
          m.kind,
        ) +
        `<div id="bl-codes" class="wide">${field("codes", "Codes, separated by commas", "text", m.codes?.join(", ") || "", "required maxlength=2600")}</div>` +
        `<div id="bl-range" class="wide bl-pair">${field("from", "First code", "text", m.from || "", "required maxlength=24")}${field("to", "Last code", "text", m.to || "", "required maxlength=24")}</div>` +
        field("start", "Effective from", "date", r.start || localDate(), "required") +
        field("through", "Effective through (optional)", "date", r.through || "") +
        number("min", "Minimum age (optional)", r.minimum_age, 0, 150) +
        number("max", "Through age (optional)", r.through_age, 0, 150) +
        number("waiting", "Waiting period in months", r.wait_months ?? 0, 0, 1200, true) +
        select(
          "period",
          "Service frequency",
          [
            ["", "No frequency limit"],
            ["benefit_year", "Per benefit year"],
            ["rolling", "Rolling months"],
            ["lifetime", "Lifetime"],
          ],
          f.period || "",
        ) +
        `<div id="bl-frequency" class="wide bl-pair">${number("count", "Maximum services", f.quantity ?? 1, 1, 100, true)}
 <div id="bl-months">${number("months", "Rolling months", f.months ?? 12, 1, 1200, true)}</div>
 ${check("tooth", "Count per tooth", f.tooth ? "checked" : "")}</div>` +
        `<div class="wide">${check("waive", "Waive the deductible for these codes", r.waive_deductible ? "checked" : "")}</div>` +
        reason() +
        apply(d),
      (data) => {
        const matcher = { kind: data.kind };
        if (data.kind === "codes") matcher.codes = data.codes.split(",").map((x) => x.trim());
        if (data.kind === "range") Object.assign(matcher, { from: data.from, to: data.to });
        const frequency = data.period
          ? {
              period: data.period,
              quantity: +data.count,
              months: data.period === "rolling" ? +data.months : null,
              tooth: !!data.tooth,
            }
          : null;
        const rule = {
          label: data.label,
          matcher,
          start: data.start,
          through: data.through || null,
          minimum_age: optional(data.min),
          through_age: optional(data.max),
          wait_months: +data.waiting,
          waive_deductible: !!data.waive,
          frequency,
        };
        const rules = d.rules.slice();
        rules[index == null ? rules.length : +index] = rule;
        return publish(d, req, data.source, rules);
      },
      "Save rule",
      true,
    );
    const scope = $("#fields"),
      mode = scope.querySelector("[name=kind]"),
      period = scope.querySelector("[name=period]");
    const visible = (selector, enabled) => {
      const el = scope.querySelector(selector);
      el.hidden = !enabled;
      el.querySelectorAll("input").forEach((input) => (input.disabled = !enabled));
    };
    const update = () => {
      visible("#bl-codes", mode.value === "codes");
      visible("#bl-range", mode.value === "range");
      visible("#bl-frequency", !!period.value);
      visible("#bl-months", period.value === "rolling");
    };
    mode.onchange = period.onchange = update;
    update();
  });
  action("bl-date", (id) => {
    const e = byId("enrollments", id),
      req = requestId();
    if (e.patient_id !== patientId) throw Error("Review this patient’s coverage.");
    dialog(
      "Record outside service date",
      note(
        `${context("e" + id).label}. Record a service already covered by this plan elsewhere. This only changes frequency checks.`,
      ) +
        field("day", "Covered service date", "date", localDate(), `required max="${localDate()}"`) +
        field("code", "Covered procedure code", "text", "", "required maxlength=24") +
        field("tooth", "Tooth (if applicable)", "text", "", "maxlength=2") +
        reason() +
        confirm("I checked this evidence and excluded services already on file."),
      (data) =>
        api("benefits/dates", {
          patient_id: e.patient_id,
          enrollment_id: e.id,
          expected: e,
          day: data.day,
          code: data.code,
          tooth: data.tooth,
          source: data.source,
          confirm: true,
          request_id: req,
        }),
      "Record date",
    );
  });
  action("bl-void", (id) => {
    const v = related("benefit_service_dates").find((x) => x.id === +id);
    if (!v || v.enrollment_id !== account?.currentReview().enrollment_id)
      throw Error("Review this service date first.");
    const e = byId("enrollments", v.enrollment_id),
      req = requestId();
    dialog(
      "Void outside service date",
      note(
        `${current().name} · ${v.day} · ${v.code}${v.tooth ? " · Tooth " + v.tooth : ""}. Record a corrected date separately if needed.`,
      ) +
        reason() +
        confirm("Exclude this service from future frequency checks."),
      (data) =>
        api("benefits/dates", {
          patient_id: e.patient_id,
          enrollment_id: e.id,
          expected: e,
          void_id: v.id,
          source: data.source,
          confirm: true,
          request_id: req,
        }),
      "Void date",
    );
  });
  function explanation(line) {
    const checks = line.limits;
    if (!checks) return "";
    const explain = (x) =>
      [
        x.label,
        x.waived ? "Deductible waived" : "",
        frequency(x.frequency),
        x.count
          ? x.count < x.frequency.quantity
            ? `${x.count} used · Last ${x.latest}`
            : `Last ${x.latest}`
          : "",
        ...x.reasons,
        ...x.review,
        x.next ? "Review from " + x.next : "",
      ]
        .filter(Boolean)
        .join(" · ");
    return `<small class="bl-evidence${checks.blocked || checks.review_needed ? " bl-blocked" : ""}">${checks.rules.map((x) => esc(explain(x))).join("<br>")}</small>`;
  }
  window.enamelBenefitLimits = { explanation, manage, patient };
  window.addEventListener("enamel-logout", () => {
    expandedPlan = 0;
    expandedEnrollment = 0;
    account = null;
  });
})();
