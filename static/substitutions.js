"use strict";
(() => {
  const {
    records,
    byId: get,
    role,
    button: b,
    action,
    dialog,
    actions,
    check,
    select,
    notice,
    requestId,
  } = workspace;
  const areas = {
    all: "All sites",
    posterior: "Posterior",
    molar: "Molar",
    second_molar: "Second molar",
  };
  const entries = (p) =>
    records("benefit_substitution_versions")
      .filter((x) => (p.id === 0 ? x.scope === "practice" : x.plan_id === p.id))
      .reverse();
  const writable = () =>
    role("admin", "billing") && !state.my_permissions?.blocked?.some((x) => x.key === "insurance");
  const where = (p) => `${p.carrier} · ${p.plan_name}`;
  const tableName = (p) => get("fee_schedule_versions", p.fee_schedule_version_id);
  const feeText = (p) => {
    const f = tableName(p);
    return f ? `${f.name} · Revision ${f.revision}` : "No allowed fee schedule assigned";
  };

  const practice = { id: 0 };
  const global = () => entries(practice)[0];
  const fallback = (p) => (!p.is_medical && global()?.plan_ids.includes(p.id) ? global() : null);
  const dentalPlans = () =>
    records("insurance_plans")
      .filter((p) => !p.is_medical)
      .sort((a, b) => where(a).localeCompare(where(b)));
  const display = (p) => `${where(p)} · #${p.id}`;
  function participation(previous) {
    const selected = new Set(previous?.plan_ids || []);
    return `<fieldset class="bs-plan-select"><legend>Use these defaults on selected dental plans</legend>
         <p>Plan-specific rules take priority. New plans stay outside this list until you add them. Removing a plan leaves its own rules in place.</p>
         ${field("bs_find", "Find a dental plan", "search", "", "autocomplete=off")}
         <div class="bs-options">${
           dentalPlans()
             .map(
               (p) =>
                 `<label><input type="checkbox" name="bs_p${p.id}" data-bs-plan="${p.id}"${selected.has(p.id) ? " checked" : ""}><span>${esc(display(p))}<small>${esc(feeText(p))}</small></span></label>`,
             )
             .join("") || "<p>Create a dental plan first.</p>"
         }</div>
         <small data-bs-count aria-live="polite"></small>
       </fieldset>`;
  }
  function impact(r) {
    if (!r?.impact?.length) return "";
    const title = {
      add: "Added",
      remove: "Removed",
      revise: "Rules changed",
      unchanged: "Unchanged",
    };
    return `<h4>Dental plans · ${r.plan_ids.length} selected, ${r.affected.length} affected</h4>${table(
      ["Plan", "Change", "Plan rules", "Price check"],
      r.impact.map((x) =>
        row([
          `<b>${esc(x.carrier)}</b><small>${esc(x.name)} · #${x.id}</small>`,
          title[x.status],
          x.local_id ? `Edition record #${x.local_id}` : "None",
          x.status === "remove"
            ? "—"
            : x.gap_count
              ? `<small class="bs-outcome warning">${x.gap_count} with missing prices · ${esc(x.first_gap.substitute)} on ${esc(x.first_gap.missing_from)}</small>`
              : "All dates priced",
        ]),
      ),
    )}<p class="muted">Price checks cover every shared rule. A matching plan rule takes priority for an individual service.</p>`;
  }
  function tools() {
    const prev = global();
    if (!prev && !writable()) return "";
    return `<div class="bs-shared">${prev ? `<span>Shared substitutions · ${prev.rules.length} rules · ${prev.plan_ids.length} plans</span>${b("Shared history", "bs-history")}` : ""}${writable() ? b("Shared substitutions", "bs-shared") : ""}</div>`;
  }
  action("bs-history", () => {
    const versions = entries(practice);
    workspace.paper(
      "Shared substitution history",
      `<article data-phone-rows><h2>Shared substitutions</h2>${versions.map((v) => `<section class="work-event"><h3>Edition ${v.edition} · ${esc(v.recorded_by?.name)}</h3><p>${esc(new Date(v.created_at).toLocaleString())} · ${esc(v.source)}</p>${summary(v.rules)}${impact(v)}</section>`).join("")}</article>`,
    );
  });
  function inherited(p) {
    const v = fallback(p);
    if (!v) return "";
    return `<h4>Shared defaults · Edition ${v.edition}</h4><p>Used only when no plan rule matches this service, tooth and date.</p>${summary(v.rules)}`;
  }
  action("bs-shared", () => open(0, true));
  function reason(fee) {
    const change = fee?.substitution;
    if (!change) return "";
    const code = change.rule.substitute;
    const detail = {
      original: "Keep the original allowance",
      missing: `No dated fee for ${code} · Check this rule`,
      no_reduction: `${code} does not lower the allowance`,
      manual: `Manual allowance used instead of ${code || "the original fee"}`,
      applied: `${code} reduces the estimate basis by ${money(change.reduction_cents)}`,
    }[change.outcome];
    return `<small class="bs-outcome${change.outcome === "missing" ? " warning" : ""}">${change.scope === "practice" ? "Shared · " : ""}${esc(areas[change.rule.area])} · ${money(change.original_cents)} originally · ${esc(detail)}</small>`;
  }
  function gaps(items) {
    if (!items?.length) return "";
    return `<div class="bs-gaps"><b>Missing substitute prices · ${items.length}</b><p>Office projections that use a missing price will need review. The first unpriced date is shown for each rule.</p><ul>${items.map((x) => `<li>${esc(x.code)} · ${esc(areas[x.area])} · ${esc(x.substitute)} on ${esc(x.missing_from)}</li>`).join("")}</ul></div>`;
  }
  function summary(rules) {
    if (!rules?.length) return "<p>No substitution rules in this table.</p>";
    return table(
      ["Service", "Applies to", "Estimate with", "Effective"],
      rules.map((r) =>
        row([
          `<b>${esc(r.code)}</b>`,
          areas[r.area],
          r.substitute ? esc(r.substitute) : "Keep original",
          `${esc(r.effective_from)}${r.effective_through ? " – " + esc(r.effective_through) : " onward"}`,
        ]),
      ),
    );
  }
  function manage(p) {
    const versions = entries(p),
      current = versions[0];
    const history = versions
      .map(
        (v) =>
          `<div class="work-event"><b>Edition ${v.edition}</b> · ${esc(v.recorded_by?.name)} · ${esc(new Date(v.created_at).toLocaleString())}<p>${esc(v.source)}</p>${summary(v.rules)}</div>`,
      )
      .join("");
    return (
      "<div class=bs-sheet>" +
      panel(
        "Alternate benefits",
        `<div class="body"><p>${esc(feeText(p))}${current ? ` · Rule edition ${current.edition}` : ""}</p>
    ${notice("A substitution can lower the amount used to estimate insurance payment. It will never replace the service in the chart, reduce a billed fee or post a write-off.")}
    ${summary(current?.rules)}${inherited(p)}
    ${history ? `<details class="work-details"><summary>Substitution history (${versions.length})</summary>${history}</details>` : ""}</div>`,
        actions(
          b("Test allowance", `bs-test:${p.id}`),
          writable() ? b("Edit substitutions", `bs-edit:${p.id}`, "") : "",
        ),
      ) +
      "</div>"
    );
  }
  function rule(k, data = {}) {
    return `<fieldset class="bs-rule" data-line="${k}"><legend>Allowance rule</legend>
        ${field("bsc" + k, "Charted code", "text", data.code || "", 'required maxlength=24 list="bs-codes" autocomplete="off"')}
        ${select("bsa" + k, "Tooth group", Object.entries(areas), data.area || "all")}
        ${field("bst" + k, "Substitute code", "text", data.substitute || "", 'maxlength=24 list="bs-codes" autocomplete="off" required')}
        ${check("bso" + k, "Keep original allowance", data.substitute === null ? "checked" : "")}
        ${field("bsf" + k, "Effective from", "date", data.effective_from || localDate(), "required")}
        ${field("bse" + k, "Through (optional)", "date", data.effective_through || "")}
        <button type="button" class="secondary" data-bs-remove>Remove rule</button>
     </fieldset>`;
  }
  function sampleLine(title, fee) {
    return `<div><small>${title}</small><strong>${money(fee.allowed_cents)}</strong>${reason(fee) || "<small>No matching substitution</small>"}</div>`;
  }
  function preview(result, edit) {
    const sample = result.sample;
    return (
      impact(result) +
      gaps(result.fee_gaps) +
      (sample
        ? `<h4>${esc(sample.code)}${sample.tooth ? " · Tooth " + esc(sample.tooth) : ""} · ${esc(sample.service_date)}</h4><div class="bs-amounts"><div><small>Billed</small><strong>${money(sample.billed_cents)}</strong></div>${sampleLine("Current allowance", sample.current)}${edit ? sampleLine("Proposed allowance", sample.proposed) : ""}</div><p>Before deductible, coinsurance, exclusions and benefit limits.</p>`
        : "") +
      (edit
        ? `<h4>Proposed rules · ${result.rules.length}</h4>${summary(result.rules)}${!result.changed ? notice("No changes to these rules.") : check("bs_confirm", "I reviewed the complete table and verified the source.", "required")}`
        : "")
    );
  }
  function open(id, edit) {
    const shared = id === 0,
      p = shared ? practice : get("insurance_plans", id);
    if (!p || (edit && !writable())) throw Error("Review the selected plan and your permissions.");
    const prev = entries(p)[0],
      rules = prev?.rules || [],
      req = requestId(),
      epoch = window.enamelSessionEpoch;
    const schedule = tableName(p);
    const codes = new Set(
      [
        ...(schedule?.fees || []).map((x) => x.code),
        ...records("procedure_catalog_versions").map((x) => x.code),
      ].filter(Boolean),
    );
    let next = rules.length,
      generation = 0,
      proof = null;
    const metric = rules[0]?.code || Array.from(codes)[0] || "";
    dialog(
      shared
        ? "Shared substitutions"
        : `${edit ? "Edit substitutions" : "Test allowance"} · ${where(p)}`,
      `<div id="bs-editor" class="wide" data-phone-rows>${shared ? participation(prev) : `<p>${esc(feeText(p))}</p>${inherited(p)}`}
        <datalist id="bs-codes">${[...codes]
          .sort()
          .map((s) => `<option value="${esc(s)}"></option>`)
          .join("")}</datalist>
        ${notice("For the same charted code, the most specific group applies first. Second molar takes priority over molar, then posterior, then all sites. A missing fee retains the original allowance and needs review.")}
        ${
          edit
            ? `<div id="bs-lines">${rules.map((r, i) => rule(i, r)).join("")}</div>
         <div class="bs-add"><button class="secondary" type="button" data-bs-add>Add substitution</button><small>${shared ? "Uncheck all plans and remove every rule to retire the shared table." : "Remove all plan rules to use the shared defaults where available."} Earlier editions stay in history.</small></div>
         ${field("bs_source", "Source or reason", "text", "", "required maxlength=500")}${shared ? "" : check("bs_sample", "Test a sample service")}`
            : ""
        }
        <fieldset class="bs-rule" id="bs-sample"><legend>Sample service</legend>
          ${field("bs_code", "Service code", "text", metric, 'required list="bs-codes" maxlength=24 autocomplete="off"')}
          ${field("bs_tooth", "Tooth (optional)", "text", "", 'maxlength=3 placeholder="e.g. 2"')}
          ${field("bs_date", "Service date", "date", localDate(), "required")}
          ${field("bs_fee", "Billed fee ($)", "number", "", "required step=0.01 min=0 max=1000000")}
        </fieldset>
        <div class="bs-add"><button type="button" class="secondary" data-bs-review>${edit ? "Review changes" : "Check allowance"}</button></div>
        <div id="bs-proof" aria-live="polite"></div>
        </div>`,
      async (d) => {
        if (!edit) return { skipReload: true };
        if (!proof?.changed || !d.bs_confirm)
          throw Error("Review and confirm the current substitution rules first.");
        await api("benefits/substitutions/save", {
          selection: read(),
          digest: proof.digest,
          source: d.bs_source.trim(),
          confirm: true,
          request_id: req,
        });
      },
      edit ? "Publish rules" : "Done",
      true,
    );
    const root = $("#bs-editor"),
      sample = $("#bs-sample"),
      lines = $("#bs-lines"),
      out = $("#bs-proof"),
      box = $("#form").elements;
    // The read-only dialog can close without a sample. Validate required
    // fields only when the operator requests a calculation there.
    if (!edit) for (const input of sample.querySelectorAll("[required]")) input.required = false;
    function reset() {
      generation++;
      proof = null;
      out.replaceChildren();
      $("#form-error").textContent = "";
      sample.hidden = sample.disabled = shared || (!!edit && !box.bs_sample.checked);
      if (shared) filterPlans();
      for (const node of lines?.children || []) {
        const k = node.dataset.line;
        box["bst" + k].disabled = box["bso" + k].checked;
      }
    }

    const chosen = () =>
      Array.from(root.querySelectorAll("[data-bs-plan]:checked"), (x) => +x.dataset.bsPlan);
    function filterPlans() {
      const q = box.bs_find.value.trim().toLowerCase();
      let count = 0;
      for (const node of root.querySelectorAll("[data-bs-plan]")) {
        const label = node.closest("label");
        label.hidden = !label.textContent.toLowerCase().includes(q);
        if (!label.hidden) count++;
      }
      root.querySelector("[data-bs-count]").textContent =
        `${chosen().length} selected across all plans · ${count} shown`;
    }
    function read() {
      const v = (name) => box[name].value.trim();
      return {
        ...(shared
          ? { scope: "practice", plan_ids: chosen() }
          : { plan_id: p.id, expected_plan: p }),
        previous_id: prev?.id ?? null,
        rules: edit
          ? Array.from(lines.children, (node) => {
              const k = node.dataset.line;
              return {
                code: v("bsc" + k),
                area: v("bsa" + k),
                substitute: box["bso" + k].checked ? null : v("bst" + k),
                effective_from: v("bsf" + k),
                effective_through: v("bse" + k) || null,
              };
            })
          : rules,
        ...(shared
          ? {}
          : {
              sample: sample.disabled
                ? null
                : {
                    code: v("bs_code"),
                    tooth: v("bs_tooth"),
                    service_date: v("bs_date"),
                    billed_cents: workspace.cents(v("bs_fee")),
                  },
            }),
      };
    }
    root.addEventListener("input", (e) => {
      if (e.target.name === "bs_find") filterPlans();
      else if (e.target.name !== "bs_confirm") reset();
    });
    root.addEventListener("click", async (e) => {
      const target = e.target.closest("button");
      if (!target) return;
      if (target.hasAttribute("data-bs-add")) {
        if (lines.children.length >= 200) {
          $("#form-error").textContent = "Use up to 200 rules.";
          return;
        }
        lines.insertAdjacentHTML("beforeend", rule(next++));
        reset();
        lines.lastElementChild.querySelector("input").focus();
      } else if (target.hasAttribute("data-bs-remove")) {
        target.closest("fieldset").remove();
        reset();
      } else if (target.hasAttribute("data-bs-review")) {
        reset();
        if (!$("#form").reportValidity()) return;
        if (!edit && [box.bs_code, box.bs_date, box.bs_fee].some((x) => !x.value.trim())) {
          $("#form-error").textContent = "Enter a service, date and billed fee for the sample.";
          return;
        }
        const ticket = generation,
          active = () =>
            ticket === generation &&
            root.isConnected &&
            $("#dialog").open &&
            epoch === window.enamelSessionEpoch;
        target.disabled = true;
        try {
          const result = await api("benefits/substitutions/check", read());
          if (!active()) return;
          proof = result;
          out.innerHTML = preview(result, edit);
          out.scrollIntoView({ block: "nearest" });
        } catch (err) {
          if (active()) $("#form-error").textContent = err.message;
        } finally {
          target.disabled = false;
        }
      }
    });
    reset();
  }
  action("bs-test", (id) => open(+id, false));
  action("bs-edit", (id) => open(+id, true));
  window.enamelSubstitutions = { manage, reason, gaps, tools };
})();
