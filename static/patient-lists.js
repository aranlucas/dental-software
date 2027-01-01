"use strict";
(() => {
  const {
    role,
    button: b,
    section,
    action,
    check,
    dialog,
    notice,
    select,
    actions,
    confirm,
    requestId,
    download,
    records: rows,
    go,
    paper,
    facts,
  } = workspace;
  const finance = () => role("admin", "billing", "read_only");
  const clinical = () => role("admin", "clinician", "read_only");
  const labels = () => ({
    name: "Patient name",
    dob: "Date of birth",
    age: "Age",
    status: "Patient status",
    family: "Household role",
    phone: "Phone",
    email: "Email",
    address: "Mailing address",
    city: "City",
    postal_code: "Postal code",
    language: "Language",
    text: "Text consent",
    contact: "Contact preference",
    provider: "Primary provider",
    site: "Home office",
    joined: "Chart opened",
    first: "First completed visit",
    last: "Last completed visit",
    next: "Next appointment",
    next_provider: "Next provider",
    missed: "Broken visits",
    recall: "Earliest open recall",
    recall_kind: "Recall type",
    last_contact: "Last communication",
    tasks: "Open tasks",
    ...(clinical()
      ? {
          planned: "Planned services",
          accepted: "Accepted services",
          completed: "Completed services",
        }
      : {}),
    ...(finance() ? { balance: "Balance", coverage: "Current plans" } : {}),
  });
  const initial = () => ({
    filters: { status: "active" },
    columns: ["name", "phone", "last", "next", "recall"],
    sort: "name",
    descending: false,
  });
  let scope = initial(),
    result = null,
    selected = new Set(),
    index = 0,
    latest = 0,
    message = "";
  const limit = 30;
  function clear() {
    scope = initial();
    result = null;
    selected.clear();
    index = 0;
    latest++;
    message = "";
  }
  window.addEventListener("enamel-logout", clear);
  window.addEventListener("pagehide", clear);
  const f = () => scope.filters;
  const currentValue = (k) => f()[k] ?? "";
  const options = (k, title, items) => select(k, title, [["", "Any"], ...items], currentValue(k));
  const value = (k, title, type = "text", extra = "") =>
    field(k, title, type, currentValue(k), extra);
  const numbers = (k, label, min, max) => value(k, label, "number", `min="${min}" max="${max}"`);
  const dates = (k, label) =>
    value(k + "_from", `${label} from`, "date") + value(k + "_to", `${label} through`, "date");
  const amt = (k, label) =>
    field(
      k,
      label,
      "text",
      Number.isInteger(f()[k]) ? (f()[k] / 100).toFixed(2) : "",
      'inputmode="decimal"',
    );
  const providers = () =>
    [
      ...new Set(
        [
          ...rows("providers").map((p) => p.name),
          ...rows("patients").map((p) => p.primary_provider),
          ...rows("appointments").map((a) => a.provider),
          currentValue("provider"),
          currentValue("next_provider"),
        ].filter(Boolean),
      ),
    ].sort();
  const fold = (name, html) => {
    const n = [...html.matchAll(/name="(\w+)"/g)].filter((m) => f()[m[1]] !== undefined).length;
    return `<details class="pl-fold" ${n ? "open" : ""}><summary>${esc(name)}${n ? ` · ${n} applied` : ""}</summary><div class="pl-fields">${html}</div></details>`;
  };
  const saved = () => rows("patient_list_views");
  const heading = () =>
    toolbar(
      "Patient lists",
      "Filter charts, review matches and organize internal follow-up.",
      actions(b("Clear filters", "pl-clear"), b("Run list", "pl-run", "")),
    );
  function filters() {
    const home = [[0, "Unassigned"], ...rows("office_sites").map((site) => [site.id, site.name])];
    const contact = [
      ["phone", "Has phone"],
      ["no_phone", "Missing phone"],
      ["email", "Has email"],
      ["no_email", "Missing email"],
      ["neither", "No phone or email"],
      ["address", "Has street address"],
      ["no_address", "Missing street address"],
    ];
    const birthdays = Array.from({ length: 12 }, (_, i) => [
      i + 1,
      new Date(2025, i, 10).toLocaleString("en", { month: "long" }),
    ]);
    const personal = saved().length
      ? `<div class="pl-saved">${select("pl_view", "My lists", [["", "Choose a saved list"], ...saved().map((v) => [v.id, v.name])], "", "id=pl-saved")}${b("Open saved list", "pl-open")}${b("Archive list", "pl-archive")}</div>`
      : "";
    const basics =
      value("search", "Name, chart ID, phone or email") +
      options("status", "Patient status", [
        "active",
        "prospective",
        "inactive",
        "archived",
        "deceased",
      ]) +
      options("site_id", "Home office", home) +
      options("provider", "Primary provider", providers());
    const person =
      numbers("age_min", "Minimum age", 0, 150) +
      numbers("age_max", "Maximum age", 0, 150) +
      options("birthday", "Birthday month", birthdays) +
      options("family", "Household role", [
        ["head", "Self-guarantor"],
        ["dependent", "Dependent"],
      ]) +
      value("language", "Language") +
      value("city", "City") +
      value("postal_code", "Postal code starts with") +
      dates("joined", "Chart opened");
    const visits =
      options("visits", "Visit history", [
        ["never", "No completed visit"],
        ["returning", "Completed a visit"],
        ["booked", "Upcoming or in progress"],
        ["unbooked", "No next appointment"],
        ["missed", "Has a broken visit"],
      ]) +
      options("next_provider", "Next provider", providers()) +
      dates("first", "First completed visit") +
      dates("last", "Last completed visit") +
      dates("next", "Next appointment") +
      options("recall", "Recall status", [
        ["open", "Open recall"],
        ["overdue", "Overdue"],
        ["due_today", "Due today"],
        ["scheduled", "Scheduled"],
        ["none", "No open or scheduled recall"],
      ]) +
      dates("recall", "Earliest open recall");
    const outreach =
      options("contact", "Contact details", contact) +
      options("text", "Text permission", [
        ["yes", "Granted"],
        ["no", "Declined"],
        ["unknown", "Unknown"],
      ]) +
      options("open_tasks", "Open tasks", ["yes", "no"]) +
      dates("last_contact", "Last communication");
    const services = clinical()
      ? fold(
          "Treatment",
          value("code", "Procedure code") +
            options("service", "Treatment status", [
              ["outstanding", "Planned or accepted"],
              "planned",
              "accepted",
              "completed",
            ]) +
            dates("code", "Procedure date"),
        )
      : "";
    const amounts = finance()
      ? fold(
          "Account & coverage",
          amt("balance_min", "Minimum balance ($)") +
            amt("balance_max", "Maximum balance ($)") +
            options("coverage", "Currently enrolled", ["yes", "no"]) +
            options(
              "plan_id",
              "Plan on file",
              rows("insurance_plans").map((p) => [p.id, `${p.carrier} · ${p.plan_name}`]),
            ),
        )
      : "";
    return `${heading()}${personal}<div class="migrate-card" id="pl-builder"><div class="pl-fields">${basics}</div>${fold("Demographics & household", person)}${fold("Visits & recall", visits)}${fold("Contact & follow-up", outreach)}${services}${amounts}
 <details class="pl-fold"><summary>Displayed columns · ${scope.columns.length}</summary><div class="pl-columns">${Object.entries(
   labels(),
 )
   .map(([key, title]) =>
     check(
       `col_${key}`,
       title,
       `data-list-field="${key}" ${scope.columns.includes(key) ? "checked" : ""} ${key === "name" ? "disabled" : ""}`,
     ),
   )
   .join("")}</div></details>
 <p>All criteria must match. Leave a filter blank for any value. Visit ranges include both dates. Treatment filters match the same service and use the completion date when complete or creation date when open. Contact permission is separate from a saved phone number.</p>
 ${actions(b("Show matches", "pl-run", ""))}</div>`;
  }
  function values() {
    const form = $("#pl-builder"),
      filters = {};
    for (const el of form.querySelectorAll("select,input:not([type=checkbox])")) {
      if (!el.reportValidity()) throw Error("Check the highlighted filter.");
      const k = el.name,
        v = el.value.trim();
      if (!v) continue;
      if (k.startsWith("balance_")) {
        if (!/^[+-]?\d+(?:\.\d{1,2})?$/.test(v))
          throw Error("Enter signed dollars and up to two decimal places.");
        filters[k] = Math.round(Number(v) * 100);
      } else
        filters[k] = ["age_min", "age_max", "site_id", "birthday", "plan_id"].includes(k)
          ? Number(v)
          : v;
    }
    const columns = [...form.querySelectorAll("[data-list-field]:checked")].map(
      (c) => c.dataset.listField,
    );
    return {
      filters,
      columns,
      sort: columns.includes(scope.sort) ? scope.sort : "name",
      descending: columns.includes(scope.sort) && scope.descending,
    };
  }
  async function run(query, keepChecked = false) {
    const el = $("#pl-page"),
      epoch = window.enamelSessionEpoch,
      request = ++latest;
    const data = await api("patient-lists/run", query);
    if (!el?.isConnected || epoch !== window.enamelSessionEpoch || request !== latest) return;
    if (keepChecked && selected.size) {
      const live = new Set(data.rows.map((row) => row.id));
      if ([...selected].some((id) => !live.has(id)))
        throw Error("The current matches changed. Rerun the list and review the selected charts.");
    } else selected.clear();
    scope = query;
    result = data;
    index = 0;
    message = "";
    render();
    $("#pl-page").scrollIntoView({ block: "start" });
  }
  const cell = (r, k) =>
    r[k] == null || r[k] === "" ? "—" : k === "balance" ? money(r[k]) : String(r[k]);
  const pageRows = () => result.rows.slice(index, index + limit);
  const criteria = () =>
    Object.entries(f())
      .map(([k, v]) => {
        if (k === "site_id") v = rows("office_sites").find((s) => s.id === v)?.name || "Unassigned";
        if (k === "plan_id")
          v = rows("insurance_plans").find((s) => s.id === v)?.plan_name || "Unavailable plan";
        if (k.startsWith("balance_")) v = money(v);
        return `${k.replaceAll("_", " ")} · ${String(v).replaceAll("_", " ")}`;
      })
      .join("   /   ") || "All charts";
  const writable = () => !role("read_only");
  function display() {
    const all = result.total,
      cols = scope.columns,
      names = labels();
    const title = toolbar(
      `${all} matching chart${all === 1 ? "" : "s"}`,
      `${esc(result.day)} · ${esc(criteria())}`,
      actions(
        b("Edit filters", "pl-back"),
        b("Rerun list", "pl-refresh"),
        writable() ? b("Save list", "pl-save") : "",
      ),
    );
    const header = cols
      .map(
        (k) =>
          `<th scope="col" ${scope.sort === k ? `aria-sort="${scope.descending ? "descending" : "ascending"}"` : ""}>${b(`${names[k]}${scope.sort === k ? (scope.descending ? " ↓" : " ↑") : ""}`, `pl-sort:${k}`, "pl-sort")}</th>`,
      )
      .join("");
    const items = pageRows()
      .map(
        (r) =>
          `<tr><td><input type="checkbox" aria-label="Select ${esc(r.name)} chart ${r.id}" data-list-id="${r.id}" ${selected.has(r.id) ? "checked" : ""}></td>${cols.map((k) => `<td>${k === "name" ? b(`${r.name} · #${r.id}`, `pl-chart:${r.id}`, "pl-sort") : esc(cell(r, k))}</td>`).join("")}</tr>`,
      )
      .join("");
    return (
      title +
      (message ? notice(message) : "") +
      (!all
        ? notice(
            "No charts match these filters. Adjust the dates or conditions and run the list again.",
          )
        : `<div class="migrate-card pl-result"><div class="pl-tools">${b("Select page", "pl-mark")}${b("Clear selection", "pl-unmark")}<strong id="pl-count">${selected.size} selected</strong></div>
 <div class="pl-grid" role="region" aria-label="Patient list results" tabindex="0"><table><thead><tr><th scope="col">Select</th>${header}</tr></thead><tbody>${items}</tbody></table></div>
 <div class="pl-tools"><span>${index + 1}–${Math.min(all, index + limit)} of ${all}</span>${b("Previous", "pl-prev", "secondary", index ? "" : "disabled")}${b("Next", "pl-next", "secondary", index + limit >= all ? "disabled" : "")}</div>
 <div class="pl-tools">${b("Export CSV", "pl-csv")}${b("Print list", "pl-print")}${role("admin")?b("Draft campaign","pl-campaign"):""}${writable() ? b("Prepare letters", "pl-write") + b("Assign follow-up", "pl-assign", "") : ""}</div><p>Export and print use checked rows, or all matches when none are checked. Staff follow-up requires 1–100 selected active or prospective charts. No messages are sent.</p></div>`)
    );
  }
  function draw() {
    return `<section class="migration" id="pl-page">${result ? display() : filters()}</section>`;
  }
  document.addEventListener("change", (e) => {
    const id = Number(e.target?.dataset?.listId);
    if (!id || !result || !$("#pl-count")) return;
    if (e.target.checked) selected.add(id);
    else selected.delete(id);
    $("#pl-count").textContent = `${selected.size} selected`;
  });
  action("pl-run", () => run(values()));
  action("pl-back", () => {
    result = null;
    selected.clear();
    render();
  });
  action("pl-refresh", () => run(scope));
  action("pl-clear", () => {
    clear();
    render();
  });
  action("pl-prev", () => {
    index = Math.max(0, index - limit);
    render();
  });
  action("pl-next", () => {
    if (index + limit < result.total) index += limit;
    render();
  });
  action("pl-sort", (sort) =>
    run({ ...scope, sort, descending: sort === scope.sort ? !scope.descending : false }, true),
  );
  action("pl-chart", (id) => go("Patients", "Overview", Number(id)));
  action("pl-mark", () => {
    pageRows().forEach((r) => selected.add(r.id));
    render();
  });
  action("pl-unmark", () => {
    selected.clear();
    render();
  });
  const displayed = () => result.rows.filter((r) => !selected.size || selected.has(r.id));
  action("pl-csv", () =>
    download(
      "patient-list",
      [
        ["Chart ID", ...scope.columns.map((k) => labels()[k])],
        ...displayed().map((r) => [
          r.id,
          ...scope.columns.map((k) => (k === "balance" ? r[k] / 100 : (r[k] ?? ""))),
        ]),
      ],
      "csv",
    ),
  );
  action("pl-print", () => {
    const subset = displayed();
    paper(
      "Patient list",
      `<article><h2>Patient list · ${esc(result.day)}</h2><p>${esc(criteria())}</p><p>${subset.length} of ${result.total} matching charts</p>${table(
        ["Chart", ...scope.columns.map((k) => esc(labels()[k]))],
        subset.map((r) => row([r.id, ...scope.columns.map((k) => esc(cell(r, k)))])),
      )}</article>`,
    );
  });
  action("pl-save", () =>
    dialog(
      "Save patient list",
      field("name", "List name", "text", "", "maxlength=80 required") +
        `<div class="wide">${notice("Only you can reopen this list in the workspace. It saves criteria and columns. Results refresh when you run it.")}</div>`,
      (d) => api("patient-lists/save", { name: d.name, scope }),
      "Save criteria",
    ),
  );
  function chosen() {
    const row = saved().find((v) => v.id === Number($("#pl-saved").value));
    if (!row) throw Error("Choose a saved list first.");
    return row;
  }
  action("pl-open", () => run(chosen().scope));
  action("pl-archive", () => {
    const row = chosen();
    dialog(
      "Archive patient list",
      confirm(`Remove "${row.name}" from my lists.`),
      () => api("patient-lists/archive", { id: row.id }),
      "Confirm archive",
    );
  });

 action("pl-campaign",()=>{
   if(!selected.size||selected.size>500)throw Error("Select 1–500 charts to draft a campaign.");
   window.enamelCampaignEditor.fromList(scope,displayed().map(r=>r.id));
 })
   action("pl-write", () => {
    if (!selected.size || selected.size > 50) throw Error("Select 1–50 charts for correspondence.");
    window.enamelLetters.compose(
      displayed().map((r) => r.id),
      true,
    );
  });
  action("pl-assign", () => {
    if (!selected.size || selected.size > 100) throw Error("Select 1–100 charts for follow-up.");
    const patients = displayed();
    if (patients.some((p) => !p.eligible))
      throw Error("Follow-up tasks are available only for active or prospective patients.");
    const team = [
      ["", "Unassigned"],
      ...rows("team")
        .filter((r) => r.role !== "read_only")
        .map((a) => [a.id, a.name]),
    ];
    const ref = requestId(),
      request = result,
      view = scope;
    dialog(
      "Assign follow-up",
      `<div class="wide">${notice("Each selected patient will have one staff review task. Existing open review tasks will be skipped. Check consent before outreach.")}
 ${facts({ Charts: patients.length, Selection: patients.map((r) => `${r.name} #${r.id}`).join(", ") })}</div>${select("owner", "Assign to", team)}${field("due_date", "Review by", "date", localDate(), `required min="${localDate()}"`)}${confirm("I checked the selected patients and assignee.")}`,
      async (d) => {
        const res = await api("patient-lists/tasks", {
          patient_ids: patients.map((r) => r.id),
          scope: view,
          digest: request.digest,
          due_date: d.due_date,
          assignee_id: Number(d.owner) || null,
          request_id: ref,
          confirmed: true,
        });
        if (result !== request) return;
        selected.clear();
        message = `Created ${res.task_ids.length} follow-up task(s). Skipped ${res.skipped.length} already open.`;
        try {
          const updated = await api("patient-lists/run", view);
          if (result === request) {
            result = updated;
            index = 0;
          }
        } catch {
          if (result === request) message += " Rerun the list to update matches.";
        }
      },
      "Create tasks",
      true,
    );
  });
  section("Patients", "Directory", "Patient lists", draw);
})();
