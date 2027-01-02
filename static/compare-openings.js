"use strict";
(() => {
  const {
    role,
    byId: get,
    records: rows,
    section,
    action,
    actions,
    button: b,
    select,
    check,
    notice,
    go,
  } = workspace;
  const allowed = () => role("admin", "clinician", "read_only", "receptionist");
  const writable = () =>
    role("admin", "clinician", "receptionist") &&
    !state.my_permissions?.blocked?.some((x) => x.key === "book");
  let model = null,
    results = null,
    resultState = null,
    byId = [],
    number = 0,
    error = "",
    busy = false;
  const initial = () => {
    const from = day && day > localDate() ? day : localDate();
    return {
      patient_id: patientId,
      date_from: from,
      date_to: dayOffset(from, 6),
      days: [],
      site_ids: [],
      provider: "",
      secondary_provider: "",
      operatory: "",
      start_after: "",
      finish_by: "",
      duration_minutes: 45,
      step_minutes: 15,
      offset: 0,
      preset: "",
    };
  };
  function reset() {
    model = null;
    resultState = null;
    results = null;
    byId = [];
    number++;
    error = "";
    busy = false;
  }
  window.addEventListener("enamel-logout", reset);
  const officeLabel = (x) => x.office?.name || "Unassigned";
  const full = (x) => (x.office ? `${x.office.code} · ${x.office.name}` : "Unassigned");
  const home = () => window.enamelOffice?.home(patientId)?.site_id;
  const homeTag = (x) => (home() === x.site_id ? '<span class="co-tag">Home office</span>' : "");
  const active = (kind) => rows(kind).filter((x) => x.active !== false);
  const officeNames = () => active("office_sites").sort((a, b) => a.name.localeCompare(b.name));
  const work = () => window.enamelOfficePicker?.selected();
  const choices = (kind, key, title) => {
    const catalog = rows(kind);
    const values = catalog.length
      ? active(kind).map((s) => s.name)
      : [
          ...new Set(
            [...rows("schedules"), ...rows("recurring_schedules")]
              .map((r) => r[key])
              .filter(Boolean),
          ),
        ];
    return [["", title], ...values.sort((a, b) => a.localeCompare(b)).map((n) => [n, n])];
  };
  function when(slot) {
    return `${new Date(slot.start).toLocaleDateString([], { weekday: "short", month: "short", day: "numeric", year: "numeric" })}`;
  }
  function span(slot) {
    return `${slot.start.slice(11, 16)}–${slot.end.slice(11, 16)}`;
  }
  function filters() {
    const preset = active("visit_types").map((x) => [x.id, `${x.name} · ${x.minutes} min`]);
    const selected = home(),
      companies = officeNames(),
      working = work();
    const option = (name, value, label, checked) =>
      check(name, label, `value="${value}"${checked ? " checked" : ""}`);
    return `<form id="co-search" class="co-search body">
       <div class="co-fields">
       ${field("date_from", "From date", "date", model.date_from, `required min=${localDate()}`)}
       ${field("date_to", "Through date", "date", model.date_to, `required min=${model.date_from} max=${dayOffset(model.date_from, 13)}`)}
       ${field("start_after", "Earliest start", "time", model.start_after)}
       ${field("finish_by", "Finish by", "time", model.finish_by)}
       ${select("preset", "Visit type", [["", "Custom visit"], ...preset], model.preset)}
       ${field("duration_minutes", "Minutes", "number", model.duration_minutes, "required step=5 min=5 max=720")}
       ${select(
         "step_minutes",
         "Start interval",
         [5, 10, 15, 20, 30, 60].map((n) => [n, n + " minutes"]),
         model.step_minutes,
       )}
       ${select("operatory", "Room", choices("operatories", "operatory", "All staffed rooms"), model.operatory)}
       ${select("provider", "Treating provider", choices("providers", "provider", "All working providers"), model.provider)}
       ${select("secondary_provider", "Second provider", choices("providers", "provider", "None"), model.secondary_provider)}
       </div>
       <div id="co-coverage" ${model.secondary_provider ? "" : "hidden"}>${notice("Both providers need coverage at the same office. The second provider may cover another chair. Check locations for unassigned rooms, which still share visiting hours across the practice.")}</div>
       <fieldset class="co-places"><legend>Offices</legend><div class="co-checks">
         ${[...companies.map((x) => [x.id, x.name + (x.id === selected ? " · Home office" : "")]), [0, "Unassigned rooms"]].map(([id, name]) => option("site", id, name, model.site_ids.includes(id))).join("")}
       </div><div class="actions">${b("All offices", "co-scope:all")}${selected ? b("Home office only", "co-scope:home") : ""}${working ? b("Working office only", "co-scope:working") : ""}</div></fieldset>
       <fieldset><legend>Weekdays</legend><div class="co-checks">${["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"].map((title, i) => option("weekday", i + 1, title, model.days.includes(i + 1))).join("")}</div></fieldset>
       <div class="co-bar"><span class="muted">Leave offices or weekdays blank to include all. Times follow the practice clock. Search up to 14 days.</span>
       <div class="actions">${b("Reset", "co-reset")}<button type="submit" ${busy ? "disabled" : ""}>${busy ? "Searching…" : "Find openings"}</button></div></div>
      </form>`;
  }
  const choose = (slot) => {
    const index = byId.push(slot) - 1;
    return writable() ? b("Book opening", "co-pick:" + index, "") : "";
  };
  const assigned = (slot) => [slot.provider, slot.secondary_provider].filter(Boolean).join(" + ");
  function display() {
    byId = [];
    if (error) return `<div class="body" role="alert">${notice(error)}</div>`;
    if (!results)
      return `<div class="body">${notice(busy ? "Checking current bookings, holds and working hours." : "Search for available time in rooms with working hours. Results do not reserve an appointment.")}</div>`;
    const { slots, offices, total, limit, offset } = results;
    const summary = offices
      .map((o) => {
        const x = o.first;
        return `<article><h4>${esc(full(o))} ${homeTag(o)}</h4>${
          x
            ? `<time>${esc(when(x))} · ${span(x)}</time><span>${esc(assigned(x))} · ${esc(x.operatory)}</span><small>${esc(o.office?.address || "")}</small>`
            : "<p>No opening in this range</p>"
        }
         <div class="co-bar"><span class="muted">${o.count} ${o.count === 1 ? "option" : "options"}</span>${x ? choose(x) : ""}</div></article>`;
      })
      .join("");
    const records = table(
      ["Day", "Time", "Office", "Provider / room", ""],
      slots.map((x) =>
        row([
          esc(when(x)),
          `<b>${span(x)}</b>`,
          `${esc(officeLabel(x))} ${homeTag(x)}`,
          `${esc(assigned(x))}<small>${esc(x.operatory)}</small>`,
          choose(x),
        ]),
      ),
    );
    return `${summary ? `<div class="co-summaries">${summary}</div>` : ""}
      ${
        total
          ? `${slots.length ? records : ""}<div class="co-bar body"><span>${slots.length ? offset + 1 : 0}–${offset + slots.length} of ${total} options</span>${actions(
              offset ? b("Previous times", "co-page:-1") : "",
              offset + limit < total ? b("More times", "co-page:1") : "",
            )}</div>`
          : `<div class="body">${notice("No matching openings. Try a wider time range, additional offices or another weekday. Check provider and room working hours in Manage.")}</div>`
      }
      <p class="body muted">Each option covers one visit. Overlapping starts are alternatives. Booking checks availability and the office again.</p>`;
  }
  function draw() {
    if (results && resultState !== state.workspace_token) {
      results = null;
      byId = [];
      model.offset = 0;
    }
    if (!model || model.patient_id !== patientId) {
      reset();
      model = initial();
    }
    const p = current();
    if (!p || !["active", "prospective"].includes(p.status || "active"))
      return notice("Choose an active patient to compare appointment times.");
    return `<div class="co-wrap">${toolbar("Compare openings", `${esc(p.name)} · ${home() ? `Home office ${esc(window.enamelOffice.siteName(home()))}` : "No home office assigned"}`, b("Back to chair view", "co-chair"))}
      ${panel("Working hours and patient availability", filters())}
      <div id="co-results" tabindex="-1" aria-live="polite">${panel("First opening per office", display())}</div>${window.enamelTravel.summary()}</div>`;
  }
  section("Schedule", "Appointments", "Compare openings", draw, allowed);
  action("co-chair", () => go("Schedule", "Chair view"));
  action("co-reset", () => {
    reset();
    render();
  });
  action("co-scope", (scope) => {
    const id = scope === "working" ? work() : scope === "home" ? home() : null;
    const form = $("#co-search");
    for (const node of form.querySelectorAll("[name=site]"))
      node.checked = !!id && Number(node.value) === id;
    invalidate(form);
  });
  function read(form) {
    const d = new FormData(form);
    return {
      patient_id: patientId,
      date_from: d.get("date_from"),
      date_to: d.get("date_to"),
      start_after: d.get("start_after"),
      finish_by: d.get("finish_by"),
      duration_minutes: Number(d.get("duration_minutes")),
      step_minutes: Number(d.get("step_minutes")),
      provider: d.get("provider"),
      operatory: d.get("operatory"),
      secondary_provider: d.get("secondary_provider"),
      preset: d.get("preset"),
      days: d.getAll("weekday").map(Number),
      site_ids: d.getAll("site").map(Number),
      offset: 0,
    };
  }
  function invalidate(form) {
    model = read(form);
    form.querySelector("#co-coverage").hidden = !model.secondary_provider;
    number++;
    results = null;
    error = "";
    byId = [];
    busy = false;
    const btn = form.querySelector("button[type=submit]");
    btn.disabled = false;
    btn.textContent = "Find openings";
    const result = $("#co-results");
    if (result) result.innerHTML = panel("First opening per office", display());
  }
  document.addEventListener("input", (event) => {
    const el = event.target,
      form = el.closest("#co-search");
    if (!form) return;
    const f = form.elements;
    if (el === f.preset) {
      const t = get("visit_types", el.value);
      if (t) {
        f.duration_minutes.value = t.minutes;
        f.provider.value = t.provider || "";
        f.operatory.value = t.room || "";
      }
    }
    if (el === f.date_from && el.value) {
      const max = dayOffset(el.value, 13);
      f.date_to.min = el.value;
      f.date_to.max = max;
      if (f.date_to.value < el.value || f.date_to.value > max)
        f.date_to.value = dayOffset(el.value, 6);
    }
    invalidate(form);
  });
  async function search(q) {
    const tick = ++number,
      epoch = window.enamelSessionEpoch,
      token = state.workspace_token;
    model = q;
    results = null;
    busy = true;
    error = "";
    const payload = { ...q };
    delete payload.preset;
    render();
    const container = $("#co-results");
    if (!container) return;
    try {
      const next = await api("scheduling/compare", payload);
      if (tick !== number || epoch !== window.enamelSessionEpoch) return;
      if (!container.isConnected) return;
      resultState = token;
      results = next;
      if (token !== state.workspace_token) {
        results = null;
        error = "Schedule data changed. Search again.";
      }
    } catch (ex) {
      if (tick === number && epoch === window.enamelSessionEpoch) error = ex.message;
    } finally {
      if (tick === number && epoch === window.enamelSessionEpoch) {
        busy = false;
        if ($("#co-search") && model?.patient_id === patientId) {
          render();
          const output = $("#co-results");
          output?.focus({ preventScroll: true });
          output?.scrollIntoView({ block: "nearest" });
        }
      }
    }
  }
  document.addEventListener("submit", (e) => {
    if (e.target.id !== "co-search") return;
    e.preventDefault();
    if (!busy) search(read(e.target));
  });
  action("co-page", (step) => {
    if (!results || model.patient_id !== patientId) return;
    return search({ ...model, offset: Math.max(0, model.offset + Number(step) * results.limit) });
  });

  window.enamelOpeningSearch = {
    async look(provider, date, site, start, finish, minutes) {
      if (
        !allowed() ||
        !current() ||
        !["active", "prospective"].includes(current().status || "active")
      )
        throw Error("Choose an active patient to check a provider’s free time.");
      if (
        !choices("providers", "provider", "All working providers").some(
          ([name]) => name === provider,
        )
      )
        throw Error("Select an active provider with working hours.");
      if (site && !officeNames().some((o) => o.id === site))
        throw Error("This office is archived. Review the location first.");
      reset();
      model = {
        ...initial(),
        date_from: date,
        date_to: date,
        provider,
        site_ids: site === null ? [] : [site],
        start_after: start,
        finish_by: finish,
        duration_minutes: minutes,
        step_minutes: 5,
      };
      go("Schedule", "Compare openings");
      await search(model);
    },
  };
  action("co-pick", async (index) => {
    const selected = byId[Number(index)],
      preset = get("visit_types", model?.preset);
    if (!selected || selected.patient_id !== patientId || !writable())
      throw Error("Choose a patient and compare openings again.");
    const epoch = window.enamelSessionEpoch;
    day = selected.start.slice(0, 10);
    await window.enamelCalendar.beginVisit(selected);
    if (
      !$("#dialog").open ||
      epoch !== window.enamelSessionEpoch ||
      patientId !== selected.patient_id
    )
      return;
    const f = $("#form").elements;
    if (
      f.provider.value !== selected.provider ||
      f.operatory.value !== selected.operatory ||
      Number(f.patient_id.value) !== patientId ||
      f.secondary_provider.value !== selected.secondary_provider
    ) {
      $("#dialog").close();
      throw Error("Schedule choices changed. Refresh the workspace and try again.");
    }
    if (preset?.active && f.visit_type_id) {
      f.visit_type_id.value = preset.id;
      f.reason.value = preset.reason;
      f.priority.value = preset.priority;
    }
    const expected = document.createElement("input");
    expected.type = "hidden";
    expected.name = "expected_search_office";
    expected.value = selected.expected_search_office;
    $("#fields").append(expected);
    const banner = document.createElement("div");
    banner.className = "wide co-selection";
    banner.textContent = `Selected opening · ${full(selected)} · ${when(selected)} · ${span(selected)}. To change the patient, room or date, compare openings again.`;
    $("#fields").prepend(banner);
  });
})();
