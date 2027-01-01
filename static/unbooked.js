"use strict";
(() => {
  const {
    role,
    section,
    remote,
    button: b,
    go,
    action,
    actions,
    records,
    dialog,
    confirm,
    check,
    note,
    notice,
    summary,
    select,
    facts,
    requestId,
    paper,
    download,
  } = workspace;
  const path = "reports/unbooked",
    name = "Treatment finder",
    editable = () => role("admin", "billing"),
    visible = () => editable() || role("read_only"),
    size = 30;
  let data,
    q = {},
    selected = new Set(),
    page = 0,
    dirty = false;
  const view = () => unbookedCare.select(data.rows, q);
  function reset() {
    dirty = false;
    page = 0;
    selected.clear();
  }
  window.addEventListener("enamel-logout", () => {
    data = null;
    q = {};
    reset();
  });
  function filters() {
    const lines = data.rows.flatMap((p) => p.services),
      plans = data.rows.flatMap((p) => p.coverage);
    const list = (items) => [...new Set(items.filter(Boolean))].sort((a, b) => a.localeCompare(b));
    const menu = (k, l, options, any = "Any") => select(k, l, [["", any], ...options], q[k]);
    const dateBox = (key, label) => field(key, label, "date", q[key] || "");
    const amount = (key, label) =>
      field(key, label, "text", q[key] || "", 'inputmode="decimal" placeholder="0.00"');
    const sites = [
      ...new Map(data.rows.filter((x) => x.home).map((x) => [x.home.id, x.home.name])),
    ];
    const months =
      "January February March April May June July August September October November December"
        .split(" ")
        .map((v, i) => [i + 1, v]);
    return `<form id="ub-filter" class="body">
 <div class="ub-fields">
 ${field("search", "Patient or procedure", "search", q.search || "", 'placeholder="Name, chart # or code"')}
 ${menu(
   "visit",
   "Other upcoming visits",
   [
     ["none", "No visit from today"],
     ["scheduled", "Visit on file"],
   ],
   "Include all",
 )}
 ${menu(
   "status",
   "Unscheduled treatment",
   [
     ["accepted", "Accepted"],
     ["planned", "Planned"],
   ],
   "Planned & accepted",
 )}
 ${amount("fees", "Minimum matching fees ($)")}
 ${menu("insurance", "Active coverage", [
   ["primary", "At least one plan"],
   ["multiple", "Multiple plans"],
   ["none", "No active plan"],
 ])}
 ${amount("balance", "Minimum benefits left ($)")}
 ${menu("month", "Renewal month", months)}
 ${menu("contact", "Follow-up", [
   ["ready", "Ready to assign"],
   ["task", "Already assigned"],
   ["held", "Contact unavailable"],
 ])}
 </div>
 <details class="ub-more" ${["carrier", "office", "primary", "provider", "queue", "phase", "from", "through", "seenStart", "seenEnd", "contactUntil", "channel", "scope", "evidence", "endsFrom", "endsThrough", "codeStart", "codeEnd"].some((k) => q[k]) ? "open" : ""}><summary>Provider, procedure, visit dates & coverage details</summary>
 <div class="ub-fields">
 ${menu("office", "Current home office", [[0, "Unassigned"], ...sites])}
 ${menu("primary", "Primary provider", list(data.rows.map((p) => p.provider)))}
 ${menu("provider", "Treatment provider", list(lines.map((x) => x.provider)))}
 ${menu("queue", "Queue & recall links", [
   ["free", "No current link"],
   ["linked", "Already on a list"],
 ])}
 ${field("codeStart", "First code", "text", q.codeStart || "")}
 ${field("codeEnd", "Last code", "text", q.codeEnd || "")}
 ${menu(
   "phase",
   "Accepted case phase",
   list(lines.filter((x) => x.case).map((x) => String(x.case.phase))).sort((a, b) => a - b),
 )}
 ${menu(
   "channel",
   "Available contact",
   ["phone", "text", "email", "letter"].map((k) => [k, k[0].toUpperCase() + k.slice(1)]),
 )}
 ${dateBox("from", "Treatment added from")}${dateBox("through", "Added through")}${dateBox("seenStart", "Last completed visit from")}${dateBox("seenEnd", "Last visit through")}
 ${dateBox("contactUntil", "Last contact on or before")}
 ${menu("carrier", "Carrier", list(plans.map((p) => p.carrier)))}
 ${menu("scope", "Check benefits on", [["any", "Any matching plan"]], "First plan in order")}
 ${menu("evidence", "Benefit records", [
   ["complete", "No missing amounts flagged"],
   ["review", "Needs review"],
 ])}
 ${dateBox("endsFrom", "Benefit year ends from")}${dateBox("endsThrough", "Benefit year ends through")}
 </div><small>Last contact includes recorded inbound or outbound conversations and patients with no recorded contact. Use the same first and last code for one exact code.</small>
 </details>
 <div class="ub-apply">${menu(
   "sort",
   "Sort results",
   [
     ["ending", "Benefit year ending first"],
     ["benefit", "Most benefits left"],
     ["created", "Oldest treatment first"],
     ["contact", "Oldest contact first"],
     ["name", "Patient name"],
   ],
   "Highest matching fees",
 )}
 <div class="actions">${b("Clear filters", "ub-clear")}<button type="submit">Find treatment</button></div></div>
 <div id="ub-message" role="status"></div>
 </form>`;
  }
  function available(p) {
    return !p
      ? "No active plan"
      : p.review
        ? "Review benefits"
        : p.available == null
          ? "No maximum recorded"
          : `${money(p.available)} left`;
  }
  function lineDetails(r) {
    const details = r.lines
      .map(
        (
          x,
        ) => `<div class="ub-line"><div><b>${esc(x.code)}</b> ${esc(x.description)}${x.tooth ? ` · #${esc(x.tooth)} ${esc(x.surfaces || "")}` : ""}<small>${esc([x.status, x.provider, x.date, x.case ? `Case #${x.case.id} · phase ${x.case.phase}` : "", ...(x.links || []).map((k) => (k.source === "recalls" ? "Recall" : "Queue") + " #" + k.id)].filter(Boolean).join(" · "))}</small></div>
 <div><b>${money(x.fee_cents)}</b>${role("admin") && !x.links?.length ? b("Schedule", "ub-book:" + r.patient_id + ":" + x.id) : ""}</div></div>`,
      )
      .join("");
    const cov = r.coverage
      .map(
        (
          p,
        ) => `<div><strong>${esc(p.carrier)} · ${esc(p.plan)}</strong>${r.matched === p ? badge("Matched") : ""}
 ${facts({ "Benefit year": p.from + " – " + p.through, "Individual maximum": money(p.individual.max), Used: money(p.individual.used), Pending: money(p.individual.pending), "Shared allowance left": p.family?.remaining != null ? money(p.family.remaining) : null, "After pending": available(p) })}
 ${(p.categories || []).map((k) => `<small>${esc(k.name)} · ${k.available == null || p.review ? "Review record" : money(k.available)} ${k.separate ? "· separate limit" : ""}</small>`).join("")}
 </div>`,
      )
      .join("");
    return `<div class="ub-detail"><div><h4>Matching services</h4>${details}</div><div>${cov}
 <h4>Contact review</h4>${r.held ? notice("Review holds, preferences and contact information before outreach.") : facts({ "Last contact": r.last_contact || "None recorded", "Preferred method": r.preference, Phone: r.contact.phone, Text: r.contact.text, Email: r.contact.email, Letter: r.contact.letter })}
 </div></div>`;
  }
  function entry(r) {
    const id = r.patient_id;
    return `<article class="ub-card" data-ub-chart="${id}"><div class="ub-row">
 <div>${editable() ? check("choose_" + id, "Select " + r.name, `data-ub-select="${id}" ${!r.eligible ? "disabled" : selected.has(id) ? "checked" : ""}`) : `<strong>${esc(r.name)}</strong>`}
 <small>#${id} · ${esc(r.home?.name || "No home office")}</small></div>
 <div><strong>${money(r.amount)}</strong><small>${esc(
   r.lines
     .slice(0, 3)
     .map((l) => l.code)
     .join(" · "),
 )}${r.lines.length > 3 ? ` +${r.lines.length - 3}` : ""}</small></div>
 <div><strong>${available(r.matched)}</strong>${r.matched ? `<small>${esc(r.matched.carrier)} · through ${r.matched.through}</small>` : ""}</div>
 <div><strong>${r.next ? "Next visit " + r.next : "No upcoming visit"}</strong><small>${r.last ? "Last visit " + r.last : "No completed visit"}${r.last_cancelled ? " · Cancelled or missed " + r.last_cancelled : ""}</small></div>
 <div>${r.task ? badge("Assigned") + `<small>${esc(r.task.owner)} · ${esc(r.task.due)}</small>` : r.held ? badge("Check contact") : `<small>${esc(r.last_contact ? "Contacted " + r.last_contact : "No contact logged")}</small>`}
 ${r.task && r.held ? badge("Check contact") : ""}</div></div>
 <div class="ub-foot">${actions(b("Patient", "ub-patient:" + id), r.matched ? b("Benefits", "ub-balance:" + id) : "", role("admin") ? b("Treatment", "ub-care:" + id) : "")}</div>
 <details><summary>Review ${r.lines.length} ${r.lines.length === 1 ? "service" : "services"} & contact</summary>${lineDetails(r)}</details>
 </article>`;
  }
  function results() {
    const s = view(),
      start = page * size;
    const controls = actions(
      b("Print totals", "ub-print"),
      b("Export services", "ub-export"),
      editable()
        ? b(`Assign follow-up (${selected.size})`, "ub-assign", "", selected.size ? "" : "disabled")
        : "",
    );
    return (
      summary([
        ["Patients", s.list.length, `${s.count} unscheduled services`],
        ["Matching fees", money(s.total), "Before benefits and savings"],
        ["Accepted", money(s.accepted), "At recorded fees"],
        ["Ready to assign", s.ready, `${s.checking} benefit reviews`],
      ]) +
      panel(
        "Unscheduled treatment",
        `<div class="body">
 ${
   s.list.length
     ? `${editable() ? actions(b("Select eligible on page", "ub-all"), b("Clear selection", "ub-none")) : ""}
 <div class="ub-cards">${s.list
   .slice(start, start + size)
   .map(entry)
   .join("")}</div>
 ${s.list.length > size ? `<div class="ub-nav">Showing ${start + 1}–${Math.min(s.list.length, start + size)} of ${s.list.length}${actions(page ? b("Previous", "ub-page:-1") : "", start + size < s.list.length ? b("Next", "ub-page:1") : "")}</div>` : ""}`
     : notice(
         "No unscheduled treatment matches. Try clearing filters or including patients with other visits.",
       )
 }
 </div>`,
        s.list.length ? controls : "",
      )
    );
  }
  function draw(result) {
    data = result;
    reset();
    return `<div id="ub-page">${toolbar(name, `Active patients · ${data.as_of}`, b("Refresh", "ub-refresh"))}
 ${panel("Find care to schedule", filters())}
 <p class="ub-note">Only positive-fee services without an attached visit are included. Benefits reflect one plan after pending amounts and applicable family limits. A minimum benefit filter excludes records needing review. Confirm service coverage before quoting.</p>
 <div id="ub-results">${results()}</div></div>`;
  }
  section(
    "Reports",
    "Practice reports",
    name,
    () => {
      data = null;
      return remote(path, draw);
    },
    visible,
  );
  function update() {
    const el = $("#ub-results");
    if (el && data) {
      el.inert = false;
      el.innerHTML = results();
    }
  }
  function change() {
    dirty = true;
    $("#ub-results").inert = true;
    $("#ub-message").textContent = "Apply these filters before using the results.";
  }
  document.addEventListener("input", (e) => {
    if (e.target.closest("#ub-filter")) change();
  });
  document.addEventListener("submit", (e) => {
    if (e.target.id !== "ub-filter") return;
    e.preventDefault();
    const draft = Object.fromEntries(new FormData(e.target));
    try {
      unbookedCare.select(data.rows, draft);
    } catch (err) {
      change();
      $("#ub-message").textContent = err.message;
      return;
    }
    q = draft;
    reset();
    update();
    $("#ub-message").textContent = "";
    $("#ub-results").scrollIntoView({ block: "start" });
  });
  document.addEventListener("change", (e) => {
    if (!e.target.matches("[data-ub-select]")) return;
    const id = Number(e.target.dataset.ubSelect);
    if (e.target.checked && selected.size >= 100) {
      e.target.checked = false;
      selectionLimit();
    } else {
      if (e.target.checked) selected.add(id);
      else selected.delete(id);
      const btn = $('[data-work="ub-assign"]');
      btn.disabled = !selected.size;
      btn.textContent = `Assign follow-up (${selected.size})`;
    }
  });
  function selectionLimit() {
    $("#ub-message").textContent = "Choose up to 100 patients at a time.";
  }
  action("ub-refresh", () => go("Reports", name));
  action("ub-clear", () => {
    q = {};
    go("Reports", name);
  });
  action("ub-page", (step) => {
    page += Number(step);
    update();
    $("#ub-results").scrollIntoView({ block: "start" });
  });
  action("ub-none", () => {
    selected.clear();
    update();
  });
  action("ub-all", () => {
    for (const r of view().list.slice(page * size, (page + 1) * size)) {
      if (r.eligible) {
        if (selected.size >= 100) {
          selectionLimit();
          break;
        }
        selected.add(r.patient_id);
      }
    }
    update();
  });
  action("ub-patient", (id) => go("Patients", "Overview", +id));
  action("ub-care", (id) => go("Treatment", "", +id));
  action("ub-balance", (id) => {
    const r = view().list.find((x) => x.patient_id === +id);
    window.enamelBalances.open(+id, data.as_of, r.matched.enrollment_id);
  });
  action("ub-assign", () => {
    const picks = view().list.filter((x) => x.eligible && selected.has(x.patient_id));
    if (!picks.length || picks.length > 100 || dirty)
      throw Error("Review the current list and select 1–100 eligible patients.");
    const key = requestId();
    dialog(
      "Assign treatment follow-up",
      note(
        "One internal task per patient. Staff should check contact permissions and scheduling before reaching out. No messages will be sent.",
      ) +
        select(
          "assignee_id",
          "Assign to",
          [
            ["", "Choose staff"],
            ...records("team")
              .filter((x) => x.role !== "read_only")
              .map((x) => [x.id, x.name]),
          ],
          "",
          "required",
        ) +
        field("due_date", "Due date", "date", data.as_of, `required min="${data.as_of}"`) +
        `<div class="wide">${picks.map((p) => `<p>${esc(p.name)} · #${p.patient_id}</p>`).join("")}</div>` +
        confirm("I reviewed the selected patients for follow-up."),
      (d) =>
        api("unbooked/tasks", {
          patients: picks.map((r) => ({ patient_id: r.patient_id, digest: r.digest })),
          due_date: d.due_date,
          assignee_id: +d.assignee_id,
          request_id: key,
          confirm: !!d.confirm,
        }),
      "Assign tasks",
    );
  });
  async function recheck(id) {
    const container = $("#ub-page"),
      source = data,
      epoch = window.enamelSessionEpoch,
      filters = q;
    if (!source || !container || dirty) throw Error("Apply filters first.");
    const response = await api(path, undefined, "GET");
    if (
      !container.isConnected ||
      source !== data ||
      q !== filters ||
      epoch !== window.enamelSessionEpoch ||
      dirty
    )
      return;
    const fresh = unbookedCare.select(response.rows, filters),
      prev = view();
    const same = id
      ? fresh.list.some(
          (x) =>
            x.patient_id === id && x.digest === prev.list.find((r) => r.patient_id === id)?.digest,
        )
      : prev.list.length === fresh.list.length &&
        prev.list.every((r, i) => fresh.list[i].digest === r.digest);
    if (!same || source.as_of !== response.as_of)
      throw Error("The treatment list changed. Refresh and review it first.");
    return fresh;
  }
  action("ub-book", async (pid, id) => {
    if (!role("admin")) return;
    const fresh = await recheck(+pid);
    if (!fresh) return;
    const line = fresh.list.find((p) => p.patient_id === +pid)?.lines.find((l) => l.id === +id);
    if (!line || line.links?.length) throw Error("Review this service and its appointment links.");
    const epoch = window.enamelSessionEpoch;
    await load();
    if (
      epoch !== window.enamelSessionEpoch ||
      tab !== "Reports" ||
      $('.work-sections button[aria-pressed="true"]')?.textContent !== name
    )
      return;
    const live = records("procedures").find((p) => p.id === line.id);
    if (
      !live ||
      live.patient_id !== +pid ||
      live.status !== line.status ||
      live.fee_cents !== line.fee_cents
    )
      throw Error("Review the current service before booking.");
    day = localDate();
    window.enamelOffice.clearScope();
    scheduleProvider = "";
    scheduleRoom = "";
    scheduleMode = "day";
    go("Schedule", "", +pid);
    await act("appointment");
    const el = $("#appointment-procedures");
    if (!el || !$("#dialog").open || patientId !== +pid) return;
    el.innerHTML = appointmentProcedures(patientId, [line.id]);
    $("#fields [name=reason]").value = line.description;
    await procedureTimingSelectionChanged();
  });
  action("ub-print", async () => {
    const fresh = await recheck();
    if (!fresh) return;
    const groups = [
      ["Accepted", "accepted"],
      ["Planned", "planned"],
    ];
    paper(
      "Unscheduled treatment totals",
      `<article><h2>Unscheduled treatment</h2><p>${data.as_of} · Current filters · ${fresh.list.length} patients</p>
 ${table(
   ["Stage", "Services", "Matching fees"],
   groups.map(([label, k]) => {
     const lines = fresh.list.flatMap((x) => x.lines).filter((x) => x.status === k);
     return row([label, lines.length, money(lines.reduce((n, x) => n + x.fee_cents, 0))]);
   }),
 )}
 <h3>${money(fresh.total)} across ${fresh.count} services</h3>
 <p>${fresh.ready} ready for an internal follow-up task · ${fresh.checking} need benefit review.</p>
 <p>Recorded fees before adjustments or coverage. Only unbooked services are counted. Benefit allowances are not added together.</p></article>`,
    );
  });
  action("ub-export", async () => {
    const fresh = await recheck();
    if (!fresh) return;
    await download(
      `unscheduled-treatment-${data.as_of}`,
      [
        [
          "Chart",
          "Patient",
          "Home office",
          "Next visit",
          "Last visit",
          "Service ID",
          "Code",
          "Description",
          "Provider",
          "Status",
          "Date added",
          "Phase",
          "Fee",
          "Linked to a list",
          "Follow-up",
          "Benefit carrier",
          "Benefit year ends",
          "Benefit review",
        ],
        ...fresh.list.flatMap((p) =>
          p.lines.map((l) => [
            p.patient_id,
            p.name,
            p.home?.name || "",
            p.next || "",
            p.last || "",
            l.id,
            l.code,
            l.description,
            l.provider || "",
            l.status,
            l.date || "",
            l.case?.phase || "",
            (l.fee_cents / 100).toFixed(2),
            l.links?.length ? "Yes" : "No",
            p.task ? "Assigned" : p.held ? "Check contact" : "Open",
            p.matched?.carrier || "",
            p.matched?.through || "",
            p.matched?.review ? "Review required" : "",
          ]),
        ),
      ],
      "csv",
    );
  });
})();
