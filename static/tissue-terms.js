"use strict";
(() => {
  const {
    section,
    role,
    records: rows,
    dialog,
    action,
    button: b,
    actions,
    confirm,
    note,
    select,
    requestId,
  } = workspace;
  const groups = {
    appearance: "Appearance",
    anatomy: "Anatomy",
    symptom: "Reported symptom",
    other: "Other",
  };
  const all = () => rows("tissue_term_versions");
  function latest() {
    const versions = new Map();
    for (const r of all()) versions.set(r.term_id || r.id, r);
    return [...versions.values()].sort(
      (a, b) => Number(b.active) - Number(a.active) || a.name.localeCompare(b.name),
    );
  }
  const allowed = () => role("admin", "clinician", "read_only");
  const available = () => latest().filter((t) => t.active);
  const admin = () => role("admin");
  const button = (t, text, op) => b(text, `tissue-term:${op}:${t.id}`);
  function draw() {
    const terms = latest();
    const controls = (t) =>
      !admin()
        ? ""
        : actions(
            t.active
              ? button(t, "Edit", "save") + button(t, "Archive", "archive")
              : button(t, "Restore", "restore"),
          );
    return (
      toolbar(
        "Finding terms",
        "Reusable soft tissue descriptions. The clinician records each finding.",
        admin() ? b("Add finding term", "tissue-term:save", "") : "",
      ) +
      panel(
        "Practice vocabulary",
        !terms.length
          ? '<div class="empty">No saved terms yet. You can always type a finding directly into an exam.</div>'
          : table(
              ["Term", "Group", "Description", "History", ""],
              terms.map((t) => {
                const partner = all().filter(
                  (old) => (old.term_id || old.id) === (t.term_id || t.id),
                );
                return row([
                  `<strong>${esc(t.name)}</strong>${t.active ? "" : "<br>Archived"}`,
                  esc(groups[t.group]),
                  esc(t.description || "—"),
                  `<details><summary>${partner.length} version${partner.length === 1 ? "" : "s"}</summary>${partner
                    .reverse()
                    .map(
                      (r) =>
                        `<p>#${r.id} · ${esc(r.name)} · ${esc(r.action)} · ${esc(r.recorded_by.name)}<br>${esc(r.created_at)}<br>${esc(r.description)}<br>${esc(r.reason)}</p>`,
                    )
                    .join("")}</details>`,
                  controls(t),
                ]);
              }),
            ),
      )
    );
  }
  action("tissue-term", (op, id) => {
    if (!admin()) return;
    const t = latest().find((row) => row.id === Number(id));
    if (id && !t) throw Error("Open the current term to change it.");
    const edit = op === "save";
    const command = edit ? (t ? "Revise" : "Add") : op === "archive" ? "Archive" : "Restore";
    const key = requestId();
    dialog(
      command + " finding term",
      note("Existing signed findings retain the term as it was recorded.") +
        (edit
          ? field("name", "Term name", "text", t?.name || "", "required maxlength=100") +
            select("group", "Group", Object.entries(groups), t?.group) +
            field("description", "Description", "textarea", t?.description || "", "maxlength=500")
          : note(t.name)) +
        (t ? field("reason", "Reason for change", "textarea", "", "required maxlength=500") : "") +
        confirm("Update the practice vocabulary."),
      (d) =>
        api("tissue/terms", {
          action: op,
          previous_id: t?.id || null,
          ...(edit ? { name: d.name, group: d.group, description: d.description } : {}),
          reason: d.reason || "",
          request_id: key,
          confirm: true,
        }),
      command + " term",
    );
  });
  section("Manage", "Practice", "Finding terms", draw, allowed);
  window.enamelTissueTerms = { available, groups };
})();
