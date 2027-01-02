"use strict";
(() => {
  const {
    role,
    records,
    dialog,
    action,
    actions,
    button: b,
    requestId,
    confirm,
    note,
    notice,
    select,
    section,
  } = workspace;
  const { find } = window.enamelSurgery;
  const { extensions, editable } = window.enamelSurgery.timeline;
  const { edit, types, help, units, gasUnits } = extensions.administration;
  const canRead = () => role("admin", "clinician", "read_only");
  const admin = () => role("admin");
  const title = "Surgical panels";
  const all = () => (canRead() ? records("surgery_panel_versions") : []);
  const key = (r) => r.panel_id ?? r.id;
  const latest = () =>
    [...new Map(all().map((r) => [key(r), r])).values()].sort(
      (a, b) => Number(b.active) - Number(a.active) || a.title.localeCompare(b.title),
    );
  const get = (id) => {
    const r = latest().find((p) => p.id === Number(id));
    if (!r) throw Error("This panel changed. Review the latest version.");
    return r;
  };
  function contents(p, c) {
    const columns = ["Agent", "Formulation", "Route", "Unit"];
    if (c) columns.push("Action");
    return table(
      columns,
      p.rows.map((r, i) => {
        const cells = [
          `<b>${esc(r.name)}</b><br><small>${esc(types[r.category])}</small>`,
          esc(r.formulation || "—"),
          esc(r.route),
          esc(r.unit),
        ];
        if (c) cells.push(b("Use details", `surgery-pick-agent:${c.id}:${p.id}:${i}`));
        return row(cells);
      }),
    );
  }
  function card(p) {
    const history = all()
      .filter((r) => key(r) === key(p))
      .reverse();
    return panel(
      `${esc(p.title)} · v${p.version}${p.active ? "" : " · Retired"}`,
      `<div class="surgery-agents">${contents(p)}<details><summary>Version history · ${history.length}</summary>${history
        .map(
          (
            r,
          ) => `<details class="surgery-entry"><summary>v${r.version} · ${esc(r.action)} · ${esc(r.recorded_by.name)} · ${esc(new Date(r.created_at).toLocaleDateString())}</summary>
    <p>${esc(r.title)} · ${esc(r.reason || "Initial version")}</p>${contents(r)}</details>`,
        )
        .join("")}</details></div>`,
      admin()
        ? actions(
            p.active ? b("Revise", `panel-revise:${p.id}`) : "",
            b("Duplicate", `panel-duplicate:${p.id}`),
            b(p.active ? "Retire" : "Restore", `panel-status:${p.id}`),
          )
        : "",
    );
  }
  function draw() {
    const panels = latest();
    return (
      toolbar(
        title,
        "Agent identification, recording units and practice questions for patient departure",
        admin() ? b("New surgical panel", "panel-create", "") : "",
      ) +
      (extensions.disposition?.setup?.() || "") +
      (panels.length
        ? panels.map(card).join("")
        : notice(
            "No panels yet. An administrator can list recorded formulations, routes and units here. Each visit requires independent entry of the actual amount and time.",
          ))
    );
  }
  section("Manage", "Practice setup", title, draw, canRead);
  const unitsFor = (category) => [["", "Choose unit"], ...(category === "gas" ? gasUnits : units)];
  let index = 0;
  function fieldset(r = {}) {
    const i = ++index;
    return `<fieldset class="surgery-map surgery-panel-field" data-line="${i}"><legend>Agent details</legend>${select("category_" + i, "Category", Object.entries(types), r.category || "medication", "required data-panel-type")}
    ${field("name_" + i, "Agent name", "text", r.name || "", "required maxlength=150")}
    ${field("formulation_" + i, "Formulation or concentration", "text", r.formulation || "", "data-panel-prep maxlength=200 " + (r.category === "gas" ? "" : "required"))}
    ${field("route_" + i, "Route", "text", r.route || "", "required maxlength=120")}
    <div class="surgery-panel-unit">${select("unit_" + i, "Recorded unit", unitsFor(r.category), r.unit || "", "required")}</div>
    ${actions(b("Move up", `panel-up:${i}`), b("Remove", `panel-remove:${i}`))}</fieldset>`;
  }
  const list = () => [...document.querySelectorAll("#surgery-panel-rows [data-line]")];
  function editor(p, duplicate = false) {
    if (!admin()) return;
    const revision = p && !duplicate;
    const request_id = requestId();
    dialog(
      revision
        ? "Revise surgical panel"
        : duplicate
          ? "Duplicate surgical panel"
          : "New surgical panel",
      note(
        "List identification details only. Amounts, settings, rates, times and instructions are entered separately in the visit record.",
      ) +
        field("title", "Panel name", "text", revision ? p.title : "", "required maxlength=120") +
        (revision
          ? field("reason", "Reason for revision", "text", "", "required maxlength=1000")
          : "") +
        `<div id="surgery-panel-rows" class="wide">${(p?.rows || [{}]).map(fieldset).join("")}</div>
      <div class="wide">${b("Add agent", "panel-add")}</div>` +
        confirm(
          "I checked the recorded names, formulations, routes and units. Publish this version.",
        ),
      async (d) => {
        const rows = list().map((el) =>
          Object.fromEntries(
            ["name", "category", "route", "formulation", "unit"].map((k) => [
              k,
              d[`${k}_${el.dataset.line}`],
            ]),
          ),
        );
        await api("surgery/panels", {
          request_id,
          action: "publish",
          previous_id: revision ? p.id : null,
          confirm: !!d.confirm,
          reason: d.reason || "",
          title: d.title,
          rows,
        });
      },
      "Publish panel",
      true,
    );
    $("#surgery-panel-rows").addEventListener("change", (e) => {
      if (!e.target.matches("[data-panel-type]")) return;
      const el = e.target.closest("fieldset");
      el.querySelector("[data-panel-prep]").required = e.target.value !== "gas";
      el.querySelector(".surgery-panel-unit").innerHTML = select(
        "unit_" + el.dataset.line,
        "Recorded unit",
        unitsFor(e.target.value),
        "",
        "required",
      );
    });
  }
  action("panel-create", () => editor());
  action("panel-revise", (id) => editor(get(id)));
  action("panel-duplicate", (id) => editor(get(id), true));
  action("panel-add", () => {
    if (list().length >= 32) throw Error("Use up to 32 agents per panel.");
    $("#surgery-panel-rows").insertAdjacentHTML("beforeend", fieldset());
    list().at(-1).querySelector("select").focus();
  });
  action("panel-up", (id) => {
    const el = list().find((r) => r.dataset.line === id);
    el?.previousElementSibling?.before(el);
  });
  action("panel-remove", (id) => {
    if (list().length <= 1) throw Error("Keep at least one agent on the panel.");
    list()
      .find((r) => r.dataset.line === id)
      ?.remove();
  });
  action("panel-status", (id) => {
    const p = get(id);
    const request_id = requestId(),
      operation = p.active ? "Retire" : "Restore";
    dialog(
      `${operation} panel`,
      note(`${p.title} · Previous administration records stay unchanged.`) +
        field("reason", "Reason", "textarea", "", "required maxlength=1000") +
        confirm(`${operation} this panel for new visits.`),
      async (d) =>
        api("surgery/panels", {
          request_id,
          previous_id: p.id,
          reason: d.reason,
          confirm: !!d.confirm,
          action: p.active ? "retire" : "restore",
        }),
      operation,
    );
  });
  help.tools = (c) =>
    latest().some((p) => p.active) ? b("Choose from panel", `surgery-select-panel:${c.id}`) : "";
  action("surgery-select-panel", (id) => {
    const c = find(id);
    if (!c || !editable(c)) return;
    dialog(
      "Use panel details",
      note("Choose one agent. Record the actual amount and time separately.") +
        latest()
          .filter((p) => p.active)
          .map(
            (p) =>
              `<section class="wide"><h3>${esc(p.title)} · v${p.version}</h3>${contents(p, c)}</section>`,
          )
          .join(""),
      () => ({ skipReload: true }),
      "Close panels",
      true,
    );
  });
  action("surgery-pick-agent", (id, version, position) => {
    const c = find(id),
      p = get(version),
      i = Number(position);
    if (!c || !editable(c) || !p.active || !p.rows[i]) return;
    edit(c, null, null, {
      agent: p.rows[i],
      reference: { panel: { version_id: p.id, position: i + 1 } },
      label: `From ${p.title} · v${p.version}. Verify the agent, route, formulation and unit before signing.`,
    });
  });
})();
