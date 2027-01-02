"use strict";
(() => {
  const {
    records: rows,
    byId: get,
    role,
    action,
    actions,
    button: b,
    dialog,
    notice,
    note,
    check,
    confirm,
    summary,
    select,
    requestId,
    paper,
  } = workspace;
  const allowed = () =>
    role("admin", "receptionist") &&
    !state.my_permissions?.blocked?.some((x) => x.key === "patient");
  const sites = () => rows("office_sites");
  const locationName = (id) => get("office_sites", id)?.name || "Unassigned";
  const count = (n, word) => `${n} ${word}${n === 1 ? "" : "s"}`;
  const currentHomes = () => new Map(rows("patient_sites").map((p) => [p.patient_id, p.site_id]));
  const options = (all = false) => [
    ["", "Unassigned"],
    ...sites()
      .filter((r) => r.active || all)
      .map((r) => [r.id, r.code + " · " + r.name + (r.active ? "" : " (archived)")]),
  ];
  const visible = () => sites().length && (allowed() || role("admin", "read_only", "receptionist"));
  const start = () =>
    visible() ? b(allowed() ? "Move patients" : "Office change history", "ho-open") : "";
  const blank = () => ({
    source: "",
    target: sites().find((r) => r.active)?.id || "",
    query: "",
    status: "all",
    index: 0,
    chosen: new Set(),
    done: null,
  });
  let ui = null;
  const clear = () => {
    ui = null;
  };
  window.addEventListener("enamel-logout", clear);
  action("ho-open", () => {
    ui = blank();
    render();
  });
  action("ho-back", () => {
    clear();
    render();
  });
  function matches() {
    const homes = currentHomes(),
      search = ui.query.toLowerCase();
    return rows("patients")
      .filter(
        (p) =>
          !state.duplicate_charts?.[p.id] &&
          String(homes.get(p.id) || "") === ui.source &&
          (ui.status === "all" || p.status === ui.status) &&
          (!search ||
            [p.name, p.preferred_name, "#" + p.id, p.dob].some(
              (v) => v && v.toLowerCase().includes(search),
            )),
      )
      .sort((a, b) => a.name.localeCompare(b.name) || a.id - b.id);
  }
  const group = 50;
  function shown(list) {
    const start = ui.index * group;
    return list.slice(start, start + group);
  }
  function selection() {
    const all = matches(),
      total = ui.chosen.size;
    ui.index = Math.min(ui.index, Math.max(0, Math.ceil(all.length / group) - 1));
    const page = shown(all),
      first = ui.index * group;
    const from = locationName(ui.source),
      to = locationName(ui.target);
    const selected = [...ui.chosen].map((pid) => patient(pid)).filter(Boolean);
    const filtered = total - page.filter((r) => ui.chosen.has(r.id)).length;
    const choices = `<div class="body ho-toolbar">
     ${select("from", "Current home office", options(true), ui.source, 'id="ho-source"')}
     ${select(
       "to",
       "New home office",
       options().filter(([id]) => String(id) !== ui.source),
       ui.target,
       'id="ho-target"',
     )}
     ${field("search", "Name, ID or birth date", "search", ui.query, 'id="ho-query" maxlength=100')}
     ${select(
       "status",
       "Chart status",
       [
         ["all", "All statuses"],
         ["active", "Active"],
         ["inactive", "Inactive"],
         ["archived", "Archived"],
         ["prospective", "Prospective"],
         ["deceased", "Deceased"],
       ],
       ui.status,
       'id="ho-status"',
     )}
     ${b("Apply filters", "ho-filter")}
     </div>`;
    const checks = page.map((r) =>
      row([
        check("ho-person", r.name, `value="${r.id}" ${ui.chosen.has(r.id) ? "checked" : ""}`),
        `#${r.id}`,
        esc(r.dob || "—"),
        badge(r.status || "active"),
        esc(r.guarantor_id ? patient(r.guarantor_id)?.name || "—" : "Self"),
      ]),
    );
    const list = all.length
      ? table(["Patient", "Chart", "Date of birth", "Status", "Guarantor"], checks)
      : `<div class="body">${notice("No charts found for this office and filter.")}</div>`;
    const listButtons = actions(
      b("Select this page", "ho-select", "secondary", !page.length ? "disabled" : ""),
      b("Clear selection", "ho-clear", "secondary", !total ? "disabled" : ""),
    );
    const paging = `<div class="body ho-row"><span>${all.length ? `${first + 1}–${first + page.length} of ${all.length} matches` : "No matches"}</span>
    ${actions(b("Previous page", "ho-page:-1", "secondary", first ? "" : "disabled"), b("Next page", "ho-page:1", "secondary", first + group < all.length ? "" : "disabled"))}</div>`;
    const picked = selected.length
      ? `<details><summary>Selected charts${filtered ? ` · ${filtered} outside this page` : ""}</summary><div class="ho-picked">${selected.map((p) => b(`Remove ${p.name} #${p.id}`, `ho-remove:${p.id}`)).join("")}</div></details>`
      : "";
    return (
      panel(
        "Transfer home offices",
        choices +
          `<div class="body ho-selection"><div class="ho-row"><strong id="ho-total">${esc(`${count(total, "patient")} · ${from} → ${to}`)}</strong>${b("Review move", "ho-review", "", !total || ui.source === String(ui.target) ? "disabled" : "")}</div>${picked}</div>`,
      ) + panel("Patient selection", list + paging, listButtons)
    );
  }
  function history() {
    const items = rows("home_office_changes").slice().reverse();
    if (!items.length) return allowed() ? "" : notice("No bulk moves have been recorded.");
    return panel(
      "Office change history",
      table(
        ["Date", "From", "To", "Charts", "Staff", ""],
        items.map((r) =>
          row([
            esc(r.date),
            esc(r.from?.name || "Unassigned"),
            esc(r.to?.name || "Unassigned"),
            r.edits.length,
            esc(r.recorded_by?.name),
            b("Move receipt", `ho-receipt:${r.id}`),
          ]),
        ),
      ),
    );
  }
  function page() {
    if (!ui || !visible()) return "";
    const result = ui.done;
    return `<div id="home-offices">${toolbar(allowed() ? "Move patients" : "Office change history", "Review up to 100 preferred office changes at once. Each chart keeps its record and appointment locations.", b("Back to offices", "ho-back"))}
     ${result ? panel("Move saved", `<div class="body">${notice(`${count(result.edits.length, "chart")} moved to ${result.to?.name || "Unassigned"}. ${count(result.kept_visits, "visit")} kept in place.`)}</div>`, actions(b("Review receipt", `ho-receipt:${result.id}`), b("Another move", "ho-open"))) : allowed() ? selection() : ""}${history()}</div>`;
  }
  function redraw() {
    const x = window.scrollX,
      y = window.scrollY;
    render();
    window.scrollTo(x, y);
  }
  document.addEventListener("change", (e) => {
    const t = e.target;
    if (!ui || !t.closest("#home-offices") || !allowed()) return;
    if (t.id === "ho-source") {
      ui.source = t.value;
      ui.chosen.clear();
      ui.index = 0;
      if (String(ui.target) === ui.source)
        ui.target = options().find(([id]) => id && String(id) !== ui.source)?.[0] || "";
      redraw();
    } else if (t.id === "ho-target") {
      ui.target = t.value;
      redraw();
    } else if (t.name === "ho-person") {
      const pid = Number(t.value);
      if (t.checked) {
        if (ui.chosen.size >= 100) {
          t.checked = false;
          notify("Select up to 100 charts at once.");
          return;
        }
        ui.chosen.add(pid);
      } else ui.chosen.delete(pid);
      const open = $("#home-offices details")?.open;
      redraw();
      if (open && $("#home-offices details")) $("#home-offices details").open = true;
      document
        .querySelector(`#home-offices input[name=ho-person][value="${pid}"]`)
        ?.focus({ preventScroll: true });
    }
  });
  action("ho-filter", () => {
    ui.query = $("#ho-query").value.trim();
    ui.status = $("#ho-status").value;
    ui.index = 0;
    render();
  });
  action("ho-page", (dir) => {
    ui.index = Math.max(0, ui.index + Number(dir));
    redraw();
  });
  action("ho-select", () => {
    const next = new Set([...ui.chosen, ...shown(matches()).map((r) => r.id)]);
    if (next.size > 100) throw Error("Select up to 100 charts at once.");
    ui.chosen = next;
    redraw();
  });
  action("ho-remove", (pid) => {
    ui.chosen.delete(Number(pid));
    redraw();
    if ($("#home-offices details")) $("#home-offices details").open = true;
  });
  action("ho-clear", () => {
    ui.chosen.clear();
    redraw();
  });
  function report(v) {
    const people = new Map(v.people.map((x) => [x.person.id, x.person]));
    return `<div data-phone-rows class="wide"><h3>Confirm the selected charts</h3>
    ${summary([
      ["Charts", people.size, "Selected people"],
      ["Current office", v.from?.name || "Unassigned", v.date],
      ["New office", v.to?.name || "Unassigned", "Effective today"],
      ["Visits to check", v.review_count, "Outside the new office or unassigned"],
    ])}
    ${table(
      ["Chart", "Patient", "Date of birth", "Status"],
      v.people.map(({ person: p }) =>
        row([`#${p.id}`, esc(p.name), esc(p.dob || "—"), esc(p.status)]),
      ),
    )}
    ${
      v.appointments.length
        ? `<h3>Upcoming visits kept in place</h3>${table(
            ["Patient", "Start", "Location", "Room", "Review"],
            v.appointments.map((a) =>
              row([
                esc(people.get(a.patient_id)?.name),
                esc(a.start.replace("T", " ")),
                esc(a.office?.name || "Unassigned"),
                esc(a.room),
                a.review ? '<span class="ho-other">Check location</span>' : "Same office",
              ]),
            ),
          )}`
        : ""
    }</div>`;
  }
  action("ho-review", async () => {
    if (!ui?.chosen.size || !allowed()) return;
    const draft = {
      from_id: Number(ui.source) || null,
      to_id: Number(ui.target) || null,
      patient_ids: [...ui.chosen].sort((a, b) => a - b),
    };
    const viewed = ui,
      token = requestId(),
      epoch = window.enamelSessionEpoch;
    const anchor = $("#home-offices");
    const v = await api("office/homes/preview", draft);
    if (
      ui !== viewed ||
      !anchor?.isConnected ||
      epoch !== window.enamelSessionEpoch ||
      $("#dialog").open
    )
      return;
    if (
      String(draft.patient_ids) !== String([...ui.chosen].sort((a, b) => a - b)) ||
      draft.to_id !== (Number(ui.target) || null) ||
      draft.from_id !== (Number(ui.source) || null)
    )
      throw Error("Selection changed. Review it again.");
    dialog(
      "Review office move",
      report(v) +
        note(
          "Changes apply today. Existing visits, payments, treatments and guarantors stay in place. Verify how this affects future charges and contact patients separately when needed.",
        ) +
        field("reason", "Reason for move", "textarea", "", "maxlength=500 required") +
        (v.review_count
          ? `<div class="wide">${check("keep_visits", "I reviewed visits at other or unassigned locations. Keep the booked rooms.", "required")}</div>`
          : "") +
        (!v.to
          ? `<div class="wide">${check("unassign", "Remove the selected home office assignments.", "required")}</div>`
          : "") +
        confirm("I verified each chart and the new home office."),
      async (d) => {
        const result = await api("office/homes/apply", {
          draft,
          reason: d.reason,
          digest: v.digest,
          keep_visits: !!d.keep_visits,
          unassign: !!d.unassign,
          confirm: !!d.confirm,
          request_id: token,
        });
        if (ui === viewed && epoch === window.enamelSessionEpoch) {
          ui.done = result;
          ui.chosen.clear();
        }
      },
      "Move selected charts",
      true,
    );
  });
  action("ho-receipt", (id) => {
    const r = get("home_office_changes", id);
    if (!r || !visible()) return;
    paper(
      "Move receipt",
      `<article><h2>Home office change #${r.id}</h2><p>${esc(r.date)} · ${esc(r.recorded_by?.name)}</p>
      <h3>${esc(r.from?.name || "Unassigned")} → ${esc(r.to?.name || "Unassigned")}</h3>
      <p>${esc(r.reason)}</p>
      <p>${esc(count(r.kept_visits, "visit"))} kept in place · ${r.review_count} flagged for review</p>
      ${table(
        ["Chart", "Previous assignment", "New assignment"],
        r.edits.map((x) =>
          row([
            `#${x.patient_id}`,
            x.previous_id ? "#" + x.previous_id : "—",
            "#" + x.assignment_id,
          ]),
        ),
      )}</article>`,
    );
  });
  window.enamelHomes = { start, page };
})();
