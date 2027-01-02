"use strict";
(() => {
  const {
    role,
    byId: get,
    records: rows,
    action,
    button: b,
    actions,
    check,
    dialog,
    requestId,
    notice,
  } = workspace;
  let selected = 0;
  const history = (id) =>
    rows("benefit_contract_versions")
      .filter((x) => x.plan_id === id)
      .reverse();
  const plan = (id) => get("insurance_plans", id);
  const schedule = (id) => get("fee_schedule_versions", id);
  const title = (p) => `${p.carrier} · ${p.plan_name}`;
  const version = (id) => {
    const f = schedule(id);
    return f ? `${f.name} · Revision ${f.revision}` : "No fee schedule assigned";
  };
  const write = () =>
    role("admin", "billing") && !state.my_permissions?.blocked?.some((x) => x.key === "insurance");
  const labels = {
    include_substitutions: "Alternate benefits",
    include_exclusions: "Excluded services",
    include_zero_rate: "Zero percent coverage",
    include_limits: "Services outside plan limits",
  };
  function line(l) {
    const x = l.contract;
    if (!x) return "";
    const phrases = {
      changed_schedule: "Review the changed contract fee schedule",
      missing_fee: "Missing contract fee for the original service",
      excluded: "Excluded service outside contract",
      limited: "Outside contract limits",
      zero_rate: "Zero coverage outside contract",
      alternate: "Alternate benefit outside contract",
      no_difference: "No difference from the contracted fee",
      applied: `Est. reduction ${money(x.reduction_cents)} · Contract fee ${money(x.original_allowed_cents)}`,
    };
    return `<small class="bc-line${x.review_needed ? " bc-alert" : ""}">${esc(phrases[x.status] || "Check contract terms")}</small>`;
  }
  const options = (x) =>
    Object.entries(labels)
      .filter(([k]) => x[k])
      .map(([, v]) => v)
      .join(", ");
  function list(periods) {
    if (!periods?.length) return "<p>No estimated contractual reductions.</p>";
    return table(
      ["Effective from", "Through", "Also include"],
      periods.map((p) =>
        row([esc(p.start), esc(p.through || "Open end"), esc(options(p) || "No exceptions")]),
      ),
    );
  }
  function view() {
    const p = plan(selected);
    if (!p) return '<div id="bc-plan"></div>';
    const events = history(p.id),
      current = events[0];
    const changed =
      current?.periods.length && p.fee_schedule_version_id !== current.schedule_version_id;
    const historyText = events
      .map(
        (v) =>
          `<div class="work-event"><b>Edition ${v.edition}</b> · ${esc(new Date(v.created_at).toLocaleString())} · ${esc(v.recorded_by?.name)}<p>${esc(version(v.schedule_version_id))}</p><p>${esc(v.source)}</p>${list(v.periods)}</div>`,
      )
      .join("");
    return `<div id="bc-plan">${panel(
      `Contract reductions · ${esc(title(p))}`,
      `<div class="body"><p><b>${esc(version(p.fee_schedule_version_id))}</b>${current ? " · Contract edition " + current.edition : ""}</p>
        ${changed ? '<p class="bc-alert">The allowed fee schedule changed. Review these periods against the new assignment before releasing another affected estimate.</p>' : ""}
        ${notice("The estimated reduction is the amount by which the billed fee exceeds the contracted fee for the original service. Recording terms alone creates no adjustment.")}
        ${list(current?.periods)}
        ${historyText ? `<details class="work-details"><summary>Contract history (${events.length})</summary>${historyText}</details>` : ""}</div>`,
      actions(
        write() ? b("Edit contract", `bc-edit:${p.id}`, "") : "",
        b("Close contract", "bc-close"),
      ),
    )}</div>`;
  }
  function select(id) {
    selected = id;
    const el = $("#bc-plan");
    if (!el) return;
    el.outerHTML = view();
    if (id) $("#bc-plan").scrollIntoView({ block: "start" });
  }
  action("bc-open", (id) => select(+id));
  action("bc-close", () => select(0));
  const button = (p) => b("Contract reductions", `bc-open:${p.id}`);
  function block(k, values = {}) {
    return `<fieldset class="bc-period" data-i="${k}"><legend>Contract period</legend>
       <div class="bc-dates">${field("cs" + k, "Effective from", "date", values.start || localDate(), "required")}
       ${field("ce" + k, "Through (optional)", "date", values.through || "")}</div>
       <b>Also estimate a reduction for</b>
       <div class="bc-choices">${Object.entries(labels)
         .map(([key, label]) => check(key + k, label, values[key] ? "checked" : ""))
         .join("")}</div>
       <button type="button" class="secondary" data-bc-remove>Remove period</button></fieldset>`;
  }
  function result(r) {
    return `<h4>Proposed terms · ${r.enrollments} enrollment${r.enrollments === 1 ? "" : "s"}</h4>
     ${list(r.periods)}
     ${r.changed ? check("c_review", "I reviewed the covered periods and exceptions against this fee schedule.", "required") : notice("These terms are unchanged.")}`;
  }
  action("bc-edit", (id) => {
    const p = plan(+id);
    if (!write() || !p || p.id !== selected)
      throw Error("Select the current plan before editing contract terms.");
    const prev = history(p.id)[0],
      periods = prev ? prev.periods : [{}],
      request = requestId(),
      epoch = window.enamelSessionEpoch;
    let next = periods.length,
      preview = null,
      serial = 0;
    dialog(
      "Edit contract · " + title(p),
      `<div id="bc-editor" data-phone-rows class="wide">
       <p>${esc(version(p.fee_schedule_version_id))}</p>
       ${notice("Enter the dates when the contracted fee applies to covered services. Check an exception only when the contract provides for it. A reduction for a substitute still uses the original service’s price.")}
       <div id="bc-periods">${periods.map((r, i) => block(i, r)).join("")}</div>
       <div class="bc-actions"><button type="button" class="secondary" data-bc-add>Add period</button><small>Remove all periods to stop estimating reductions. Prior versions stay in history.</small></div>
       ${field("c_source", "Source or reason", "text", "", "required maxlength=500")}
       <div class="bc-actions"><button type="button" class="secondary" data-bc-review>Review contract</button></div>
       <div id="bc-check" aria-live="polite"></div></div>`,
      async (d) => {
        if (!preview?.changed || !d.c_review)
          throw Error("Review and confirm the complete contract first.");
        await api("benefits/contracts/save", {
          selection: read(),
          digest: preview.digest,
          confirm: true,
          source: d.c_source,
          request_id: request,
        });
      },
      "Publish contract",
      true,
    );
    const root = $("#bc-editor"),
      out = $("#bc-check"),
      items = $("#bc-periods"),
      box = $("#form").elements;
    function read() {
      return {
        plan_id: p.id,
        previous_id: prev?.id ?? null,
        expected_plan: p,
        periods: Array.from(items.children, (node) => {
          const i = node.dataset.i;
          return {
            start: box["cs" + i].value,
            through: box["ce" + i].value || null,
            ...Object.fromEntries(Object.keys(labels).map((k) => [k, box[k + i].checked])),
          };
        }),
      };
    }
    function reset() {
      serial++;
      preview = null;
      out.replaceChildren();
      $("#form-error").textContent = "";
    }
    root.addEventListener("input", (e) => {
      if (e.target.name !== "c_review") reset();
    });
    root.addEventListener("click", async (e) => {
      const target = e.target.closest("button");
      if (!target) return;
      if (target.hasAttribute("data-bc-add")) {
        if (items.children.length >= 50) {
          $("#form-error").textContent = "Use up to fifty periods.";
          return;
        }
        items.insertAdjacentHTML("beforeend", block(next++));
        reset();
        items.lastElementChild.querySelector("input").focus();
      } else if (target.hasAttribute("data-bc-remove")) {
        target.closest("fieldset").remove();
        reset();
      } else if (target.hasAttribute("data-bc-review")) {
        reset();
        if (!$("#form").reportValidity()) return;
        const ticket = serial,
          live = () =>
            serial === ticket &&
            root.isConnected &&
            $("#dialog").open &&
            epoch === window.enamelSessionEpoch;
        target.disabled = true;
        try {
          const r = await api("benefits/contracts/check", read());
          if (!live()) return;
          preview = r;
          out.innerHTML = result(r);
          out.scrollIntoView({ block: "nearest" });
        } catch (err) {
          if (live()) $("#form-error").textContent = err.message;
        } finally {
          target.disabled = false;
        }
      }
    });
  });
  window.addEventListener("enamel-logout", () => (selected = 0));
  window.enamelContracts = { view, button, line };
})();
