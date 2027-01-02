"use strict";
(() => {
  const { button: b, action, go } = workspace;
  const fresh = () => ({ q: "", date_from: "", date_to: "", kind: "", teeth: "" });
  const chartRoles = () => workspace.role("admin", "clinician", "read_only");
  let active = fresh(),
    owner = 0,
    offset = 0,
    request = 0;
  const key = () => $("#clinical-history-results");
  const pageSize = 25;
  const controls = { q: "query", teeth: "teeth", date_from: "from", date_to: "to", kind: "kind" };
  const control = (k) => $("#history-" + controls[k]);
  function set(f) {
    active = f;
    offset = 0;
    owner = patientId;
  }
  function reset() {
    owner = 0;
    active = fresh();
    offset = 0;
    request++;
  }
  window.addEventListener("enamel-logout", reset);
  function read() {
    const result = fresh();
    for (const k in controls) result[k] = control(k).value.trim();
    result.teeth = noteSitesModel.parse(result.teeth).join(",");
    return result;
  }
  function apply(f) {
    for (const k in controls) control(k).value = f[k];
    set(f);
  }
  function describeFilters(f) {
    return (
      [
        f.teeth
          ? `${f.teeth.includes(",") ? "Teeth" : "Tooth"} ${f.teeth.split(",").join(", ")}`
          : "",
        f.kind ? clinicalRecordKinds()[f.kind] : "",
        f.date_from || f.date_to ? `${f.date_from || "Beginning"} – ${f.date_to || "Now"}` : "",
        f.q ? `“${f.q}”` : "",
      ]
        .filter(Boolean)
        .join(" · ") || "All clinical records"
    );
  }
  const content = (item) => {
    const r = item.record;
    const title =
      r.measurements ||
      r.title ||
      r.description ||
      r.assessment ||
      r.allergies ||
      r.reason ||
      r.body ||
      r.note ||
      r.notes ||
      r.finding ||
      r.provider ||
      "Record";
    const ids = r.tooth_numbers?.length ? r.tooth_numbers.join(", ") : r.tooth || "";
    const details = [
      `#${item.id}`,
      ids ? `${r.tooth_numbers?.length > 1 ? "Teeth" : "Tooth"} ${ids}` : "",
      r.provider,
      item.kind === "procedure_consents" ? r.action : "",
      r.secondary_provider ? `Additional provider ${r.secondary_provider}` : "",
    ]
      .filter(Boolean)
      .join(" · ");
    return `<details class="ch-entry"><summary><strong>${esc(title)}</strong><small>${esc(details)}</small>${item.matched_teeth?.length ? `<span class="ch-matches">Matched · ${esc(item.matched_teeth.join(", "))}</span>` : ""}</summary></details>`;
  };
  function display(data, scope, target) {
    const kind = clinicalRecordKinds();
    const footer = `<div class="body actions"><span class="muted">${data.total} ${data.total === 1 ? "record" : "records"} · ${data.total ? data.offset + 1 : 0}–${Math.min(data.offset + data.events.length, data.total)}</span>${data.offset > 0 ? b("Previous", "ch-step:-1") : ""}${data.offset + data.events.length < data.total ? b("Next", "ch-step:1") : ""}</div>`;
    target.innerHTML =
      `<div class="ch-summary" role="status">${esc(describeFilters(scope))}</div>` +
      (data.events.length
        ? table(
            ["Clinical date", "Type", "Record"],
            data.events.map((e) =>
              row([
                esc(e.date),
                esc(kind[e.kind] || e.kind) +
                  (e.record.status ? `<small>${badge(e.record.status)}</small>` : ""),
                content(e),
              ]),
            ),
          )
        : `<div class="empty">No matching clinical records.</div>`) +
      footer;
    // Keep detailed tables for large periodontal charts out of the DOM until opened.
    target.querySelectorAll(".ch-entry").forEach((el, i) => {
      el.addEventListener("toggle", () => {
        if (el.open && el.isConnected && !el.querySelector("article"))
          el.insertAdjacentHTML("beforeend", clinicalPrintRecord(data.events[i]));
      });
    });
  }
  async function loadHistory() {
    const generation = ++request,
      pid = patientId,
      epoch = window.enamelSessionEpoch,
      target = key(),
      scope = { ...active };
    if (!target || !pid || !chartRoles() || pid !== owner) return;
    const current = () =>
      generation === request &&
      pid === patientId &&
      epoch === window.enamelSessionEpoch &&
      target === key();
    const query = new URLSearchParams({ offset: String(offset), limit: String(pageSize) });
    for (const [k, v] of Object.entries(scope)) if (v) query.set(k, v);
    target.innerHTML = `<div class="empty" role="status">Loading clinical history…</div>`;
    try {
      const response = await fetch(`/api/patients/${pid}/clinical-history?${query}`);
      if (!response.ok) throw await responseError(response);
      const data = await response.json();
      if (!current() || data.patient_id !== pid) return;
      display(data, scope, target);
    } catch (error) {
      if (current())
        target.innerHTML = `<div class="empty" role="alert">${esc(error.message)}</div>`;
    }
  }
  function draw() {
    if (!current() || !chartRoles()) return "";
    if (patientId !== owner) set(fresh());
    const token = ++request;
    setTimeout(() => {
      if (token === request) loadHistory();
    }, 0);
    const types = Object.entries(clinicalRecordKinds()).sort((a, b) => a[1].localeCompare(b[1]));
    return panel(
      "Clinical history",
      `<div class="body ch-tools" id="history-tools">
      <div class="ch-fields"><label>Search clinical history<input id="history-query" type="search" placeholder="Text or provider" maxlength="500" value="${esc(active.q)}"></label>
        <label>Teeth<input aria-label="Clinical history teeth" id="history-teeth" placeholder="All or 2, 6-9, B" maxlength="500" value="${esc(active.teeth)}"></label>
        <label>From date<input aria-label="Clinical history from date" type="date" id="history-from" value="${esc(active.date_from)}"></label>
        <label>Through date<input aria-label="Clinical history through date" type="date" id="history-to" value="${esc(active.date_to)}"></label>
        <label>Clinical record type<select id="history-kind"><option value="">All record types</option>${types.map(([k, v]) => `<option value="${k}"${active.kind === k ? " selected" : ""}>${esc(v)}</option>`).join("")}</select></label>
      </div>
      <div class="actions">${b("Search history", "ch-search", "")}${b("Today only", "ch-days:1")}${b("Last 30 days", "ch-days:30")}${b("Reset history", "ch-reset")}${btn("Review / print history", "clinical-print-review", "secondary")}</div>
      <small>Filter by exact Universal tooth IDs or ranges. Matching records retain their other sites. Expand any entry for details.</small>
      </div><div id="clinical-history-results"><div class="empty">Loading clinical history…</div></div>`,
    );
  }
  function run(days) {
    clinicalPrintRequest++;
    try {
      const f = read();
      if (days) {
        f.date_to = localDate();
        f.date_from = dayOffset(f.date_to, 1 - Number(days));
      }
      apply(f);
      return loadHistory();
    } catch (e) {
      request++;
      key().innerHTML = `<div class="empty" role="alert">${esc(e.message)}</div>`;
    }
  }
  // A new search supersedes a slow request. Keep the control available for corrections.
  action("ch-search", () => {
    void run();
  });
  action("ch-days", (days) => run(days));
  action("ch-reset", () => {
    clinicalPrintRequest++;
    apply(fresh());
    return loadHistory();
  });
  action("ch-step", (step) => {
    clinicalPrintRequest++;
    offset = Math.max(0, offset + Number(step) * pageSize);
    key().scrollIntoView({ block: "start" });
    return loadHistory();
  });
  document.addEventListener("input", (e) => {
    if (e.target.closest("#history-tools")) clinicalPrintRequest++;
  });
  document.addEventListener("keydown", (e) => {
    if (e.key === "Enter" && !e.isComposing && e.target.matches("#history-query,#history-teeth")) {
      e.preventDefault();
      run();
    }
  });
  function open(teeth) {
    if (!teeth.length || !current() || !chartRoles())
      throw Error("Select a chart and at least one tooth.");
    const numbers = noteSitesModel.parse(teeth.join(","));
    set({ ...fresh(), teeth: numbers.join(",") });
    go("Chart", "Chart & history");
    $("#history-tools")?.scrollIntoView({ block: "start" });
  }
  action("ch-tooth", (id) => open([id]));
  window.enamelChartHistory = {
    panel: draw,
    read,
    set,
    open,
    inspector: (t) => (chartRoles() ? b("History for " + t, "ch-tooth:" + t) : ""),
  };
})();
