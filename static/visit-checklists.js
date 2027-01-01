"use strict";
(() => {
  const {
    section,
    role,
    records,
    action,
    button: b,
    dialog,
    byId,
    select,
    confirm,
    notice,
    actions,
    requestId,
  } = workspace;
  const area = { desk: "Front desk", coverage: "Coverage", care: "Clinical", account: "Billing" },
    kind = "preparation_rules";
  const title = "Visit checklists";
  const root = (e) => e.root_id || e.id;
  function versions() {
    const groups = new Map();
    for (const e of records(kind)) {
      const id = root(e);
      if (!groups.has(id)) groups.set(id, []);
      groups.get(id).push(e);
    }
    return Array.from(groups.values()).reverse();
  }
  const visitName = (def) =>
    def.visit_type_id
      ? byId("visit_types", def.visit_type_id)?.name || def.visit_type
      : "All visits";
  const period = (n) => (n ? `${n} calendar day${n === 1 ? "" : "s"} before` : "Visit date");
  const edit = () => role("admin");
  function lines(items) {
    return items.length
      ? table(
          ["Checklist item", "Visit type", "Team", "Due", ""],
          items.map((history) => {
            const e = history.at(-1),
              d = e.definition;
            const available = !d.visit_type_id || byId("visit_types", d.visit_type_id)?.active;
            const retired = e.status === "retired";
            const controls = edit()
              ? actions(
                  available ? b(retired ? "Restore" : "Revise", `vr-edit:${e.id}`) : "",
                  b("Copy", `vr-edit:${e.id}:copy`),
                  retired ? "" : b("Retire", `vr-retire:${e.id}`),
                )
              : "";
            const details = history
              .slice()
              .reverse()
              .map(
                (old) =>
                  `<div class="work-event"><b>${esc(old.status)} · Version ${old.version}</b><small>${esc(date(old.created_at))} · ${esc(old.recorded_by.name)}</small><p>${esc(old.definition.label)} · ${esc(period(old.definition.lead_days))}</p><p>${esc(old.definition.instruction)}</p>${old.reason ? `<p>${esc(old.reason)}</p>` : ""}</div>`,
              )
              .join("");
            return row([
              `<b>${esc(d.label)}</b><p>${esc(d.instruction)}</p><details><summary>Version ${e.version}</summary>${details}</details>`,
              esc(visitName(d)) + (available ? "" : "<small>Inactive type</small>"),
              esc(area[d.area]),
              esc(period(d.lead_days)),
              controls,
            ]);
          }),
        )
      : notice("No checklist items here.");
  }
  function draw() {
    const items = versions();
    return (
      toolbar(
        title,
        "Add manual steps to the standard preparation checks. Keep patient details out of shared instructions.",
        actions(
          b("View preparation", `jump:Schedule:${patientId}:Visit preparation`),
          edit() ? b("New checklist item", "vr-edit", "") : "",
        ),
      ) +
      panel("Active steps", lines(items.filter((list) => list.at(-1).status === "active"))) +
      panel("Retired steps", lines(items.filter((list) => list.at(-1).status === "retired")))
    );
  }
  section("Manage", "Practice setup", title, draw, () => role("admin", "read_only"));
  const previous = (old) => ({ previous_id: old?.id || null, root_id: old ? root(old) : null });
  action("vr-edit", (id, copy) => {
    const src = id ? byId(kind, id) : null,
      editing = src && !copy ? src : null;
    const d = src?.definition || {},
      choices = records("visit_types").filter((t) => t.active),
      req = requestId();
    const heading = editing
      ? editing.status === "active"
        ? "Revise item"
        : "Restore item"
      : "New checklist item";
    const kindId = d.visit_type_id && choices.find((t) => t.id === d.visit_type_id)?.id;
    dialog(
      heading,
      field("heading", "Item title", "text", d.label || "", "required maxlength=72") +
        field(
          "lead",
          "Calendar days before visit",
          "number",
          d.lead_days ?? 0,
          "required min=0 max=90 step=1",
        ) +
        select(
          "area",
          "Responsible team",
          Object.entries(area),
          d.area || "desk",
          editing ? "disabled" : "required",
        ) +
        select(
          "visit",
          "Apply to",
          [["", "All visits"], ...choices.map((t) => [t.id, t.name])],
          kindId || "",
          editing ? "disabled" : "",
        ) +
        field(
          "instruction",
          "What to check",
          "text",
          d.instruction || "",
          "required maxlength=360",
        ) +
        `<div class="wide">${notice("Apply to open visits, including future bookings. Publishing changes requires a fresh review. To change teams or visit types, retire the old item and copy it.")}</div>` +
        confirm("I reviewed the wording for all affected visits."),
      (values) => {
        const type = choices.find((t) => t.id === (editing ? kindId : +values.visit));
        return api("preparation/rule", {
          ...previous(editing),
          action: "publish",
          label: values.heading,
          instruction: values.instruction,
          area: editing ? d.area : values.area,
          visit_type_id: type?.id || null,
          type_revision: type?.revision || null,
          lead_days: +values.lead,
          request_id: req,
          confirm: !!values.confirm,
        });
      },
      "Publish step",
    );
  });
  action("vr-retire", (id) => {
    const e = byId(kind, id),
      req = requestId();
    dialog(
      "Retire checklist item",
      `<div class="wide"><b>${esc(e.definition.label)}</b>${notice("Stop showing this step on active visits. Assigned tasks remain open for the team to review. Earlier decisions stay in history.")}</div>` +
        field("reason", "Reason", "text", "", "required maxlength=240") +
        confirm("Remove this step from active checklists."),
      (d) =>
        api("preparation/rule", {
          ...previous(e),
          action: "retire",
          reason: d.reason,
          confirm: !!d.confirm,
          request_id: req,
        }),
      "Retire item",
    );
  });
})();
