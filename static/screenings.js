"use strict";
(() => {
  const {
    role,
    button: b,
    section,
    action,
    select,
    notice,
    check,
    confirm,
    dialog,
    requestId,
    paper,
    go,
    facts,
    download,
    records: rows,
    byId: get,
    actions,
  } = workspace;
  const title = "Screenings",
    kind = "sextant_screenings",
    read = () => role("admin", "clinician", "read_only"),
    write = () =>
      role("admin", "clinician") &&
      !state.my_permissions?.blocked?.some((r) => r.key === "clinical");
  const methods = {
    PSR: "Periodontal screening and recording",
    BPE: "Basic periodontal examination",
    BEWE: "Basic erosive wear examination",
  };
  const names = {
    ur: "Upper right",
    ua: "Upper anterior",
    ul: "Upper left",
    lr: "Lower right",
    la: "Lower anterior",
    ll: "Lower left",
  };
  const keys = Object.keys(names),
    codes = Object.keys(methods);
  let mode = "PSR",
    activeId = null,
    compareId = null,
    chartId = null;
  const clear = () => {
    activeId = compareId = null;
  };
  window.addEventListener("enamel-logout", () => {
    clear();
    chartId = null;
    mode = "PSR";
  });
  function revisions(list) {
    const after = new Map(list.filter((r) => r.supersedes_id).map((r) => [r.supersedes_id, r.id]));
    return list
      .map((r) => ({ ...r, replaced: after.get(r.id) }))
      .sort((a, b) => b.service_date.localeCompare(a.service_date) || b.id - a.id);
  }
  const live = (e) => !e.void && !e.replaced;
  const history = () => (read() ? revisions(related(kind)) : []);
  const latest = (scheme) => history().find((e) => e.scheme === scheme && live(e));
  const record = (id) => history().find((e) => e.id === Number(id));
  const status = (e) => (e.void ? "Retracted" : e.replaced ? "Superseded" : "Signed");
  const isCurrent = (e) => latest(e.scheme)?.id === e.id;
  const due = (e) =>
    e.next_date
      ? (e.next_date < localDate()
          ? "Overdue"
          : e.next_date === localDate()
            ? "Due today"
            : "Review due") +
        " · " +
        e.next_date
      : "No review date";
  const code = (r) => (r?.score == null ? "—" : r.score + (r.star ? "*" : ""));
  const signed = (e) => `${e.service_date} · ${e.provider} · #${e.id}`;
  function matrix(e, base) {
    return `<div class="sx-orientation"><span>Patient’s right</span><span>Patient’s left</span></div><div class="sx-grid">${e.scores
      .map((r, i) => {
        const prev = base?.scores[i];
        return `<div class="sx-cell ${r.score == null ? "sx-empty" : ""}"><span>${names[r.area]}</span><strong>${code(r)}</strong>${r.bleeding == null ? "" : `<small>Bleeding ${r.bleeding ? "yes" : "no"}</small>`}${base ? `<small>Prior ${code(prev)}${prev?.bleeding == null ? "" : prev.bleeding ? " · B yes" : " · B no"}</small>` : ""}</div>`;
      })
      .join(
        "",
      )}</div><small>${e.scheme === "BEWE" ? "Maximum uses scored sextants only." : "* Clinician marker · X excluded · B bleeding."} A dash means unrecorded.</small>`;
  }
  const outdated = (e) =>
    e.chart && related("perio_exams").some((a) => a.corrects_id === e.chart.id);
  function details(e, base, printing = false) {
    const chart =
      e.chart &&
      related("perio_exams").find((r) => r.id === e.chart.id && r.revision === e.chart.revision);
    const extra = chart
      ? printing
        ? "<h3>Recorded measurements · Exam #" +
          chart.id +
          "</h3>" +
          window.enamelPerio.sextantTable(chart)
        : '<details class="work-details"><summary>Measurements by sextant</summary>' +
          window.enamelPerio.sextantTable(chart) +
          "</details>"
      : "";
    const changed = e.visit && get("appointments", e.visit.id);
    return `<div class="sx-record">
    <div class="sx-top"><h3>${esc(e.title)}</h3><strong>${status(e)} · #${e.id}</strong></div>
    <div class="sx-subject">${esc(signed(e))}</div>
    ${e.void ? "" : matrix(e, base)}
    ${facts({ "Signed by": e.recorded_by.name, Recorded: new Date(e.created_at).toLocaleString(), Visit: e.visit ? `#${e.visit.id} · ${e.visit.start.replace("T", " ")} · ${e.visit.provider}` : "", "Linked chart": e.chart ? `Perio #${e.chart.id} · ${e.chart.provider}` : "", "Review date": e.next_date || "", "Review owner": e.owner?.name, Supersedes: e.supersedes_id ? "#" + e.supersedes_id : "", "Replaced by": e.replaced ? "#" + e.replaced : "" })}
    ${e.visit && (!changed || changed.patient_id !== patientId || ["broken", "cancelled"].includes(changed.status) || e.visit.start !== changed.start || e.visit.provider !== changed.provider) ? notice("The linked visit changed after signing.") : ""}
    ${outdated(e) ? notice("The linked periodontal chart has a correction. Check the latest version.") : ""}
    ${extra}
    ${e.reason ? `<p><b>Reason</b> ${esc(e.reason)}</p>` : ""}
    ${base ? `<p><b>Prior</b> ${esc(signed(base))} · ${esc(base.summary.label)}</p>` : ""}
    ${e.notes ? `<p><b>Notes</b> ${esc(e.notes)}</p>` : ""}${e.plan ? `<p><b>Plan</b> ${esc(e.plan)}</p>` : ""}</div>`;
  }
  function panelState() {
    const all = history().filter((e) => e.scheme === mode),
      e = all.find((x) => x.id === activeId) || all.find(live) || all[0];
    const earlier =
      !e || e.void ? [] : all.filter((a) => live(a) && a.service_date < e.service_date);
    const base = compareId === 0 ? null : earlier.find((a) => a.id === compareId) || earlier[0];
    return { all, e, earlier, base };
  }
  function draw() {
    if (!current()) return notice("Select a patient for screening history.");
    if (chartId !== patientId) {
      clear();
      chartId = patientId;
      mode = "PSR";
    }
    const { all, e, earlier, base } = panelState();
    const options = codes.map((key) => {
      const top = latest(key);
      return `<button class="secondary" aria-pressed="${mode === key}" data-work="sx-select:${key}" aria-label="${key}"><b>${key}</b><span>${methods[key]}</span><small>${top ? `${top.service_date} · ${due(top)}` : "No current screening"}</small></button>`;
    });
    const head = toolbar(
      title,
      `${esc(current().name)} · Scores are entered by the clinician.`,
      actions(
        b("Periodontal chart", "sx-perio"),
        all.length ? b("Export screenings", "sx-csv") : "",
        write() ? b(`New ${mode}`, "sx-new", "") : "",
      ),
    );
    const tabs = `<div class="sx-tabs">${options.join("")}</div>`;
    if (!e)
      return (
        head +
        tabs +
        notice("No " + mode + " recorded. Switch methods to review other screening history.")
      );
    return (
      `<div class="sx-page">${head}${tabs}` +
      panel(
        methods[mode],
        `<div class="body">${earlier.length ? select("compare", "Compare with", [["0", "No comparison"], ...earlier.map((r) => [r.id, signed(r)])], base?.id || 0, 'id="sx-compare"') : ""}${details(e, base)}</div>`,
        actions(
          b("Print screening", "sx-print:" + e.id),
          e.chart ? b("View linked exam", "sx-chart:" + e.id) : "",
          live(e) && write() ? b("Correct screening", "sx-edit:" + e.id) : "",
          live(e) && write() ? b("Retract", "sx-retract:" + e.id) : "",
        ),
      ) +
      panel(
        "Screening history",
        table(
          ["Screening", "Scores", "Result", "Review", "Status", ""],
          all.map((x) =>
            row([
              `<b>${esc(x.service_date)}</b><small>#${x.id} · ${esc(x.provider)}</small>`,
              x.void
                ? "—"
                : `<span class="sx-scores">${x.scores.slice(0, 3).map(code).join(" · ")}<br>${x.scores.slice(3).map(code).join(" · ")}</span>`,
              esc(x.summary?.label || x.title),
              !live(x) ? "—" : isCurrent(x) ? esc(due(x)) : "Historical",
              status(x),
              b("View #" + x.id, "sx-view:" + x.id),
            ]),
          ),
        ),
      ) +
      "</div>"
    );
  }
  section("Chart", "Chart & history", title, draw, read);
  action("sx-select", (method) => {
    if (codes.includes(method)) {
      mode = method;
      clear();
      render();
    }
  });
  action("sx-perio", () => go("Chart", "Periodontal"));
  action("sx-chart", (id) => {
    const e = record(id);
    if (e?.chart && related("perio_exams").some((x) => x.id === e.chart.id))
      window.enamelPerio.open(e.chart.id);
  });
  action("sx-view", (id) => {
    const e = record(id);
    if (!e) return;
    mode = e.scheme;
    activeId = e.id;
    compareId = null;
    render();
    window.scrollTo(0, 0);
  });
  document.addEventListener("change", (e) => {
    if (e.target.id === "sx-compare") {
      compareId = +e.target.value;
      render();
      $("#sx-compare")?.focus();
    }
  });
  action("sx-print", async (id) => {
    const { e, base } = panelState(),
      pid = patientId,
      epoch = window.enamelSessionEpoch;
    if (!e || e.id !== +id) return;
    const root = $(".sx-record");
    const verify = async () => {
      const fresh = await api("state", undefined, "GET");
      if (
        !root?.isConnected ||
        pid !== patientId ||
        window.enamelSessionEpoch !== epoch ||
        panelState().e?.id !== e.id ||
        panelState().base?.id !== base?.id
      )
        throw Error("Reopen the current screening to print.");
      const list = revisions((fresh[kind] || []).filter((r) => r.patient_id === pid));
      for (const item of [e, base].filter(Boolean)) {
        const saved = list.find((x) => x.id === item.id);
        const appt =
          item.visit &&
          fresh.appointments?.find((a) => a.id === item.visit.id && a.patient_id === pid);
        if (item.visit) {
          const prior = get("appointments", item.visit.id);
          if (
            !appt ||
            !prior ||
            appt.start !== prior.start ||
            appt.provider !== prior.provider ||
            appt.status !== prior.status
          )
            throw Error("The linked visit changed. Refresh first.");
        }
        if (
          !saved ||
          saved.replaced !== item.replaced ||
          (item.chart &&
            (fresh.perio_exams || []).some((x) => x.corrects_id === item.chart.id) !==
              outdated(item))
        )
          throw Error("Screening or linked chart changed. Refresh first.");
      }
    };
    await verify();
    paper(
      "Screening summary",
      `<article class="sx-print"><h1>${methods[e.scheme]}</h1><h2>${esc(e.identity.name)} · DOB ${esc(e.identity.dob || "—")} · Chart #${pid}</h2>${details(e, base, true)}</article>`,
      "",
      verify,
    );
  });
  action("sx-csv", () =>
    download(
      "screenings-" + patientId + "-" + mode,
      [
        [
          "Patient",
          "ID",
          "Method",
          "Date",
          "Provider",
          "Status",
          "Supersedes",
          "Superseded by",
          "Sextant",
          "Score",
          "Marker",
          "Bleeding",
          "Due",
          "Owner",
          "Notes",
          "Plan",
          "Reason",
        ],
        ...panelState().all.flatMap((r) =>
          (r.scores || [{}]).map((s) => [
            r.patient_id,
            r.id,
            r.scheme,
            r.service_date,
            r.provider,
            status(r),
            r.supersedes_id || "",
            r.replaced || "",
            names[s.area] || "",
            s.score ?? "",
            s.star ? "*" : "",
            s.bleeding == null ? "" : s.bleeding ? "Yes" : "No",
            r.next_date || "",
            r.owner?.name || "",
            r.notes || "",
            r.plan || "",
            r.reason || "",
          ]),
        ),
      ],
      "csv",
    ),
  );
  function signature(e, action) {
    const scheme = e?.scheme || mode;
    return {
      action,
      patient_id: patientId,
      identity: { name: current().name, dob: current().dob },
      scheme,
      latest_id: latest(scheme)?.id ?? null,
      supersedes_id: e?.id ?? null,
      request_id: requestId(),
    };
  }
  async function submit(value) {
    const epoch = window.enamelSessionEpoch;
    const row = await api("screenings/sign", value);
    if (epoch === window.enamelSessionEpoch && patientId === value.patient_id) {
      activeId = row.id;
      mode = value.scheme;
      compareId = null;
    }
  }
  const reason = () =>
    field("reason", "Reason for this change", "textarea", "", "required maxlength=1000");
  action("sx-retract", (id) => {
    const e = record(id);
    if (!e || !live(e) || !write()) return;
    const session = signature(e, "retract");
    dialog(
      "Retract screening",
      notice(
        `${current().name} · ${e.scheme} #${e.id} · ${e.service_date}. The signed record stays in history. The prior screening’s reminder may become active again.`,
      ) +
        reason() +
        confirm("Retract this screening and keep its history."),
      (v) =>
        submit({
          ...session,
          service_date: e.service_date,
          reason: v.reason,
          confirm: !!v.confirm,
        }),
      "Sign retraction",
    );
  });
  function edit(e) {
    if (!write() || !current() || (e && !live(e))) return;
    const session = signature(e, "screen"),
      scheme = session.scheme,
      wear = scheme === "BEWE",
      max = wear ? 3 : 4,
      health = related("health_reviews").at(-1),
      medical = window.enamelMedical.snapshot(patientId);
    const visits = related("appointments").filter(
      (a) =>
        !["cancelled", "broken"].includes(a.status) &&
        (a.arrived_at || a.seated_at || a.status === "completed") &&
        a.start.slice(0, 10) <= localDate() &&
        (!e || a.start.slice(0, 10) === e.service_date),
    );
    const exams = related("perio_exams"),
      charts = exams.filter(
        (r) => r.status === "final" && !exams.some((x) => x.corrects_id === r.id),
      );
    const date = e?.service_date || localDate(),
      prev = latest(scheme);
    const controls = keys
      .map((k, i) => {
        const val = e?.scores[i],
          area = names[k];
        const options = [
          ["", "Blank"],
          ...Array.from({ length: max + 1 }, (_, n) => [n, n]),
          ...(wear ? [] : [["X", "X"]]),
        ];
        return `<section>${select(k, area, options, val?.score ?? "", `data-sx-score="${k}"`)}
      ${
        wear
          ? ""
          : check(
              "star_" + k,
              "Marker *",
              `aria-label="${area} marker" ${val?.star ? "checked" : ""}`,
            ) +
            select(
              "bleed_" + k,
              "Bleeding",
              [
                ["", "—"],
                ["yes", "Yes"],
                ["no", "No"],
              ],
              val?.bleeding == null ? "" : val.bleeding ? "yes" : "no",
              `aria-label="${area} bleeding"`,
            )
      }
      </section>`;
      })
      .join("");
    const absentVisit = e?.visit && !visits.some((a) => a.id === e.appointment_id);
    const oldChart = e?.chart && !charts.some((a) => a.id === e.chart.id);
    dialog(
      (e ? "Correct " : "Record ") + scheme,
      `<div class="wide sx-entry">
     <b>${esc(current().name)} · DOB ${esc(current().dob || "—")} · #${patientId}</b><p>${methods[scheme]}</p>
     <div class="sx-pair">${field("service_date", "Screening date", "date", date, `required max="${localDate()}" ${e ? "readonly" : ""}`)}${field("provider", "Screening provider", "text", e?.provider || "", "required maxlength=150")}</div>
     <div class="sx-pair">${select("appointment_id", "Attended visit", [...(absentVisit ? [["", "Review previous link"]] : []), ["none", "No visit link"], ...visits.map((a) => [a.id, `${a.start.replace("T", " ")} · ${a.provider}`])], absentVisit ? "" : e?.appointment_id || "none", "required")}<div id="sx-link"></div></div>
     <small>Enter the recorded scores. Press the minus key to clear a score. ${wear ? "" : "X excludes a sextant. * toggles a marker. B cycles bleeding."} Arrow keys move between sextants.</small>
     <div class="sx-orientation"><span>Patient’s right</span><span>Patient’s left</span></div>
     <div class="sx-grid">${controls}</div><div id="sx-count" role="status"></div>
     ${field("notes", "Screening notes", "textarea", e?.notes || "", 'maxlength="3000" placeholder="Explain unrecorded areas"')}
     ${field("plan", "Follow-up plan", "textarea", e?.plan || "", "maxlength=2000")}
     <div class="sx-pair">${field("next_date", "Next screening", "date", e?.next_date || "", `min="${date}"`)}
     ${select("owner_id", "Review owner", [["", "No review assigned"], ...window.enamelClinicalLinks.owners()], e?.owner?.id || "")}</div>
     ${prev?.next_date ? notice(`The latest ${scheme} controls reminders. Its current review is due ${prev.next_date}.`) : ""}
     ${window.enamelMedical.evidence(medical)}
     ${e ? reason() : ""}${confirm("I checked the patient, date, recorded sextants and follow-up details. Sign this screening.")}
     </div>`,
      (v) => {
        const a = visits.find((a) => a.id === +v.appointment_id),
          chart = charts.find((r) => r.id === +v.chart_id);
        const scores = keys.map((area) => ({
          area,
          score: v[area] === "" ? null : v[area] === "X" ? "X" : Number(v[area]),
          star: !!v["star_" + area],
          bleeding: v["bleed_" + area] ? v["bleed_" + area] === "yes" : null,
        }));
        return submit({
          ...session,
          service_date: v.service_date,
          provider: v.provider,
          appointment_id: a?.id ?? null,
          visit: a ? window.enamelClinicalLinks.appointment(a) : null,
          chart: chart ? { id: chart.id, revision: chart.revision } : null,
          health_review_id: health?.id ?? null,
          medical_snapshot: medical,
          scores,
          notes: v.notes,
          plan: v.plan,
          next_date: v.next_date,
          owner_id: Number(v.owner_id) || null,
          reason: v.reason || "",
          confirm: !!v.confirm,
        });
      },
      "Sign screening",
      true,
    );
    const root = $(".sx-entry"),
      f = $("#form").elements;
    $("#dialog").addEventListener(
      "close",
      () => {
        root.remove();
      },
      { once: true },
    );
    function links() {
      const day = f.service_date.value,
        options = charts.filter((x) => x.exam_date === day);
      $("#sx-link").innerHTML = select(
        "chart_id",
        "Same-day final exam",
        [
          ...(oldChart ? [["", "Review previous link"]] : []),
          ["none", "No exam link"],
          ...options.map((c) => [c.id, `#${c.id} · ${c.provider}`]),
        ],
        oldChart ? "" : e?.chart?.id || "none",
        "required",
      );
      f.next_date.min = day;
    }
    function tally() {
      const numbers = [];
      for (const k of keys) {
        const val = f[k].value,
          on = val !== "" && val !== "X";
        if (on) numbers.push(+val);
        if (!wear) {
          const mark = f["star_" + k],
            bleed = f["bleed_" + k];
          if (!on) {
            mark.checked = false;
            bleed.value = "";
          }
          mark.disabled = bleed.disabled = !on;
        }
      }
      const n = numbers.length;
      $("#sx-count").textContent =
        `${n} of 6 scored` +
        (n
          ? wear
            ? ` · Total ${numbers.reduce((sum, y) => sum + y, 0)}/${n * 3}`
            : ` · Highest ${Math.max(...numbers)}`
          : "");
      f.owner_id.required = f.plan.required = !!f.next_date.value;
    }
    links();
    tally();
    root.addEventListener("input", (e) => {
      if (e.target !== f.confirm) f.confirm.checked = false;
    });
    root.addEventListener("change", (event) => {
      if (event.target === f.appointment_id && !e) {
        const appt = visits.find((a) => a.id === +f.appointment_id.value);
        if (appt) {
          f.service_date.value = appt.start.slice(0, 10);
          if (!f.provider.value) f.provider.value = appt.provider;
          links();
        }
      }
      if (event.target === f.service_date) links();
      tally();
    });
    root.addEventListener("keydown", (event) => {
      const k = event.target.dataset.sxScore;
      if (!k || event.altKey || event.metaKey || event.ctrlKey || event.isComposing) return;
      const i = keys.indexOf(k),
        key = event.key.toLowerCase();
      const shift = { arrowright: 1, arrowleft: -1, arrowdown: 3, arrowup: -3 }[key];
      if (shift) {
        event.preventDefault();
        f[keys[i + shift]]?.focus();
        return;
      }
      const mark = f["star_" + k],
        bleed = f["bleed_" + k];
      if (!wear && key === "*" && !mark.disabled) mark.checked = !mark.checked;
      else if (!wear && key === "b" && !bleed.disabled)
        bleed.selectedIndex = (bleed.selectedIndex + 1) % 3;
      else if (["delete", "-", "backspace"].includes(key)) f[k].value = "";
      else if (!wear && key === "x") f[k].value = "X";
      else if (/^\d$/.test(key) && Number(key) <= max) f[k].value = key;
      else return;
      event.preventDefault();
      f.confirm.checked = false;
      tally();
    });
  }
  action("sx-new", () => edit(null));
  action("sx-edit", (id) => {
    const e = record(id);
    if (e) edit(e);
  });
  const follow = () => {
    const handled = new Set(),
      out = [];
    for (const e of revisions(rows(kind))) {
      const key = e.patient_id + "-" + e.scheme;
      if (!live(e) || handled.has(key)) continue;
      handled.add(key);
      if (e.next_date)
        out.push({
          id: e.id,
          pid: e.patient_id,
          label: `${e.scheme} review`,
          detail: `Last screening ${e.service_date}`,
          owner: e.owner,
          due: e.next_date,
          action: `sx-queue:${e.id}`,
        });
    }
    return out;
  };
  window.enamelWorkday?.source("screenings", "Screening reviews", "Clinical", follow, read);
  action("sx-queue", (id) => {
    const item = follow().find((r) => r.id === +id),
      e = get(kind, id);
    if (!item || !e || !read()) return;
    chartId = item.pid;
    mode = e.scheme;
    activeId = e.id;
    compareId = null;
    go("Chart", title, chartId);
  });
  action("sx-history", () => go("Chart", title));
})();
