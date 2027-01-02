"use strict";
(() => {
  const {
    role,
    section,
    button: b,
    action,
    go,
    dialog,
    select,
    paper,
    download,
    actions,
    confirm,
    note,
    notice,
    summary,
  } = workspace;
  const M = perioModel,
    G = perioPathModel,
    paths = window.enamelPerioPaths;
  const allowed = () => role("admin", "clinician", "read_only"),
    write = () => role("admin", "clinician");
  const label = (e) => `${e.exam_date} · ${e.provider} · #${e.id} · ${e.status}`;
  const exams = () =>
    related("perio_exams").toSorted(
      (a, z) => z.exam_date.localeCompare(a.exam_date) || z.id - a.id,
    );
  const saved = (id) => related("perio_exams").find((x) => x.id === +id);
  const drafts = new Map();
  let selected = null,
    filter = "all";
  function buffer(id = selected) {
    const existing = saved(id);
    if (!existing) return null;
    const prior = drafts.get(existing.id);
    if (prior && (prior.dirty || prior.work.revision === existing.revision)) return prior;
    const candidate = M.order.find(
      (p) =>
        !M.inactive(M.find(existing, p.tooth)) &&
        M.at(existing, p.tooth, p.site)?.probing_depth_mm == null,
    );
    const state = {
      work: structuredClone(existing),
      pos: candidate || M.order[0],
      key: M.keys[0],
      previous: existing.corrects_id || null,
      negative: false,
      tens: false,
      dirty: false,
      busy: false,
      past: [],
      future: [],
    };
    state.initial = state.work;
    drafts.set(existing.id, state);
    return state;
  }
  const isEditable = (s) => write() && s.work.status === "draft" && !s.busy;
  const diff = (v) => (v == null ? "—" : `${v > 0 ? "+" : ""}${v}`);
  const flagRate = (a) => (!a.count ? "—" : `${Math.round((a.sum * 100) / a.count)}%`);
  const status = (t) =>
    t?.missing
      ? "Missing"
      : t?.skip_reason
        ? `Skipped · ${t.skip_reason}`
        : t?.implant
          ? "Implant"
          : t
            ? "Present"
            : "Uncharted";
  const old = (s) => (s.previous ? saved(s.previous) : null);
  function overview(e) {
    const k = M.summary(e),
      stats = k.stats,
      d = stats.probing_depth_mm;
    return summary([
      [
        "Depths recorded",
        `${d.count} / ${k.available}`,
        `${k.full} ${k.full === 1 ? "tooth" : "teeth"} with six readings`,
      ],
      [
        "Mean depth",
        d.count ? (d.sum / d.count).toFixed(1) + " mm" : "—",
        `${k.skipped} skipped · ${k.missing} missing`,
      ],
      [
        "Bleeding",
        flagRate(stats.bleeding),
        `${stats.bleeding.sum} of ${stats.bleeding.count} recorded`,
      ],
      ["Plaque", flagRate(stats.plaque), `${stats.plaque.sum} of ${stats.plaque.count} recorded`],
    ]);
  }
  function create() {
    if (!current() || !write()) throw Error("Choose a patient and a clinical account.");
    dialog(
      "New periodontal exam",
      note(`${current().name} · A new exam contains no measurements.`) +
        field("exam_date", "Exam date", "date", localDate(), `required max="${localDate()}"`) +
        catalogField("providers", "provider", "Provider") +
        (window.enamelDentition?.periodontics() || "") +
        field("notes", "Exam notes", "textarea", "") +
        confirm(
          "I will enter gingival margins in mm with recession negative and coronal position positive.",
        ),
      async (data) => {
        const epoch = window.enamelSessionEpoch;
        const e = await api("perio-exams/create", {
          patient_id: patientId,
          provider: data.provider,
          exam_date: data.exam_date,
          notes: data.notes,
          teeth: [],
          ...window.enamelDentition?.carry(data),
          margin_convention: "coronal_positive",
        });
        if (epoch === window.enamelSessionEpoch) open(e.id);
      },
      "Start chart",
    );
    window.enamelDentition?.synchronize();
  }
  function open(id) {
    selected = Number(id);
    filter = "all";
    go("Chart", "Periodontal");
  }
  window.enamelPerio = { open, create, sextantTable };
  action("pd-new", create);
  action("pd-open", (id) => open(id));
  action("pd-grid", () => {
    selected = null;
    render();
  });
  action("pd-correct", (id) => {
    const e = saved(id);
    dialog(
      "Correct a final exam",
      note(
        `${label(e)} · This copies all readings to a separate draft. Review every value before finalizing the correction. The original stays in history.`,
      ) +
        field("reason", "Correction reason", "textarea", "", "required") +
        confirm("I am correcting this exam from the same visit."),
      async (data) => {
        const epoch = window.enamelSessionEpoch;
        const copy = await api("perio-exams/create", {
          patient_id: patientId,
          corrects_id: e.id,
          correction_reason: data.reason,
        });
        if (epoch === window.enamelSessionEpoch) open(copy.id);
      },
      "Create correction",
    );
  });
  const convention = (e) =>
    e.margin_convention === "coronal_positive"
      ? "Margins in mm · Recession is negative. CAL = depth − margin."
      : "Margin sign convention not recorded. CAL and margin changes are unavailable.";
  function history() {
    const all = exams();
    const head = toolbar(
      "Periodontal chart",
      `${esc(current().name)} · Six sites per permanent tooth. Compare exams and record a complete or partial chart.`,
      actions(
        b("Screening history", "sx-history"),
        b("Refresh", "refresh"),
        write() ? b("New exam", "pd-new", "") : "",
      ),
    );
    const recent = all
      .filter(
        (e) =>
          e.status === "final" && !all.some((n) => n.corrects_id === e.id && n.status === "final"),
      )
      .slice(0, 6);
    const prior = recent.map((e) => {
      const k = M.summary(e),
        s = k.stats;
      return row([
        `${esc(e.exam_date)}<small>#${e.id}</small>`,
        `${s.probing_depth_mm.count} / ${k.available}`,
        flagRate(s.bleeding),
        flagRate(s.plaque),
        flagRate(s.calculus),
        flagRate(s.suppuration),
        b("Review", `pd-open:${e.id}`),
      ]);
    });
    const list = all.map((e) => {
      const k = M.summary(e),
        next = all.find((s) => s.corrects_id === e.id),
        unsaved = drafts.get(e.id)?.dirty;
      return row([
        `<b>${esc(e.exam_date)}</b><small>#${e.id} · Revision ${e.revision}</small>`,
        esc(e.provider) + `<small>${esc(e.finalized_by?.name || "")}</small>`,
        badge(e.status) +
          (unsaved ? "<small>Unsaved edits</small>" : "") +
          (e.corrects_id ? `<small>Corrects #${e.corrects_id}</small>` : "") +
          (next ? `<small>Correction #${next.id} · ${next.status}</small>` : ""),
        `${k.stats.probing_depth_mm.count} depths<small>${k.missing} missing · ${k.skipped} skipped</small>`,
        actions(
          b(e.status === "draft" && write() ? "Open draft" : "View chart", `pd-open:${e.id}`),
          e.status === "final" && !next && write() ? b("Correct", `pd-correct:${e.id}`) : "",
        ),
      ]);
    });
    return (
      head +
      panel(
        "Exams",
        list.length
          ? table(["Date", "Provider / signer", "Status", "Saved sites", ""], list)
          : notice("Start a new chart for a visit. No readings will be prefilled."),
      ) +
      (recent.length
        ? panel(
            "Last six finalized exams",
            notice(
              "Percentages include only explicit yes or no values for each observation. Blank sites are excluded.",
            ) +
              table(["Date", "Depths", "Bleeding", "Plaque", "Calculus", "Suppuration", ""], prior),
            b("Export readings", "pd-recent"),
          )
        : "")
    );
  }
  action("pd-recent", () =>
    download(
      `perio-${patientId}-recent`,
      M.csv(
        exams()
          .filter(
            (e) =>
              e.status === "final" &&
              !exams().some((n) => n.corrects_id === e.id && n.status === "final"),
          )
          .slice(0, 6),
      ),
      "csv",
    ),
  );
  function groups(s) {
    const origin = Math.floor((+s.pos.tooth - 1) / 8) * 8;
    const e = s.work,
      base = old(s);
    const teeth = M.numbers.slice(origin, origin + 8);
    const guided = s.guide ? G.status(s).list : null;
    const address = (pos, key) => pos.tooth + "." + pos.site + "." + key;
    const cells = new Set(guided?.map((step) => address(step.pos, step.key)));
    const targets = new Set(guided?.map((step) => step.pos.tooth));
    const toothDisabled = (n) => (guided && !targets.has(n) ? "disabled" : "");
    const stateCell = (n) => {
      const t = M.find(e, n);
      const complete = t?.sites.filter((v) => v.probing_depth_mm != null).length;
      const adorn = t?.missing
        ? "×"
        : t?.skip_reason
          ? "S"
          : t?.implant
            ? "I"
            : complete === 6
              ? "✓"
              : complete
                ? "•"
                : "";
      return `<button type="button" ${toothDisabled(n)} data-work="pd-tooth:${n}" aria-pressed="${n === s.pos.tooth}" aria-label="Tooth ${n}${esc(window.enamelNotation?.summary(n) || "")}" title="Tooth ${n}${esc(window.enamelNotation?.summary(n) || "")} · ${esc(status(t))}" class="pd-nav ${M.inactive(t) ? "pd-skip" : complete === 6 ? "pd-done" : ""}">${n}${window.enamelNotation?.summary(n) ? `<span class="nt-ref">${esc(window.enamelNotation.code(n))}</span>` : ""}<small>${adorn}</small></button>`;
    };
    const selector = [M.numbers.slice(0, 16), M.numbers.slice(16).reverse()]
      .map((part) => `<div class="pd-arch">${part.map((n) => stateCell(n)).join("")}</div>`)
      .join("");
    const pos = teeth.map((n) => M.order.filter((p) => p.tooth === n));
    const cell = (p, key, keyLabel) => {
      const tooth = M.find(e, p.tooth),
        site = M.at(e, p.tooth, p.site),
        v = key === "cal" ? M.cal(e, site) : site?.[key];
      if (M.inactive(tooth)) return `<span class="pd-off" title="${esc(status(tooth))}">·</span>`;

      if (!M.allowed(p, key))
        return `<span class="pd-off" title="MGJ is not recorded on upper lingual sites" aria-label="Tooth ${p.tooth} ${p.site} MGJ unavailable">–</span>`;
      const text = v == null ? "·" : typeof v === "boolean" ? (v ? "Y" : "N") : v;
      const label = `Tooth ${p.tooth} ${p.site} ${keyLabel}`;
      if (key === "cal")
        return `<span class="pd-cal" aria-label="${label}" title="${label}">${text}</span>`;
      const active = s.pos.tooth === p.tooth && s.pos.site === p.site && s.key === key;
      const oldValue = M.at(base, p.tooth, p.site)?.[key],
        change =
          key === "gingival_margin_mm" &&
          (!e.margin_convention || e.margin_convention !== base?.margin_convention)
            ? null
            : M.delta(oldValue, v);
      const detail = base
        ? ` · Prior ${M.name(oldValue)}${change == null ? "" : ` · Change ${diff(change)}`}`
        : "";
      return `<button ${guided && !cells.has(address(p, key)) ? "disabled" : ""} class="pd-cell ${v === true ? "pd-yes" : v == null ? "pd-blank" : ""}" data-work="pd-pos:${p.tooth}:${p.site}:${key}" aria-label="${label}" title="${label} · ${M.name(v)}${detail}" tabindex="${active ? 0 : -1}" aria-pressed="${active}">${text}</button>`;
    };
    const face = (f) => {
      const labels = pos.map((items) =>
        items
          .filter((p) => p.site.endsWith(f))
          .sort((a, b) => (f === "L" ? M.order.indexOf(b) - M.order.indexOf(a) : 0)),
      );
      const header = labels
        .map((g) => `<div class="pd-col">${g.map((p) => `<span>${p.site}</span>`).join("")}</div>`)
        .join("");
      const row = (key, title) =>
        `<div class="pd-grid-row"><span>${esc(title)}</span>${labels.map((g) => `<div class="pd-col">${g.map((p) => cell(p, key, title)).join("")}</div>`).join("")}</div>`;
      return `<div class="pd-grid-row pd-sites"><span>${f === "B" ? "Buccal" : "Lingual"}</span>${header}</div>${row(M.keys[0], "Depth")}${row(M.keys[1], "Margin")}${row("cal", "CAL")}${M.keys
        .slice(2)
        .map((k, i) => row(k, M.names[i + 2]))
        .join("")}`;
    };
    const nums = teeth
      .map(
        (n) =>
          `<button class="pd-head" ${toothDisabled(n)} aria-label="Jump to tooth ${n}${esc(window.enamelNotation?.summary(n) || "")}" type="button" data-work="pd-tooth:${n}" aria-pressed="${s.pos.tooth === n}">${n}${window.enamelNotation?.summary(n) ? `<span class="nt-ref">${esc(window.enamelNotation.code(n))}</span>` : ""}</button>`,
      )
      .join("");
    return `${window.enamelNotation?.summary(1) ? `<div class="nt-ref">Universal · ${esc(window.enamelNotation.title())} below. Use Universal IDs for entry and voice commands.</div>` : ""}<div class="pd-selector">${selector}</div><div class="pd-scroll"><div class="pd-measures" role="group" aria-label="Measurements for teeth ${teeth[0]}–${teeth[7]}"><div class="pd-grid-row pd-nums"><span>Tooth</span>${nums}</div>${face("B")}${face("L")}</div></div>`;
  }
  function keypad(s) {
    const e = s.work,
      t = M.find(e, s.pos.tooth),
      point = M.at(e, s.pos.tooth, s.pos.site),
      previous = old(s);
    const focus = `Tooth ${s.pos.tooth}${window.enamelNotation?.summary(s.pos.tooth) || ""} · ${s.pos.site}`;
    const data = `<b>${focus}</b><span>${esc(status(t))} · Mobility ${M.name(t?.mobility)} · Furcation ${M.name(t?.furcation)}</span>`;
    const heading = `<div class="pd-read"><div>${data}</div>${isEditable(s) ? b("Tooth status", "pd-state") : ""}</div>`;
    if (!isEditable(s)) return heading;
    if (M.inactive(t))
      return (
        heading +
        notice("Use Tooth status to resume measuring this tooth or select a different tooth.")
      );
    if (s.guide && s.ended)
      return (
        heading +
        '<div class="pd-pad pp-ended">' +
        b("Back", "pd-back") +
        "<span>At the end of this path. Select a step to resume entry.</span></div>"
      );
    const numeric = !M.flags.includes(s.key),
      grade = s.key === "furcation_grade";
    const toggle = (title, name, yes) => b(title, name, "secondary", `aria-pressed="${yes}"`);
    const which = M.names
      .map((n, i) =>
        s.guide && !s.guide.path.keys.includes(M.keys[i])
          ? b(n, "pd-key:" + i, "secondary", 'disabled title="Not in this entry path"')
          : M.allowed(s.pos, M.keys[i])
            ? toggle(n, "pd-key:" + i, M.keys[i] === s.key)
            : b(
                n,
                "pd-key:" + i,
                "secondary",
                'disabled title="Choose an upper buccal or lower site for MGJ"',
              ),
      )
      .join("");
    const digits = Array.from({ length: grade ? 4 : 10 }, (_, i) => b(`${i}`, `pd-add:${i}`)).join(
      "",
    );
    const input = grade
      ? digits
      : numeric
        ? digits +
          toggle("10+", "pd-ten", s.tens) +
          b("20", "pd-add:20") +
          (s.key === M.keys[1] ? toggle("−", "pd-sign", s.negative) : "")
        : b("Yes", "pd-flag:true") + b("No", "pd-flag:false");
    const preview = (s.negative ? "−" : "") + (s.tens ? "1_" : "");
    const description =
      `${grade ? "Site furcation grade · 0–3" : s.key === "mgj_mm" ? "Mucogingival junction · mm" : M.names[M.keys.indexOf(s.key)]} · ${M.name(point?.[s.key])}` +
      (previous
        ? ` · Previous ${M.name(M.at(previous, t?.tooth || s.pos.tooth, s.pos.site)?.[s.key])}`
        : "");
    return `${heading}<div class="pd-pad"><div class="pd-controls">${which}</div><div class="pd-readout">${description} <b>${preview}</b></div><div class="pd-controls pd-digits">${input}${b("Clear", "pd-clear")}${b("Back", "pd-back")}${b("Next", "pd-next")}</div></div>`;
  }
  function plot(current, previous, field) {
    const xs = Array.from({ length: 32 }, (_, i) => i),
      value = (e, p) =>
        field === "cal" ? M.cal(e, M.at(e, p.tooth, p.site)) : M.at(e, p.tooth, p.site)?.[field];
    const path = (e, part) => {
      let move = true;
      const dots = [],
        segments = [];
      part.forEach((p, i) => {
        const v = value(e, p);
        if (v == null) {
          move = true;
          return;
        }
        const x = 32 + i * 14,
          y = scale(v);
        segments.push(`${move ? "M" : "L"}${x},${y}`);
        dots.push(
          `<circle cx="${x}" cy="${y}" r="3.3"><title>${e.exam_date} · ${p.tooth} ${p.site} · ${v} mm</title></circle>`,
        );
        move = false;
      });
      return `<path fill="none" d="${segments.join(" ")}" stroke-width="2"/>${dots.join("")}`;
    };
    const data = [current, previous]
      .filter(Boolean)
      .flatMap((e) => M.order.map((p) => value(e, p)).filter(Number.isFinite));
    if (data.length === 0) return notice("No recorded measurements in this series.");
    const min = Math.min(0, ...data),
      max = Math.max(4, ...data),
      scale = (n) => +(95 - (80 * (n - min)) / (max - min)).toFixed(1);
    const rows = [];
    for (let i = 0; i < 4; i++) {
      const part = M.order.slice(48 * i, 48 * (i + 1));
      const title = ["Upper buccal", "Upper lingual", "Lower buccal", "Lower lingual"][i];
      const guides = xs
        .slice(0, 16)
        .map(
          (j) =>
            `<text x="${46 + j * 42}" y="113" text-anchor="middle">${part[j * 3].tooth}</text>`,
        )
        .join("");
      const grid = [min, max, ...(min < 0 ? [0] : [])]
        .map(
          (n) =>
            `<text x="25" y="${scale(n) + 3}" text-anchor="end">${n}</text><line stroke="#d2ddd7" x1="30" x2="696" y1="${scale(n)}" y2="${scale(n)}"/>`,
        )
        .join("");
      if (!part.some((p) => value(current, p) != null || value(previous, p) != null)) continue;
      rows.push(
        `<div class="pd-curve"><b>${title}</b><svg viewBox="0 0 710 120" role="img" aria-label="${title}, ${field === "cal" ? "CAL" : field === "mgj_mm" ? "MGJ" : "depth"} in millimeters">${grid}${guides}${previous ? `<g stroke="#ba7126" stroke-dasharray="5 3" fill="#fff">${path(previous, part)}</g>` : ""}<g stroke="#117466" fill="#117466">${path(current, part)}</g></svg></div>`,
      );
    }
    return `<div class="pd-lines"><div class="pd-legend"><b>● Current · #${current.id} · ${current.exam_date}</b>${previous ? `<span>○ Earlier · #${previous.id} · ${previous.exam_date}</span>` : ""}<span>mm · gaps are unrecorded</span></div>${rows.join("")}</div>`;
  }
  const changeLabel = (value) =>
    `<span class="pd-delta ${value > 0 ? "pd-up" : value < 0 ? "pd-down" : ""}">${diff(value)}</span>`;
  function changeTable(e, base, scope = "all") {
    const rows = M.series(e, base).filter(({ after: a, before: z, changes: d }) => {
      const measured = M.keys.some((k) => a?.[k] != null || z?.[k] != null);
      if (scope === "differences")
        return (
          Object.values(d).some((ch) => ch != null && ch !== 0) ||
          M.flags.some((k) => a?.[k] != null && z?.[k] != null && a[k] !== z[k])
        );
      if (scope === "both") return a?.probing_depth_mm != null && z?.probing_depth_mm != null;
      return measured;
    });
    const abbreviated = (s, k) => (s?.[k] == null ? "—" : s[k] ? "Y" : "N");
    const extras = ["mgj_mm", "furcation_grade"].filter((k) =>
      rows.some(({ after: a, before: z }) => a?.[k] != null || z?.[k] != null),
    );
    const observation = (a, z) =>
      M.flags.map((k) => (base ? abbreviated(z, k) + "→" : "") + abbreviated(a, k)).join(" · ");
    if (!rows.length) return notice("No sites in this selection.");
    return `<div class="pd-changes">${table(
      [
        "Site",
        ...(base
          ? ["Prior", "Now", "Δ PD", "Prior GM", "GM", "Δ GM", "Prior CAL", "CAL", "Δ CAL"]
          : ["Depth", "Margin", "CAL"]),
        ...extras.map((k) => (k === "mgj_mm" ? "MGJ" : "Site grade")),
        "B · S · P · C",
      ],
      rows.map(({ tooth, site, before: z, after: a, changes: d }) =>
        row([
          `<b>${tooth} ${site}</b>`,
          ...(base
            ? [
                M.name(z?.probing_depth_mm),
                M.name(a?.probing_depth_mm),
                changeLabel(d.probing_depth_mm),
                M.name(z?.gingival_margin_mm),
                M.name(a?.gingival_margin_mm),
                changeLabel(d.gingival_margin_mm),
                M.name(M.cal(base, z)),
                M.name(M.cal(e, a)),
                changeLabel(d.cal),
              ]
            : [M.name(a?.probing_depth_mm), M.name(a?.gingival_margin_mm), M.name(M.cal(e, a))]),
          ...extras.map((k) => (base ? M.name(z?.[k]) + "→" : "") + M.name(a?.[k])),
          observation(a, z),
        ]),
      ),
    )}</div>`;
  }

  function sextantTable(e) {
    const data = M.sextants(e);
    return `<div class="pd-sextants"><p>All recorded sites in the listed Universal tooth ranges, including third molars. Missing or skipped teeth are excluded. These figures do not assign a screening score.</p>${table(
      ["Region", "Teeth", "Depths", "Low mm", "Mean mm", "High mm", "Bleeding"],
      data.map((r) =>
        row([
          `<strong>${r.label}</strong>`,
          `${r.first}–${r.last}`,
          `${r.count} / ${r.eligible}`,
          M.name(r.low),
          r.mean == null ? "—" : r.mean.toFixed(1),
          M.name(r.high),
          r.flags ? `${r.bleeding} / ${r.flags}` : "—",
        ]),
      ),
    )}</div>`;
  }
  function toothTable(e, base) {
    const list = M.numbers.filter((n) => M.find(e, n) || M.find(base, n));
    const cols = (t) => [esc(status(t)), M.name(t?.mobility), M.name(t?.furcation)];
    return table(
      [
        "Tooth",
        ...(base ? ["Prior state", "Mob.", "Furc."] : []),
        "Current state",
        "Mobility",
        "Furcation",
      ],
      list.map((n) => row([n, ...(base ? cols(M.find(base, n)) : []), ...cols(M.find(e, n))])),
    );
  }
  const keyInfo =
    "PD is probing depth. GM is gingival margin. CAL is attachment level. MGJ is the mucogingival junction in mm. Site grade records furcation at this site separately from the tooth grade. B, S, P, C indicate bleeding, suppuration, plaque and calculus. Y means yes, N means no, a dash means unrecorded.";
  function compare(s) {
    const e = s.work,
      base = old(s);
    const candidates = exams().filter(
      (x) =>
        x.status === "final" &&
        x.id !== e.id &&
        (x.exam_date < e.exam_date || (x.exam_date === e.exam_date && x.id < e.id)),
    );
    return panel(
      "Compare exams",
      `<div class="rcm-filters">${select("pd_previous", "Compare with", [["", "This exam only"], ...candidates.map((x) => [x.id, label(x)])], s.previous, 'id="pd-prior"')}${select(
        "pd_metric",
        "Plot",
        [
          ["probing_depth_mm", "Probing depth"],
          ["cal", "Attachment level"],
          ["mgj_mm", "Mucogingival junction"],
        ],
        s.metric || M.keys[0],
        'id="pd-metric"',
      )}${
        base
          ? select(
              "pd_filter",
              "Show sites",
              [
                ["all", "Any reading"],
                ["both", "Depth on both"],
                ["differences", "Changed readings"],
              ],
              filter,
              'id="pd-filter"',
            )
          : ""
      }</div>` +
        plot(e, base, s.metric || M.keys[0]) +
        notice(
          keyInfo +
            (base
              ? " Changes compare this exam with the selected earlier reading at the same site."
              : ""),
        ) +
        changeTable(e, base, base ? filter : "all") +
        `<details class="work-details"><summary>Measurements by sextant</summary>${sextantTable(e)}</details><details class="work-details"><summary>Tooth status, mobility and furcation</summary>${toothTable(e, base)}</details>`,
      actions(b("Print exam", "pd-paper"), b("Export CSV", "pd-csv")),
    );
  }
  function draw() {
    if (!current()) return notice("Choose a patient first.");
    const s = buffer();
    if (!s) return history();
    const e = s.work,
      dirty = s.dirty,
      stale = e.revision !== saved(e.id).revision;
    const info = `${esc(current().name)} · ${esc(e.provider)} · ${e.status} · #${e.id} · Revision ${e.revision}${dirty ? " · Unsaved changes" : ""}${s.busy ? " · Saving…" : ""}`;
    const buttons = actions(
      b("Exams", "pd-grid"),
      b("Graphic chart", "pd-picture"),
      dirty && !s.busy ? b("Revert edits", "pd-revert") : "",
      isEditable(s) ? b("Details", "pd-details") : "",
      isEditable(s)
        ? b("Save draft", "pd-save", dirty ? "" : "secondary", stale ? "disabled" : "")
        : "",
      isEditable(s) && !dirty
        ? b(
            "Finalize exam",
            "pd-final",
            "",
            M.summary(e).stats.probing_depth_mm.count ? "" : "disabled",
          )
        : "",
    );
    const controls = isEditable(s)
      ? actions(
          !stale ? b("Entry path", "pp-path") : "",
          window.enamelSpeech.activeRole() && !stale ? b("Voice & commands", "pd-voice") : "",
          b("Undo", "pd-undo", "secondary", s.past.length ? "" : "disabled"),
          b("Redo", "pd-redo", "secondary", s.future.length ? "" : "disabled"),
        )
      : "";
    const header = toolbar(`Perio · ${e.exam_date}`, info, buttons);
    const infoLine =
      (window.enamelDentition?.evidence(e) || "") +
      (e.notes ? `<p class="pd-comment">${esc(e.notes)}</p>` : "") +
      (e.corrects_id ? notice(`Correction to #${e.corrects_id} · ${e.correction_reason}`) : "");
    const savedBy = e.finalized_by
      ? notice(`Finalized by ${e.finalized_by.name} · ${date(e.finalized_at)}`)
      : "";
    const warn = stale
      ? notice(
          "The saved exam has changed. Export any unsaved work for reference, then revert and review the latest revision.",
        )
      : "";
    if (s.graphic?.visible) return window.enamelPerioGraphic.draw(s, { info, warn, stale });
    const instructions =
      write() && e.status === "draft"
        ? `<details class="work-details"><summary>Keyboard entry and measurement reference</summary><p>Select a site. Digits 0–9 enter a reading and move in chart order. Press + before the last digit for 10–19, or use the 20 button. For margins, press − before a negative value. B, S, P, C toggle flags on the selected site. Use Y or N in a flag row for consecutive entry. Arrow left or right moves to the previous or next site. Arrow up or down changes the measurement. Delete clears only this reading. Missing and skipped teeth are bypassed. MGJ (mucogingival junction in mm) skips upper lingual sites. Site grade (furcation 0–3) records one site independently of the tooth grade.</p><p>${convention(e)} Save before reloading the app or signing out. Unsaved edits are held separately per exam for this session.</p></details>`
        : "";
    const group = `<div id="pd-chart" data-id="${e.id}">${isEditable(s) ? paths.bar(s) : ""}${keypad(s)}${groups(s)}</div>`;
    return `<div class="pd-wrap">${header}${warn}${overview(e)}${savedBy}${infoLine}${panel("Six-site chart", group + instructions, controls)}${notice(convention(e))}${compare(s)}</div>`;
  }
  section("Chart", "Chart & history", "Periodontal", draw, allowed);
  const focused = () => {
    const s = buffer();
    if (!s || Number($("#pd-chart")?.dataset.id) !== s.work.id || s.work.patient_id !== patientId)
      throw Error("Open the selected patient’s exam again.");
    return s;
  };
  const edit = () => {
    const s = focused();
    if (!isEditable(s)) throw Error("This exam is locked.");
    return s;
  };
  function refresh(focus = true) {
    const host = $(".pd-scroll"),
      x = host?.scrollLeft || 0,
      top = window.scrollY;
    render();
    if ($(".pd-scroll")) $(".pd-scroll").scrollLeft = x;
    if (focus) {
      const node = $('.pd-cell[aria-pressed="true"]') || $('.pd-nav[aria-pressed="true"]');
      const modal = $("#dialog");
      if (node && modal?.open)
        modal.addEventListener(
          "close",
          () => {
            if (!modal.open && node.isConnected) node.focus({ preventScroll: true });
          },
          { once: true },
        );
      else node?.focus({ preventScroll: true });
      if (node) {
        window.scrollTo(0, top);
        node.scrollIntoView({ block: "nearest", inline: "nearest" });
        const scroller = $(".pd-scroll"),
          row = node.closest(".pd-grid-row"),
          label = row?.firstElementChild;
        if (label && scroller && getComputedStyle(label).position === "sticky") {
          const offset =
            node.getBoundingClientRect().left - label.getBoundingClientRect().right - 3;
          if (offset < 0) scroller.scrollLeft += offset;
        }
      }
    }
  }
  function reset(s) {
    s.negative = false;
    s.tens = false;
  }
  action("pd-voice", () => {
    const s = edit(),
      work = s.work,
      starting = state;
    const current = () =>
      state === starting &&
      work.patient_id === patientId &&
      s.work === work &&
      Number($("#pd-chart")?.dataset.id) === work.id &&
      isEditable(s) &&
      work.revision === saved(work.id)?.revision;
    window.enamelPerioVoice.open({
      initial: { work, pos: s.pos, key: s.key, guide: s.guide, ended: !!(s.guide && s.ended) },
      current,
      convention: convention(work),
      apply(frame) {
        if (!current()) throw Error("The exam changed. Reopen the draft.");
        remember(s);
        s.work = frame.work;
        s.pos = frame.pos;
        s.key = frame.key;
        s.ended = !!(s.guide && frame.ended);
        reset(s);
        refresh(!!s.guide);
        notify("Readings applied. Save the draft after reviewing the chart.");
      },
    });
  });
  function move(direction) {
    const s = focused();
    if (s.guide) {
      const next = G.advance(s, direction);
      if (next) Object.assign(s, next);
      else if (direction === 1) s.ended = true;
      else notify("Start of entry path.");
      reset(s);
      return;
    }
    const next = M.step(s.work, s.pos, direction, false, s.key);
    if (next) s.pos = next;
    else notify(direction === 1 ? "End of chart." : "Start of chart.");
    reset(s);
  }
  function remember(s) {
    s.past.push({ work: s.work, pos: s.pos, key: s.key, guide: s.guide, ended: s.ended });
    if (s.past.length > 200) s.past.shift();
    s.future = [];
    s.dirty = true;
  }
  function undo(s, reverse) {
    const [from, to] = reverse ? [s.future, s.past] : [s.past, s.future];
    if (!from.length) return;
    to.push({ work: s.work, pos: s.pos, key: s.key, guide: s.guide, ended: s.ended });
    Object.assign(s, from.pop());
    s.dirty = !!s.past.length || s.work !== s.initial;
    reset(s);
    refresh();
  }
  function replace(s, t) {
    remember(s);
    s.work = {
      ...s.work,
      teeth: [...s.work.teeth.filter((x) => x.tooth !== t.tooth), t].sort(
        (a, b) => Number(a.tooth) - Number(b.tooth),
      ),
    };
  }
  function put(s, value, key = s.key, advance = true) {
    if (s.guide) {
      if (s.ended)
        throw Error("End of path. Go back or select a step before entering more readings.");
      G.select(s, s.pos, s.key);
    }
    replace(s, M.entry(s.work, s.pos, key, value));
    reset(s);
    if (advance) move(1);
    refresh();
  }
  function digit(n) {
    const s = edit();
    if (M.flags.includes(s.key)) throw Error("Use Y, N or Clear on flag rows.");
    const value = (s.negative ? -1 : 1) * (n === 20 ? 20 : (s.tens ? 10 : 0) + n);
    put(s, value);
  }
  function toggleFlag(code) {
    const s = edit(),
      key = M.keys[2 + "bspc".indexOf(code)],
      previous = M.at(s.work, s.pos.tooth, s.pos.site)?.[key];
    put(s, previous == null ? true : previous ? false : null, key, false);
  }
  function setKey(i) {
    const s = focused();
    if (!M.allowed(s.pos, M.keys[i])) return;
    Object.assign(s, G.select(s, s.pos, M.keys[i]));
    reset(s);
    refresh();
  }
  function minus() {
    const s = edit();
    if (s.key !== M.keys[1]) throw Error("Only margins use negative readings.");
    s.negative = !s.negative;
    refresh();
  }
  function plus() {
    const s = edit();
    if (M.flags.includes(s.key) || s.key === "furcation_grade")
      throw Error("Choose a measurement row.");
    s.tens = !s.tens;
    refresh();
  }
  action("pd-sign", minus);
  action("pd-ten", plus);
  action("pd-flag", (v) => put(edit(), v === "true"));
  action("pd-add", (n) => digit(+n));
  action("pd-clear", () => put(edit(), null, undefined, false));
  action("pd-back", () => {
    move(-1);
    refresh();
  });
  action("pd-next", () => {
    move(1);
    refresh();
  });
  action("pd-tooth", (n) => {
    const s = focused();
    if (s.guide) Object.assign(s, G.tooth(s, n));
    else s.pos = M.order.find((p) => p.tooth === n);
    reset(s);
    refresh();
  });
  action("pd-pos", (tooth, site, key) => {
    const s = focused();
    Object.assign(s, G.select(s, { tooth, site }, key));
    reset(s);
    refresh();
  });
  action("pd-key", (i) => setKey(+i));
  action("pd-undo", () => undo(edit(), false));
  action("pd-redo", () => undo(edit(), true));
  document.addEventListener("keydown", (event) => {
    if (!event.target.closest("#pd-chart .pd-cell") || event.altKey || event.isComposing) return;
    const s = focused(),
      k = event.key.toLowerCase(),
      i = M.keys.indexOf(s.key);
    const meta = event.ctrlKey || event.metaKey;
    if (meta && k !== "z") return;

    const shiftRow = (direction) => {
      if (s.guide) {
        const matches = s.guide.path.keys.filter((key) => M.allowed(s.pos, key));
        const change =
          matches[(matches.indexOf(s.key) + direction + matches.length) % matches.length];
        return setKey(M.keys.indexOf(change));
      }
      let target = i;
      do target = (target + direction + M.keys.length) % M.keys.length;
      while (!M.allowed(s.pos, M.keys[target]));
      setKey(target);
    };
    const run = meta
      ? () => undo(edit(), event.shiftKey)
      : /^\d$/.test(k)
        ? () => digit(+k)
        : /^[bspc]$/.test(k)
          ? () => toggleFlag(k)
          : /^[yn]$/.test(k) && M.flags.includes(s.key)
            ? () => put(edit(), k === "y")
            : {
                arrowleft: () => {
                  move(-1);
                  refresh();
                },
                arrowright: () => {
                  move(1);
                  refresh();
                },
                enter: () => {
                  move(1);
                  refresh();
                },
                arrowup: () => shiftRow(-1),
                arrowdown: () => shiftRow(1),
                delete: () => put(edit(), null, undefined, false),
                backspace: () => put(edit(), null, undefined, false),
                "-": minus,
                "+": plus,
                "=": plus,
                escape: () => {
                  reset(s);
                  refresh();
                },
              }[k];
    if (!run) return;
    event.preventDefault();
    event.stopPropagation();
    notify("");
    if (event.repeat && !k.startsWith("arrow")) return;
    try {
      run();
    } catch (err) {
      notify(err);
    }
  });
  document.addEventListener("change", (e) => {
    if (!["pd-prior", "pd-metric", "pd-filter"].includes(e.target.id)) return;
    const s = focused();
    if (e.target.id === "pd-prior") {
      s.previous = Number(e.target.value) || null;
      filter = "all";
    }
    if (e.target.id === "pd-metric") s.metric = e.target.value;
    if (e.target.id === "pd-filter") filter = e.target.value;
    render();
  });
  action("pd-state", () => {
    const s = edit(),
      n = s.pos.tooth,
      t = M.find(s.work, n) || M.empty(n);
    const flag = t.missing ? "missing" : t.skip_reason ? "skip" : t.implant ? "implant" : "present";
    const score = [["", "Not recorded"], "0", "1", "2", "3"];
    dialog(
      `Tooth ${n}`,
      select(
        "entry",
        "Tooth status",
        [
          ["present", "Present"],
          ["implant", "Implant"],
          ["missing", "Missing"],
          ["skip", "Skip for this exam"],
        ],
        flag,
        'id="pd-type"',
      ) +
        `<div class="wide pd-pair" id="pd-grades">${select("mobility", "Mobility", score, t.mobility ?? "")}${select("furcation", "Furcation", score, t.furcation ?? "")}</div>` +
        `<div class="wide" id="pd-exclude">${field("why", "Reason for skipping", "text", t.skip_reason || "", 'maxlength="200"')}</div>` +
        `<div class="wide" id="pd-remove">${confirm("Remove all measurements for this tooth in this draft.")}</div>`,
      (d) => {
        const omit = ["missing", "skip"].includes(d.entry);
        if (omit && !d.confirm) throw Error("Confirm the removal of existing readings.");
        if (d.entry === "skip" && !d.why.trim())
          throw Error("Enter the reason for skipping this tooth.");
        const value = (n) => (n === "" ? null : Number(n));
        replace(
          s,
          omit
            ? {
                tooth: n,
                missing: d.entry === "missing",
                skip_reason: d.entry === "skip" ? d.why.trim() : "",
                sites: [],
                mobility: null,
                furcation: null,
              }
            : {
                ...(M.inactive(t) ? M.empty(n) : t),
                implant: d.entry === "implant",
                mobility: value(d.mobility),
                furcation: value(d.furcation),
              },
        );
        if (omit || (s.guide && s.guide.path.exclude_implants && d.entry === "implant")) {
          s.ended = false;
          move(1);
        }
        reset(s);
        render();
        return { skipReload: true };
      },
      "Apply to draft",
    );
    const update = () => {
      const v = $("#pd-type").value,
        omit = ["missing", "skip"].includes(v);
      $("#pd-grades").hidden = omit;
      $("#pd-exclude").hidden = v !== "skip";
      $("#pd-exclude input").required = v === "skip";
      $("#pd-remove").hidden = !omit;
      $("#pd-remove input").required = omit;
    };
    $("#pd-type").addEventListener("change", update);
    update();
  });
  action("pd-details", () => {
    const s = edit(),
      e = s.work;
    dialog(
      "Exam details",
      catalogField("providers", "provider", "Provider", e.provider) +
        (e.corrects_id
          ? note(`Corrections keep the original date · ${e.exam_date}`)
          : field("exam_date", "Exam date", "date", e.exam_date, `required max="${localDate()}"`)) +
        field("notes", "Exam notes", "textarea", e.notes),
      (data) => {
        remember(s);
        s.work = {
          ...e,
          exam_date: data.exam_date || e.exam_date,
          provider: data.provider,
          notes: data.notes,
        };
        s.previous = null;
        render();
        return { skipReload: true };
      },
      "Apply to draft",
    );
  });
  action("pd-revert", () => {
    const s = focused();
    dialog(
      "Revert edits",
      note(`Discard unsaved readings on exam #${s.work.id} and reload the saved version?`) +
        confirm("Discard my unsaved changes."),
      () => {
        drafts.delete(s.work.id);
      },
      "Revert changes",
    );
  });
  action("pd-save", async () => {
    const s = edit(),
      e = s.work,
      epoch = window.enamelSessionEpoch;
    s.busy = true;
    try {
      const updated = await api(
        `perio-exams/${e.id}`,
        {
          patient_id: e.patient_id,
          revision: e.revision,
          provider: e.provider,
          exam_date: e.exam_date,
          notes: e.notes,
          teeth: e.teeth,
        },
        "PUT",
      );
      if (epoch !== window.enamelSessionEpoch) return;
      const list = state.perio_exams,
        index = list.findIndex((item) => item.id === updated.id);
      if (index !== -1 && list[index].revision <= updated.revision) list[index] = updated;
      const pos = s.pos,
        key = s.key;
      drafts.delete(e.id);
      if ($("#pd-chart") && selected === updated.id && patientId === e.patient_id) {
        const next = buffer();
        Object.assign(next, { pos, key, previous: s.previous, guide: s.guide, ended: s.ended });
        render();
        notify(`Draft saved · Revision ${updated.revision}`);
      }
    } finally {
      s.busy = false;
    }
  });
  action("pd-final", () => {
    const s = edit(),
      e = s.work;
    if (s.dirty) throw Error("Save your readings before finalizing.");
    const k = M.summary(e);
    dialog(
      "Review periodontal exam",
      note(`${current().name} · #${patientId} · ${label(e)}`) +
        `<div class="wide">${overview(e)}${notice(convention(e))}${e.notes ? `<p class="pd-comment">${esc(e.notes)}</p>` : ""}${toothTable(e)}${changeTable(e)}</div>` +
        (k.stats.probing_depth_mm.count < k.available
          ? confirm("I reviewed the unrecorded sites and intend to finalize this partial exam.")
          : "") +
        workspace.check(
          "attest",
          `I reviewed the chart for ${current().name}. Finalize as ${window.enamelStaff.display_name} and lock the exam.`,
          "required",
        ),
      async () => {
        await api(`perio-exams/${e.id}/finalize`, {
          patient_id: e.patient_id,
          revision: e.revision,
        });
        drafts.delete(e.id);
      },
      "Finalize and lock",
      true,
    );
  });
  action("pd-paper", () => {
    const s = focused(),
      e = s.work,
      a = old(s);
    const details = (x) =>
      `<h3>${esc(label(x))}</h3><p>${esc(convention(x))}${x.finalized_by ? ` · Finalized by ${esc(x.finalized_by.name)} · ${esc(date(x.finalized_at))}` : ""}</p>${x.corrects_id ? `<p>Corrects #${x.corrects_id} · ${esc(x.correction_reason)}</p>` : ""}<p class="pd-comment">${esc(x.notes)}</p>${window.enamelDentition?.evidence(x) || ""}`;
    paper(
      "Periodontal chart",
      `<article class="pd-print"><h2>Periodontal chart · ${esc(current().name)}</h2><p>Record #${patientId} · DOB ${esc(current().dob || "—")}</p>${s.dirty ? "<h3>Unsaved draft readings</h3>" : ""}${details(e)}${a ? `<h4>Compared with</h4>${details(a)}` : ""}${overview(e)}${plot(e, a, s.metric || M.keys[0])}<h3>Measurements by sextant</h3>${sextantTable(e)}<h3>All recorded sites</h3><p>${esc(keyInfo)}</p>${changeTable(e, a)}<h3>Tooth status</h3>${toothTable(e, a)}</article>`,
    );
  });
  action("pd-csv", () => {
    const s = focused();
    return download(
      `perio-${patientId}-${s.work.id}${s.dirty ? "-unsaved" : ""}`,
      M.csv([s.work, old(s)].filter(Boolean)),
      "csv",
    );
  });
  paths.initialize({ edit, reset, refresh });
  window.enamelPerioGraphic.initialize({ exams, focused, label, refresh, reset, status, saved });
  window.addEventListener("beforeunload", (e) => {
    if ([...drafts.values()].some((v) => v.dirty)) {
      e.preventDefault();
      e.returnValue = true;
    }
  });
  window.addEventListener("enamel-logout", () => {
    drafts.clear();
    selected = null;
    filter = "all";
  });
})();
