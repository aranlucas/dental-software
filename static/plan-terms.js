"use strict";
(() => {
  const {
    action,
    actions,
    button: b,
    byId: get,
    records: rows,
    cents,
    check,
    confirm,
    dialog,
    facts,
    note,
    notice,
    paper,
    select,
    role,
  } = workspace;
  const { enrollmentLabel, editor, write } = window.enamelPayers;
  const sections = {
    base: "Default coverage",
    fees: "Allowed fee schedule",
    rates: "Coverage rules",
    exclusions: "Exclusions",
    calendar: "Benefit year and family limits",
    limits: "Age, waiting and frequency limits",
    categories: "Category maximums",
    substitutions: "Alternate benefits",
  };
  const plans = () => rows("insurance_plans");
  const plan = (id) => get("insurance_plans", Number(id));
  const title = (p) => `#${p.id} · ${enrollmentLabel(p)}`;
  const option = (p) => [p.id, title(p)];
  const available = () => role("admin", "billing", "read_only");
  const amount = (v) => (v == null ? "None" : money(v));
  const phrase = (items) => items.filter(Boolean).join(" · ");
  const month = (v) => new Date(2024, (v || 1) - 1, 1).toLocaleString("en", { month: "long" });
  const applies = (m) =>
    m.kind === "all"
      ? "All procedures"
      : m.kind === "codes"
        ? m.codes.join(", ")
        : `${m.from} to ${m.to}`;
  function ruleDetails(k, r) {
    const matcher = applies(r.matcher);
    if (k === "categories") {
      return [
        matcher,
        `${amount(r.individual_cents)} per person`,
        r.family_cents == null ? "" : `${amount(r.family_cents)} per family`,
        r.period,
        r.separate ? "separate" : "within annual maximum",
      ];
    }
    if (k === "limits") {
      const f = r.frequency;
      return [
        matcher,
        r.minimum_age == null ? "" : `age ${r.minimum_age} and over`,
        r.through_age == null ? "" : `through age ${r.through_age}`,
        r.wait_months ? `${r.wait_months}-month wait` : "",
        r.waive_deductible ? "deductible waived" : "",
        f
          ? `${f.quantity} per ${f.months ? `${f.months} months` : f.period.replaceAll("_", " ")}${f.tooth ? " on each tooth" : ""}`
          : "",
        `${r.start} through ${r.through || "open end"}`,
      ];
    }
    return [
      matcher,
      k === "exclusions" ? (r.excluded ? "excluded" : "permitted") : benefitPaymentLabel(r),
      r.teeth?.length ? `teeth ${r.teeth.join(", ")}` : "",
      `priority ${r.priority}`,
      `${r.effective_from} through ${r.effective_through || "open end"}`,
    ];
  }
  function terms(k, value) {
    if (k === "base")
      return `${value.coverage_percent}% <small>${money(value.deductible_cents)} deductible<br>${money(value.annual_max_cents)} annual maximum</small>`;
    if (k === "fees")
      return value ? `${esc(value.name)} <small>Version #${value.id}</small>` : "Billed amount";
    if (k === "calendar")
      return `${month(value.renewal_month)} <small>Family deductible ${amount(value.family_deductible_cents)}<br>Family maximum ${amount(value.family_max_cents)}</small>`;
    if (!value.length) return "None";
    if (k === "substitutions")
      return value
        .map(
          (r) =>
            `<div class="pt-rule"><b>${esc(r.code)} · ${r.substitute ? esc(r.substitute) : "Keep original"}</b><small>${esc(r.area.replaceAll("_", " "))} · ${esc(r.effective_from)} through ${esc(r.effective_through || "open end")}</small></div>`,
        )
        .join("");
    return value
      .map(
        (r) =>
          `<div class="pt-rule"><b>${esc(r.label || r.name)}</b><small>${esc(phrase(ruleDetails(k, r)))}</small></div>`,
      )
      .join("");
  }
  function serviceCell(x) {
    const { rate, exclusion, limits, categories } = x;
    const r = rate.rule;
    const decision = exclusion.excluded
      ? "Excluded"
      : exclusion.rule
        ? "Exclusion override"
        : "No exclusion matched";
    return [
      [
        "Allowed fee",
        money(x.allowed_cents) +
          `<small>${esc(x.fee.replaceAll("_", " "))}</small>` +
          window.enamelSubstitutions.reason(x),
      ],
      ["Matching rate", r ? terms("rates", [r]) : `${rate.percent}% <small>Plan default</small>`],
      [
        "Exclusion",
        `<b>${decision}</b>${exclusion.rule ? terms("exclusions", [exclusion.rule]) : ""}`,
      ],
      ["Matching limits", terms("limits", limits)],
      ["Applicable category", terms("categories", categories)],
    ];
  }
  function comparison(out) {
    const items = out.plans,
      example = items[0].sample;
    const grid = (head, cells) =>
      `<section class="pt-compare" style="--plans:${items.length}"><h3>${esc(head)}</h3>${items.map((v, i) => `<div><strong>${esc(title(v.plan))}</strong>${cells[i]}</div>`).join("")}</section>`;
    const service = example
      ? `<h3>Example procedure</h3><p>${esc(phrase([example.code, example.tooth && "Tooth " + example.tooth, example.date, money(example.billed_cents) + " billed"]))}</p>${serviceCell(
          example,
        )
          .map(([key], index) =>
            grid(
              key,
              items.map((v) => serviceCell(v.sample)[index][1]),
            ),
          )
          .join("")}`
      : "";
    const info = grid(
      "Plan",
      items.map((v) =>
        esc(
          phrase([
            v.plan.is_medical ? "Medical" : "Dental",
            v.group?.status === "retired" ? "Closed" : "",
            v.group?.values.name,
            v.group?.values.number,
          ]),
        ),
      ),
    );
    const shared = items.some((x) => x.shared_substitutions)
      ? grid(
          "Shared substitution defaults",
          items.map((v) =>
            v.shared_substitutions
              ? terms("substitutions", v.shared_substitutions.rules)
              : "Not selected",
          ),
        )
      : "";
    const parts = Object.entries(sections)
      .map(([k, label]) =>
        grid(
          label,
          items.map(
            (v) =>
              terms(k, v.terms[k]) +
              (k === "substitutions" ? window.enamelSubstitutions.gaps(v.fee_gaps) : "") +
              (v.versions[k] ? `<small>Revision ${v.versions[k].edition}</small>` : ""),
          ),
        ),
      )
      .join("");
    return `<article class="pt-sheet"><h2>Plan comparison</h2><p>${esc(localDate())} · Shared terms only. Patient overrides, dates of coverage, usage and paid amounts may change the result. Use Benefit balances for a patient estimate.</p>${info}${service}<h3>Complete terms</h3>${parts}${shared}</article>`;
  }
  function launch(id) {
    if (!available() || !plans().length) return;
    const order = plans().map(option);
    const choices = [["", "None"], ...order];
    const pid = patientId,
      epoch = window.enamelSessionEpoch;
    const input =
      select("first", "First plan", order, id || order[0][0], "required") +
      select("second", "Second plan", choices) +
      select("third", "Third plan", choices) +
      note(
        "Optional example. Enter a procedure code and billed fee to see the matching rules for one service date.",
      ) +
      field("code", "Procedure code", "text", "", "maxlength=60") +
      field("tooth", "Tooth (optional)", "text", "", "maxlength=8") +
      field("billed", "Billed fee ($)", "number", "", "min=0 max=1000000 step=0.01") +
      field("service", "Service date", "date", localDate());
    dialog(
      "Compare plan terms",
      input,
      async (d) => {
        const ids = [d.first, d.second, d.third].filter(Boolean).map(Number);
        if (ids.length !== new Set(ids).size) throw Error("Choose distinct plans.");
        const q = { plan_ids: ids };
        if (d.code.trim() || d.billed || d.tooth.trim()) {
          if (!d.code.trim() || !d.billed || !d.service)
            throw Error("Enter a code, service date and billed fee for the example.");
          q.sample = {
            code: d.code.trim(),
            tooth: d.tooth.trim(),
            billed_cents: cents(d.billed),
            service_date: d.service,
          };
        }
        const current = $("#dialog"),
          anchor = $("#fields [name=first]");
        const out = await api("payers/terms/compare", q);
        if (
          !anchor.isConnected ||
          !current.open ||
          epoch !== window.enamelSessionEpoch ||
          pid !== patientId
        )
          return { skipReload: true };
        current.addEventListener(
          "close",
          () => {
            if (!current.open && epoch === window.enamelSessionEpoch && pid === patientId)
              paper("Plan comparison", comparison(out));
          },
          { once: true },
        );
        return { skipReload: true };
      },
      "View comparison",
      true,
    );
  }
  action("pt-compare", launch);
  const review = {
    preview: "payers/terms/preview",
    label: "Publish terms",
    report(r) {
      const count = (n, label) => n + " " + label + (n === 1 ? "" : "s");
      const affected = phrase([
        count(r.patients, "patient"),
        count(r.enrollments, "enrollment"),
        count(r.claims, "claim") + " on file",
      ]);
      return `<div data-phone-rows class="pt-summary"><h3>${esc(title(r.target))}</h3>${r.source ? `<p>Copied from ${esc(title(r.source))}</p>` : ""}<p>${esc(affected)}</p>
       ${table(
         ["Section", "Current terms", "Proposed terms"],
         r.changes.map((x) =>
           row([esc(sections[x.key]), terms(x.key, x.old), terms(x.key, x.new)]),
         ),
       )}${window.enamelSubstitutions.gaps(r.fee_gaps)}${r.shared_gaps?.length ? "<b>Shared defaults</b>" + window.enamelSubstitutions.gaps(r.shared_gaps) : ""}</div>
       ${notice("Publishing changes shared terms immediately. Recheck estimates and verification for affected members. Existing claims, personal overrides, payments and signed records stay as filed.")}
       ${r.clears.length ? check("acknowledge_clear", `Remove the current settings for ${r.clears.map((k) => sections[k]).join(", ")}.`, "required") : ""}
       ${confirm("I reviewed the current and proposed plan terms.")}`;
    },
    save: ({ changes, stamp, request_id }, d) =>
      api("payers/terms/save", {
        draft: changes,
        stamp,
        request_id,
        acknowledge_clear: !!d.acknowledge_clear,
        confirm: !!d.confirm,
      }),
  };
  function edit(id) {
    const p = plan(id);
    if (!p || !write()) return;
    const dollars = "required min=0 max=1000000 step=0.01";
    const contents =
      note(
        `Shared terms for ${title(p)}. More specific rules can override the default percentage.`,
      ) +
      field(
        "coverage",
        "Default coverage (%)",
        "number",
        p.coverage_percent,
        "required min=0 max=100 step=1",
      ) +
      field(
        "maximum",
        "Annual maximum ($)",
        "number",
        (p.annual_max_cents / 100).toFixed(2),
        dollars,
      ) +
      field(
        "deductible",
        "Deductible ($)",
        "number",
        (p.deductible_cents / 100).toFixed(2),
        dollars,
      );
    editor(
      "Edit default benefits",
      contents,
      (d) => ({
        target_id: p.id,
        base: {
          coverage_percent: Number(d.coverage),
          annual_max_cents: cents(d.maximum),
          deductible_cents: cents(d.deductible),
        },
        reason: d.reason,
      }),
      () => {},
      review,
    );
  }
  function similar(p) {
    return plans().filter((s) => s.id !== p.id && !!s.is_medical === !!p.is_medical);
  }
  function copy(id) {
    const p = plan(id);
    if (!p || !write()) return;
    const options = similar(p).map(option);
    const choices = Object.entries(sections)
      .map(([k, v]) => check("part_" + k, v))
      .join("");
    const html =
      note(
        `Replace selected terms on ${title(p)}. Copying a table replaces all of its rows. Unselected sections and shared substitution defaults stay as they are.`,
      ) +
      `<div class="wide">${select("from_plan", "Copy from", [["", "Choose another plan"], ...options], "", "required")}</div>
       <fieldset class="wide pt-parts"><legend>Shared plan terms</legend>${choices}</fieldset>` +
      note(
        "Patient-specific benefits, prior usage, group links, file settings and enrollments stay with the original record.",
      );
    editor(
      "Copy plan terms",
      html,
      (d) => {
        const keys = Object.keys(sections).filter((k) => d["part_" + k]);
        if (!keys.length) throw Error("Choose one or more sections.");
        return {
          source_id: Number(d.from_plan),
          target_id: p.id,
          sections: keys,
          reason: d.reason,
        };
      },
      () => {},
      review,
    );
  }
  function history(id) {
    if (!plan(id) || !available()) return;
    const data = rows("plan_term_changes")
      .filter((x) => x.plan_id === Number(id))
      .reverse();
    const events = data
      .map(
        (
          x,
        ) => `<section class="work-event"><h3>${esc(x.sections.map((k) => sections[k]).join(", "))}</h3>
     ${facts({ Published: new Date(x.created_at).toLocaleString(), Staff: x.recorded_by?.name, Source: x.from_id ? `#${x.from_id} · ${x.source_plan}` : "Default benefits", Reason: x.reason, Patients: x.patients, "Claims on file": x.claims, Cleared: x.clears.map((k) => sections[k]).join(", ") })}
     ${x.sections.includes("base") ? `<p>Previous</p>${terms("base", x.before)}<p>Published</p>${terms("base", x.after)}` : ""}
     ${x.versions.map((v) => `<p>${esc(sections[v.key])} · ${v.assignment_id ? `assignment #${v.assignment_id}` : `revision record #${v.id}`}${v.previous_id ? ` · replaced #${v.previous_id}` : ""}${v.copied_from ? ` · source #${v.copied_from}` : ""}</p>`).join("")}</section>`,
      )
      .join("");
    paper(
      "Plan term changes",
      `<article><h2>${esc(title(plan(id)))}</h2><p>Default benefit edits and table copies published from the payer directory.</p>${events}</article>`,
    );
  }
  action("pt-copy", copy);
  action("pt-edit", edit);
  action("pt-history", history);
  function compareButton(id) {
    return available() && plans().length ? b("Compare plans", `pt-compare:${id || ""}`) : "";
  }
  function controls(p) {
    const canEdit = write();
    return actions(
      compareButton(p.id),
      canEdit ? b("Edit default benefits", `pt-edit:${p.id}`) : "",
      canEdit && similar(p).length ? b("Copy plan terms", `pt-copy:${p.id}`) : "",
      rows("plan_term_changes").some((x) => x.plan_id === p.id)
        ? b("Term history", `pt-history:${p.id}`)
        : "",
    );
  }
  window.enamelPlanTerms = { controls, compareButton };
})();
