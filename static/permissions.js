"use strict";
(() => {
  const {
    role,
    section,
    actions,
    action,
    button: b,
    check,
    confirm,
    note,
    notice,
    dialog,
    select,
    remote,
    summary,
    go,
    download,
    paper,
  } = workspace;
  let snapshot = null,
    selectedRole = "receptionist",
    selectedId = 0;
  const labels = { receptionist: "Reception", clinician: "Clinical", billing: "Billing" };
  const groupBy = (id) => snapshot.groups.find((g) => g.id === Number(id));
  const staffFor = (g) => snapshot.staff.filter((s) => s.group_id === g.id);
  const byRole = () => snapshot.staff.filter((s) => s.role === selectedRole);
  const titles = (key, list) =>
    snapshot.rights[key]?.filter((r) => list?.includes(r.key)).map((r) => r.title) || [];
  const reason = () => field("reason", "Reason for change", "text", "", "required maxlength=500");
  const stamp = (x) =>
    `${esc(date(x.recorded_at || x.created_at))} · ${esc(x.recorded_by?.name || "Administrator")}`;
  const terms = (keys) =>
    `<div class="permit-chips">${keys.map((s) => `<span>${esc(s)}</span>`).join("")}</div>`;
  function show(value) {
    snapshot = value;
    const groups = snapshot.groups.filter((g) => g.role === selectedRole && !g.archived);
    let g = groups.find((g) => g.id === selectedId) || groups[0];
    selectedId = g?.id || 0;
    const staff = byRole(),
      base = staff.filter((s) => !s.group_id);
    const label = labels[selectedRole];
    const tabs = Object.entries(labels)
      .map(([id, name]) =>
        b(
          name,
          `perm-role:${id}`,
          selectedRole === id ? "" : "secondary",
          `aria-pressed="${selectedRole === id}"`,
        ),
      )
      .join("");
    const picker = groups
      .map((group) =>
        b(
          `${group.name} (${staffFor(group).length})`,
          `perm-choose:${group.id}`,
          group.id === selectedId ? "" : "secondary",
          `aria-pressed="${group.id === selectedId}"`,
        ),
      )
      .join("");
    const group = g
      ? panel(
          esc(g.name),
          `<div class="body"><div class="permit-meta"><span>${esc(label)} · Revision ${g.revision}</span><span>${staffFor(g).length} assigned</span></div>
    <div class="permit-grid">${snapshot.rights[selectedRole].map((r) => `<div class="${g.blocked.includes(r.key) ? "limited" : ""}"><span>${g.blocked.includes(r.key) ? "Restricted" : "Standard"}</span><strong>${esc(r.title)}</strong><small>${esc(r.description)}</small></div>`).join("")}</div>
    <details class="permit-history"><summary>Group revisions (${g.events.length})</summary>
    ${g.events
      .slice()
      .reverse()
      .map(
        (e) =>
          `<div><strong>${stamp(e)}</strong><p>${esc(e.name)} · ${esc(e.reason)}</p>${terms(titles(g.role, e.blocked))}</div>`,
      )
      .join("")}</details></div>`,
          actions(
            b("Add staff in group", "perm-add:" + g.id),
            b("Edit group", `perm-edit:${g.id}`),
            !staffFor(g).length ? b("Archive group", `perm-archive:${g.id}`) : "",
            b("Assign staff", `perm-assign:${g.id}`, ""),
          ),
        )
      : notice(
          `Create a ${label.toLowerCase()} group to limit actions for selected staff. New staff start with standard access for their role.`,
        );
    const members = panel(
      `${label} staff`,
      staff.length
        ? table(
            ["Staff member", "Account", "Permissions", ""],
            staff.map((s) =>
              row([
                `<strong>${esc(s.display_name)}</strong><small class="permit-user">${esc(s.username)}</small>`,
                badge(s.active ? "active" : "inactive"),
                s.group_id ? esc(groupBy(s.group_id)?.name) : "Standard role",
                actions(
                  b("Change group", `perm-member:${s.id}`),
                  b("Assignment history", `perm-history:${s.id}`),
                ),
              ]),
            ),
          )
        : notice("Add staff for this role from Practice setup."),
      actions(
        b("Staff access", "perm-staff"),
        base.length !== staff.length ? b("Restore standard access", "perm-assign:0") : "",
      ),
    );
    const archived = snapshot.groups.filter((g) => g.archived && g.role === selectedRole);
    return `<div id="permissions-page">${toolbar("Permission groups", "Narrow the actions a staff member can perform. Their base role still controls which records they can view.", actions(b("Refresh groups", "refresh"), b("Export assignments", "perm-export"), b("New group", "perm-create", "")))}
 <div class="permit-tabs">${tabs}</div>
 ${summary([
   ["Base role", label, "One group per staff member"],
   ["Groups", groups.length, "Active for this role"],
   ["On standard access", base.length, "Includes inactive staff"],
   ["With restrictions", staff.length - base.length, "Changes end their sessions"],
 ])}
 ${picker ? `<div class="permit-tabs small">${picker}</div>` : ""}${group}${members}
 ${archived.length ? `<details class="permit-history body"><summary>Archived groups (${archived.length})</summary>${archived.map((g) => `<div><strong>${esc(g.name)}</strong> · ${stamp(g.events.at(-1))}<p>${esc(g.events.at(-1).reason)}</p>${terms(titles(g.role, g.blocked))}</div>`).join("")}</details>` : ""}
 ${notice("Only administrators manage groups. A restriction also applies to work done inside another action. For example, a credit transfer needs permission to adjust balances and allocate credit. Read-only staff and administrators keep their standard roles.")}</div>`;
  }
  section(
    "Manage",
    "Practice setup",
    "Permission groups",
    () => remote("access/groups", show),
    () => role("admin"),
  );
  action("perm-role", (key) => {
    selectedRole = key;
    selectedId = 0;
    render();
  });
  action("perm-choose", (key) => {
    selectedId = +key;
    render();
  });
  action("perm-staff", () => {
    go("Manage", "Practice setup");
    $("#staff-list")?.closest(".panel")?.scrollIntoView({ block: "start" });
  });
  action("perm-export", () => {
    const rows = snapshot.staff.map((s) => {
      const g = groupBy(s.group_id);
      return [
        s.id,
        s.display_name,
        s.username,
        s.role,
        s.active ? "active" : "inactive",
        g?.name || "Standard role",
        g?.revision || "",
        titles(s.role, g?.blocked).join(" | "),
      ];
    });
    download(
      "staff-permissions",
      [
        [
          "Staff ID",
          "Name",
          "Username",
          "Role",
          "Account",
          "Group",
          "Revision",
          "Restricted actions",
        ],
        ...rows,
      ],
      "csv",
    );
  });
  function edit(g) {
    const base = g?.role || selectedRole,
      people = g ? staffFor(g) : [];
    const options = snapshot.rights[base]
      .map(
        (r) =>
          `<div>${check("block_" + r.key, r.title, g?.blocked.includes(r.key) ? "checked" : "")}<small>${esc(r.description)}</small></div>`,
      )
      .join("");
    dialog(
      g ? "Edit permission group" : `New ${labels[base].toLowerCase()} group`,
      field("name", "Group name", "text", g?.name || "", "required maxlength=75") +
        reason() +
        `<div class="wide"><h3>Restrict these actions</h3><p>Checked actions are blocked. Unchecked actions keep their standard role permissions.</p><div class="permit-grid">${options}</div></div>` +
        (people.length
          ? note(`Changes end active sessions for ${people.map((s) => s.display_name).join(", ")}.`)
          : "") +
        confirm("I reviewed the blocked actions and affected staff."),
      async (d) => {
        const blocked = snapshot.rights[base].filter((r) => d["block_" + r.key]).map((r) => r.key);
        const result = await api("access/groups", {
          role: base,
          id: g?.id,
          revision: g?.revision,
          member_ids: g ? people.map((s) => s.id).sort((a, b) => a - b) : undefined,
          archive: false,
          name: d.name,
          blocked,
          reason: d.reason,
          confirm: true,
        });
        selectedId = result.group.id;
      },
      g ? "Save restrictions" : "Create group",
      true,
    );
  }
  action("perm-edit", (id) => edit(groupBy(id)));

  action("perm-add", (id) => {
    const group = groupBy(id);
    dialog(
      "Add staff in group",
      note(
        `Create an active ${group.role} account in ${group.name}. These actions will be restricted from the first sign-in.`,
      ) +
        `<div class="wide">${terms(titles(group.role, group.blocked))}</div>` +
        field("display_name", "Staff name", "text", "", "required maxlength=150") +
        field("username", "Staff username", "text", "", "autocomplete=off required maxlength=100") +
        field(
          "password",
          "Initial password",
          "password",
          "",
          "autocomplete=new-password required minlength=12 maxlength=256",
        ) +
        field(
          "repeat",
          "Repeat initial password",
          "password",
          "",
          "autocomplete=new-password required minlength=12 maxlength=256",
        ) +
        reason() +
        confirm("I reviewed the role and restrictions for this new account."),
      (d) => {
        if (d.password !== d.repeat) throw Error("The initial passwords do not match.");
        return api("staff", {
          username: d.username,
          display_name: d.display_name,
          password: d.password,
          role: group.role,
          permission_group: {
            group_id: group.id,
            revision: group.revision,
            reason: d.reason,
            confirm: true,
          },
        });
      },
      "Create staff account",
    );
  });
  action("perm-create", () => edit());
  action("perm-archive", (id) => {
    const g = groupBy(id);
    dialog(
      "Archive permission group",
      note(`Archive ${g.name} and retain the history of previous assignments.`) +
        reason() +
        confirm("This group has no members."),
      (d) =>
        api("access/groups", {
          role: g.role,
          id: g.id,
          revision: g.revision,
          name: g.name,
          blocked: g.blocked,
          archive: true,
          member_ids: [],
          reason: d.reason,
          confirm: true,
        }),
      "Archive",
    );
  });
  const groupSummary = (g) =>
    g
      ? terms(titles(g.role, g.blocked))
      : notice("This restores all actions permitted by the standard role.");
  function assign(g, list, reason) {
    return api("access/assign", {
      group_id: g?.id || null,
      revision: g?.revision,
      role: selectedRole,
      reason,
      confirm: true,
      staff: list.map(({ id, assignment_id, active }) => ({ id, assignment_id, active })),
    });
  }
  action("perm-assign", (id) => {
    const g = groupBy(id);
    const people = byRole().filter((s) => s.group_id !== (g?.id || null));
    if (!people.length)
      throw Error("No other staff in this role can be assigned. Add staff in Practice setup.");
    dialog(
      g ? `Assign to ${g.name}` : "Restore standard role",
      `<div class="wide">${groupSummary(g)}</div><div class="wide permit-people">${people.map((s) => check("person_" + s.id, `${s.display_name} (${s.username}) · ${groupBy(s.group_id)?.name || "Standard role"}${s.active ? "" : " · Inactive"}`)).join("")}</div>` +
        reason() +
        confirm("Apply this access and end active sessions for the selected staff."),
      (d) =>
        assign(
          g,
          people.filter((s) => d["person_" + s.id]),
          d.reason,
        ),
      "Apply access",
    );
  });
  action("perm-member", (id) => {
    const person = byRole().find((s) => s.id === +id);
    const options = snapshot.groups.filter(
      (g) => g.role === selectedRole && !g.archived && g.id !== person.group_id,
    );
    const choices = [
      ["", "Choose access"],
      ...(person.group_id ? [[0, "Standard role"]] : []),
      ...options.map((g) => [g.id, g.name]),
    ];
    if (choices.length === 1) throw Error("Create a permission group for this role first.");
    dialog(
      "Change staff permissions",
      note(
        `${person.display_name} (${person.username}) currently uses ${groupBy(person.group_id)?.name || "the standard role"}.`,
      ) +
        select("target", "New access", choices, "", "required") +
        reason() +
        `<div id="permit-review" class="wide"></div>` +
        confirm("I reviewed the change. This ends the staff member’s active sessions."),
      (d) => assign(groupBy(d.target), [person], d.reason),
      "Apply access",
    );
    $("#fields select[name=target]").addEventListener("change", (e) => {
      $("#permit-review").innerHTML = e.target.value ? groupSummary(groupBy(e.target.value)) : "";
    });
  });
  action("perm-history", (id) => {
    const rows = snapshot.history.filter((r) => r.staff_id === +id).reverse();
    const person = byRole().find((s) => s.id === +id);
    paper(
      "Permission assignments",
      `<article><h1>${esc(person.display_name)}</h1><p>${esc(person.username)} · ${esc(labels[person.role])}</p>
   ${rows.length ? rows.map((r) => `<div class="permit-event"><strong>${stamp(r)}</strong><p>${esc(r.previous_group_name || "Standard role")} → ${esc(r.group_name || "Standard role")}${r.group_revision ? ` · Revision ${r.group_revision}` : ""}</p><p>${esc(r.reason)}</p>${terms(titles(r.role, r.blocked))}</div>`).join("") : notice("No permission group assignments recorded.")}</article>`,
    );
  });
  function mine() {
    const group = state?.my_permissions;
    if (!group) return "";
    return panel(
      "My permission group",
      `<div class="body"><strong>${esc(group.name)}</strong><p>These actions are restricted, including when performed by a larger workflow. Ask your administrator about changing your access.</p><div class="permit-grid">${group.blocked.map((r) => `<div class="limited"><strong>${esc(r.title)}</strong><small>${esc(r.description)}</small></div>`).join("")}</div></div>`,
    );
  }
  const controls = {
    new_patient: ["patient"],
    patient: ["edit-patient", "rel-edit", "rel-revoke", "rel-close", "rel-flag", "office-home"],
    book: [
      "appointment",
      "reschedule",
      "recall-schedule",
      "queue-edit",
      "cal-pick",
      "cal-drop",
      "cal-edit",
      "cal-undo",
      "grp-new",
      "booking-invite",
      "booking-start",
    ],
    portal: ["make-pass", "booking-invite", "booking-start"],
    outreach: ["contact", "write-portal"],
    tasks: ["task", "task-edit"],
    recall: ["recall", "recall-edit", "recall-disable", "recall-enable"],
    clinical: ["note", "finding", "perio", "tooth-position-edit"],
    treatment: ["procedure", "treatment-snapshot", "procedure-time"],
    complete: ["complete"],
    documents: [
      "upload",
      "im-files",
      "im-new",
      "im-edit",
      "im-use",
      "im-built",
      "im-void",
      "image-annotate",
    ],
    forms: ["patient-form-create", "patient-form-save", "patient-form-review", "fp-prepare"],
    lab: ["lab-create", "lab-edit"],
    charges: ["charge"],
    payments: [
      "payment",
      "allocate",
      "cash-entry",
      "cash-confirm",
      "cash-transfer",
      "payment-plan-apply",
    ],
    adjust: ["adjustment", "cash-transfer"],
    refund: ["refund-create"],
    claims: ["claim"],
    insurance: ["insurance-plan", "enrollment", "coverage-edit"],
    accounts: [
      "payment-plan-create",
      "payment-plan-close",
      "payment-plan-apply",
      "cash-contact",
      "cash-run",
      "cash-run-status",
    ],
  };
  // This UI hint covers direct actions. The server checks every protected
  // record written, including indirect writes in larger workflows.
  function flagControls() {
    const group = state?.my_permissions;
    if (!group || !window.enamelStaff) return;
    const keys = new Set(group.blocked.map((r) => r.key)),
      map = new Map();
    for (const r of group.blocked) for (const key of controls[r.key] || []) map.set(key, r.title);
    for (const el of document.querySelectorAll(
      "#content button[data-action],#content button[data-work]",
    )) {
      const action = el.dataset.action || el.dataset.work,
        key = action.split(":")[0];
      if (key === "patient" && action !== "patient") continue;
      if (map.has(key)) {
        el.disabled = true;
        el.title = `${map.get(key)} is restricted by your permission group.`;
        el.dataset.limited = "true";
      }
    }
    for (const option of document.querySelectorAll("#content [data-appointment] option")) {
      if (
        (keys.has("complete") && option.value === "completed") ||
        (keys.has("cancel") && ["broken", "cancelled"].includes(option.value)) ||
        (keys.has("attendance") && ["arrived", "seated"].includes(option.value))
      )
        option.disabled = true;
    }
  }
  window.enamelPermissions = { mine };
  new MutationObserver(flagControls).observe($("#content"), { childList: true, subtree: true });
  window.addEventListener("enamel-logout", () => {
    snapshot = null;
    selectedId = 0;
    selectedRole = "receptionist";
  });
})();
