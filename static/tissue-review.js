"use strict";
(() => {
  const {
    records: rows,
    role,
    byId: get,
    actions,
    button: b,
    go,
    section,
    action,
    dialog,
    check,
    select,
    note,
    summary,
    notice,
    requestId,
    confirm,
    facts,
    paper,
  } = workspace;
  const tissue = window.enamelTissue;
  const { extensions, view, active, navigate, measurements, read, write } = tissue;
  const { team, owners, appointment } = window.enamelClinicalLinks;
  const title = "Tissue reviews";

  const labels = {
    start: "Start tracking",
    review: "Review another exam",
    plan: "Update plan",
    close: "Complete review",
    reopen: "Reopen review",
    void: "Retire tracking",
  };
  const code = (r) => r.thread_id || r.id;
  const staff = () => team().map((s) => s.id);
  const ordered = (a, b) => b.service_date.localeCompare(a.service_date) || b.id - a.id;
  const live = () => {
    const exams = rows("tissue_exams");
    const outdated = new Set(exams.map((e) => e.supersedes_id));
    return exams.filter((e) => !outdated.has(e.id) && !e.void).sort(ordered);
  };
  function threads() {
    const m = new Map();
    for (const r of rows("tissue_followups")) m.set(code(r), r);
    return [...m.values()];
  }
  const log = (key) => rows("tissue_followups").filter((e) => code(e) === Number(key));
  const canClose = (r) =>
    (!r.links.visit || r.links.visit.status === "completed") &&
    (!r.links.specimen || r.links.specimen.stage === "closed") &&
    (!r.links.referral || r.links.referral.status === "closed");
  function changed(r) {
    const { visit: v, specimen: s, referral: f } = r.links;
    const report = s && get("pathology_cases", s.id);
    const visit = v && get("appointments", v.id);
    const consultant = f && get("referrals", f.id);
    if (
      v &&
      (!visit ||
        v.start !== visit.start ||
        v.provider !== visit.provider ||
        v.status !== visit.status ||
        r.patient_id !== visit.patient_id)
    )
      return "Visit changed";
    if (s && (!report || report.revision !== s.revision)) return "Pathology updated";
    if (f && (!consultant || consultant.revision !== f.revision)) return "Referral updated";
    return "";
  }
  const line = (r) => (r.source.region ? `${r.source.area} · ${r.source.name}` : "Whole exam");
  const examTitle = (e) => `${e.service_date} · #${e.id} · ${e.provider}`;
  const excerpt = (r, full = false) => {
    const src = r.source;
    return `<div class="tissue-follow">
     <h4>${esc(line(r))}</h4>${facts({
       Exam: `${src.service_date} · #${src.exam_id}`,
       Site: src.location,
       Measurements: measurements(src.measurements),
       Photo: src.photo_id ? `#${src.photo_id}` : null,
       Owner: r.owner.name,
       "Next review": r.next_date,
       Visit: r.links.visit?.start?.replace("T", " "),
       Referral: r.links.referral?.contact,
       Specimen: r.links.specimen
         ? `${r.links.specimen.reference} · ${r.links.specimen.label} · ${r.links.specimen.site}`
         : null,
     })}
     ${full ? `<p>${esc(r.note)}</p>` : ""}</div>`;
  };
  const compare = (exam, other) => b("Compare exams", `ts-compare:${exam.id}:${other?.id || ""}`);
  function comparison(a, d) {
    return `<article class="tissue-dual"><h2>Soft tissue comparison</h2><p>${esc(a.identity.name)} · DOB ${esc(a.identity.dob || "—")} · #${a.patient_id}</p><div class="tissue-columns">${[
      a,
      d,
    ]
      .sort(ordered)
      .reverse()
      .map((e) => `<div><h3>${esc(examTitle(e))}</h3>${view(e)}</div>`)
      .join("")}</div></article>`;
  }

  function comparisonPDF(a, d) {
    return `<div class="tissue-dual">${[a, d]
      .sort(ordered)
      .reverse()
      .map(
        (
          e,
          i,
        ) => `<article class="tissue-print"><header><div><h1>Comparison ${i + 1} of 2 · ${esc(examTitle(e))}</h1>
        <p>${esc(e.identity.name)} · DOB ${esc(e.identity.dob || "—")} · Chart #${e.patient_id} · Signed exam</p>
        </div></header><div class="tissue-print-body"><div>${view(e)}</div></div></article>`,
      )
      .join("")}</div>`;
  }
  const chosenPair = () =>
    ["earlier", "later"].map((k) =>
      active().find((e) => e.id === Number($("#form").elements[k].value)),
    );
  action("ts-compare", (id, other) => {
    const recent = active();
    const e = recent.find((r) => r.id === Number(id));
    const p = recent.find((r) => r.id === Number(other)) || recent.find((r) => r.id !== e?.id);
    if (!e || !p) return;
    const options = recent.map((r) => [r.id, examTitle(r)]);
    dialog(
      "Compare signed exams",
      select("earlier", "First exam", options, p.id) +
        select("later", "Second exam", options, e.id) +
        `<div id="ts-pair" class="wide"></div>`,
      () => {
        const [a, z] = chosenPair();
        if (!a || !z || a.id === z.id) throw Error("Select two different current examinations.");
        paper("Soft tissue comparison", comparisonPDF(a, z), "", async () => {
          const fresh = await api("state", undefined, "GET");
          if (
            ![a, z].every(
              (x) =>
                x.patient_id === patientId &&
                fresh.tissue_exams.some((r) => r.id === x.id) &&
                !fresh.tissue_exams.some((r) => r.supersedes_id === x.id) &&
                x.photos.every((d) =>
                  fresh.documents.some(
                    (f) =>
                      f.patient_id === patientId &&
                      f.id === d.document_id &&
                      f.revision === d.revision,
                  ),
                ),
            )
          )
            throw Error(
              "Exams or image evidence changed. Review the current chart before printing.",
            );
          const images = [...document.querySelectorAll("#work-paper .tissue-dual img")];
          if (images.some((n) => !n.complete || !n.naturalWidth))
            throw Error("Review the linked photos before printing.");
        });
        return { skipReload: true };
      },
      "Print comparison",
      true,
    );
    const refresh = () => {
      const [a, z] = chosenPair();
      $("#ts-pair").innerHTML =
        a?.id && z?.id && a.id !== z.id
          ? comparison(a, z)
          : notice("Choose two different examinations.");
    };
    for (const k of ["earlier", "later"])
      $("#form").elements[k].addEventListener("change", refresh);
    refresh();
  });
  const heading = (e, f) =>
    f ? `#${f.number} · ${f.area} · ${f.name}` : `Entire exam · ${e.service_date}`;
  const activePatient = (pid) => patient(pid)?.status === "active" && role("admin", "clinician");
  function work() {
    const exams = live();
    const byId = new Map(exams.map((e) => [e.id, e]));
    const latest = threads();
    const retired = new Set(latest.filter((r) => r.action === "void").map(code));
    const tracked = new Set(
      rows("tissue_followups")
        .filter((r) => !retired.has(code(r)))
        .map((r) => r.source.exam_id),
    );
    const teamIds = new Set(staff());
    const pending = latest
      .filter((r) => r.action !== "void")
      .map((r) => {
        const source = byId.get(r.source.exam_id),
          closed = r.action === "close";
        const changedExam =
          !source ||
          source.photos.some(
            (d) =>
              (!r.source.region || d.document_id === r.source.photo_id) &&
              get("documents", d.document_id)?.revision !== d.revision,
          );
        const reason = changedExam
          ? "Exam revised"
          : changed(r) || (!teamIds.has(r.owner.id) ? "Reassign" : "");
        return {
          r,
          source,
          pid: r.patient_id,
          exam: r.source.exam_id,
          closed,
          reason,
          priority: r.priority === "priority",
          next: r.next_date,
          owner: r.owner,
          label: line(r),
          day: r.source.service_date,
        };
      });
    for (const e of exams)
      if (e.next_date && !tracked.has(e.id))
        pending.push({
          pid: e.patient_id,
          exam: e.id,
          source: e,
          label: "Exam follow-up",
          reason: "Unassigned",
          next: e.next_date,
          day: e.service_date,
        });
    for (const w of pending) {
      w.overdue = !w.closed && w.next < localDate();
      w.due = !w.closed && w.next <= localDate();
      w.state = w.closed
        ? w.reason
          ? "Closed · " + w.reason
          : "Closed"
        : patient(w.pid)?.status !== "active"
          ? "Inactive chart"
          : w.reason ||
            (w.overdue ? "Overdue" : w.priority ? "Priority" : w.due ? "Due today" : "Open");
    }
    return pending.sort(
      (a, b) =>
        Number(!!a.closed) - Number(!!b.closed) ||
        Number(b.overdue) - Number(a.overdue) ||
        Number(!!b.priority) - Number(!!a.priority) ||
        (a.next || "").localeCompare(b.next || "") ||
        a.exam - b.exam,
    );
  }
  const init = () => ({ q: "", stage: "open", owner: "" });
  let filters = init();
  window.addEventListener("enamel-logout", () => {
    filters = init();
  });
  const matches = (w) => {
    if (
      (filters.stage === "open" && w.closed) ||
      (filters.stage === "closed" && !w.closed) ||
      (filters.stage === "due" && !w.due) ||
      (filters.stage === "priority" && !w.priority) ||
      (filters.stage === "changed" && (!w.reason || w.closed))
    )
      return false;
    if (filters.owner && String(w.owner?.id || "none") !== filters.owner) return false;
    return (
      !filters.q ||
      [patient(w.pid)?.name, w.label, w.r?.links.specimen?.reference, w.r?.links.referral?.contact]
        .join(" ")
        .toLowerCase()
        .includes(filters.q.toLowerCase().trim())
    );
  };
  const shortcut = (r, op, highlight = false) =>
    b(labels[op], "ts-track:" + op + ":" + code(r), highlight ? "" : "secondary");
  const selectExam = (id, number = "") => b("Start tracking", `ts-begin:${id}:${number}`, "");
  function buttons(w) {
    const r = w.r;
    if (!activePatient(w.pid)) return "";
    if (!r) return selectExam(w.exam);
    const mayRetire = role("admin") || r.owner.id === window.enamelStaff.id;
    if (w.closed)
      return actions(
        w.source || active().some((e) => eligible(e, r)) ? shortcut(r, "reopen") : "",
        mayRetire ? shortcut(r, "void") : "",
      );
    const canReview = active().some((x) => eligible(x, r));
    return actions(
      canReview ? shortcut(r, "review", true) : "",
      w.source ? shortcut(r, "plan") : "",
      !w.reason && w.owner.id === window.enamelStaff.id && canClose(r) ? shortcut(r, "close") : "",
      mayRetire ? shortcut(r, "void") : "",
    );
  }
  const tableRows = (data, printing = false) =>
    data.length
      ? table(
          ["Patient", "Review", "Owner", "Next date", "Status", ...(printing ? [] : [""])],
          data.map((w) =>
            row([
              `<b>${esc(patient(w.pid)?.name)}</b><br>#${w.pid}`,
              `<b>${esc(w.label)}</b><br>${esc(w.day)} · Exam #${w.exam}`,
              esc(w.owner?.name || "—"),
              esc(w.next || "—"),
              esc(w.state),
              ...(printing
                ? []
                : [
                    b(
                      w.r ? "Open tracking" : "Open exam",
                      `ts-review-open:${w.pid}:${w.exam}:${w.r ? code(w.r) : ""}`,
                    ),
                  ]),
            ]),
          ),
        )
      : notice("No examinations match these filters.");
  function results() {
    const selected = work().filter(matches);
    return (
      summary([
        ["In view", selected.length],
        ["Through today", selected.filter((w) => w.due).length],
        ["Priority", selected.filter((w) => w.priority && !w.closed).length],
        [
          "Needs review",
          selected.filter((w) => !w.closed && w.reason).length,
          "Source or assignment",
        ],
      ]) +
      panel(
        "Review dates",
        tableRows(selected),
        selected.length ? b("Print review list", "ts-print-work") : "",
      )
    );
  }
  function draw() {
    return (
      toolbar(
        title,
        "Exam follow-ups, individual findings and changes to linked care.",
        b("Selected chart", "ts-review-open:" + patientId),
      ) +
      `<div class="rcm-filters" id="ts-filters">${field("q", "Patient, site or reference", "search", filters.q)}
        ${select(
          "stage",
          "Review status",
          [
            ["open", "Open"],
            ["due", "Through today"],
            ["priority", "Priority"],
            ["changed", "Needs review"],
            ["closed", "Closed"],
            ["", "All"],
          ],
          filters.stage,
        )}
        ${select("owner", "Owner", [["", "All"], ["none", "Unassigned"], ...owners()], filters.owner)}
        ${b("Reset", "ts-clear-filters")}</div><div id="ts-work">${results()}</div>`
    );
  }
  window.enamelWorkday?.source(
    "tissue",
    title,
    "Clinical",
    () =>
      work()
        .filter((w) => !w.closed)
        .map((w) => ({
          id: w.r ? code(w.r) : w.exam,
          pid: w.pid,
          label: w.r ? "Tracked observation" : "Exam follow-up",
          detail: w.state,
          due: w.next,
          owner: w.owner,
          priority: w.priority ? "priority" : "routine",
          action: `ts-review-open:${w.pid}:${w.exam}:${w.r ? code(w.r) : ""}`,
        })),
    read,
  );
  section("Inbox", "Team tasks", title, draw, read);
  action("ts-clear-filters", () => {
    filters = init();
    go("Inbox", title);
  });
  document.addEventListener("input", (e) => {
    if (!e.target.closest("#ts-filters")) return;
    filters[e.target.name] = e.target.value;
    $("#ts-work").innerHTML = results();
  });
  action("ts-print-work", () =>
    paper(
      title,
      `<article><h1>Soft tissue reviews</h1><p>Staff list · ${esc(localDate())}</p>${tableRows(work().filter(matches), true)}</article>`,
    ),
  );
  action("ts-review-open", (pid, id, thread) => {
    navigate(id, Number(pid));
    if (thread) document.getElementById(`ts-thread-${thread}`)?.scrollIntoView({ block: "start" });
  });
  action("ts-queue", () => go("Inbox", title));
  extensions.nav = () => b("Review list", "ts-queue");

  function observations(entries) {
    const observed = entries.filter((e, i) => e.source.exam_id !== entries[i - 1]?.source.exam_id);
    if (observed.length < 2) return "";
    const ids = new Set(active().map((e) => e.id));
    return table(
      ["Examination", "Recorded finding", "Measurements", "Image"],
      observed.map(({ source: s }) =>
        row([
          `${esc(s.service_date)} · #${s.exam_id}${ids.has(s.exam_id) ? "" : " · Replaced or retracted"}`,
          `${esc(s.name)}${s.location ? " · " + esc(s.location) : ""}`,
          esc(measurements(s.measurements) || "—"),
          s.photo_id ? `#${s.photo_id}` : "—",
        ]),
      ),
    );
  }
  function trackCard(w) {
    const r = w.r;
    const entries = log(code(r));
    const first = entries.find((e) =>
      active().some((i) => i.id === e.source.exam_id && i.id !== r.source.exam_id),
    );
    return `<section class="tissue-review" id="ts-thread-${code(r)}">
      <h4>${esc(w.state)} · #${code(r)} · ${esc(w.label)}</h4>
      ${excerpt(r, true)}${observations(entries)}
      ${!w.closed && !w.source ? notice("The signed exam changed. Review a current observation or retire this track.") : ""}
      ${!w.closed && w.source && (!canClose(r) || w.reason) ? notice("Check the linked care and revise the plan before closure.") : ""}
      ${actions(w.source ? b("View exam", "ts-view:" + w.exam) : "", w.source && first ? b("Compare tracked exams", `ts-compare:${w.exam}:${first.source.exam_id}`) : "", r.links.specimen ? b("Pathology request", "path-open:" + r.links.specimen.id) : "", r.links.referral ? b("Referral", "consult-open:" + r.links.referral.id) : "")}
      ${buttons(w)}
      <details><summary>Review history · ${entries.length}</summary>
       ${entries
         .slice()
         .reverse()
         .map(
           (e) =>
             `<section><strong>#${e.id} · ${esc(e.title)}</strong><br><small>${esc(new Date(e.created_at).toLocaleString())} · ${esc(e.recorded_by.name)}</small>${excerpt(e, true)}</section>`,
         )
         .join("")}</details>
      </section>`;
  }
  extensions.tracks = () => {
    const items = work().filter((w) => w.r && w.pid === patientId);
    const retired = threads().filter((r) => r.action === "void" && r.patient_id === patientId);
    if (!items.length && !retired.length) return "";
    return panel(
      "Tracked findings",
      `<div class="body">${items.map(trackCard).join("")}${
        retired.length
          ? `<details><summary>Retired · ${retired.length}</summary>${retired
              .map((r) =>
                log(code(r))
                  .reverse()
                  .map(
                    (e) =>
                      `<h4>${esc(e.title)} · ${esc(e.recorded_by.name)}</h4>${excerpt(e, true)}`,
                  )
                  .join(""),
              )
              .join("")}</details>`
          : ""
      }</div>`,
    );
  };
  extensions.more = (e) => `<div class="tissue-reviews">
    ${actions(active().length > 1 ? compare(e) : "", write() ? selectExam(e.id) : "")}

    </div>`;
  const eligible = (e, r) =>
    e.id !== r.source.exam_id &&
    (e.service_date > r.source.service_date ||
      (e.service_date === r.source.service_date && (e.original_id || e.id) === r.source.root_id)) &&
    (!r.source.region ||
      e.reviewed.includes(r.source.region) ||
      e.findings.some((f) => f.region === r.source.region));
  const keyOf = (e, n) => `${e.id}.${n}`;
  const observation = (e, n) => (n ? e.findings.find((f) => f.number === n) : null);
  const keys = (e, r) =>
    r
      ? r.source.region
        ? [
            ...e.findings.filter((f) => f.region === r.source.region).map((f) => f.number),
            ...(e.reviewed.includes(r.source.region) ? [0] : []),
          ]
        : [0]
      : [0, ...e.findings.map((f) => f.number)];
  const describe = (e, n, r) =>
    n
      ? heading(e, observation(e, n))
      : r?.source.region
        ? `${r.source.area} · Examined without a finding`
        : "Whole exam";
  const keyLabel = (e, n, r) => [keyOf(e, n), `${e.service_date} · ${describe(e, n, r)}`];
  const evidence = (e, n, r) => {
    const f = observation(e, n);
    const photos = f
      ? e.photos.filter((d) => d.document_id === f.photo_id)
      : r?.source.region
        ? []
        : e.photos;
    const summary = f
      ? tissue.itemCard(f)
      : `<strong>${esc(describe(e, n, r))}</strong><p>${esc(e.notes)}</p>`;
    return `<div class="tissue-columns"><div>${tissue.visual(e)}</div><div>${summary}${tissue.gallery({ ...e, photos })}</div></div>`;
  };
  const availableLinks = (pid) => {
    const visits = rows("appointments")
      .filter((a) => a.patient_id === pid && !["cancelled", "broken"].includes(a.status))
      .sort((a, z) => a.start.localeCompare(z.start))
      .map(appointment);
    const referrals = rows("referrals")
      .filter(
        (r) =>
          r.patient_id === pid &&
          r.direction === "outgoing" &&
          !["cancelled", "declined"].includes(r.status),
      )
      .map(({ id, revision, contact, status }) => ({ id, revision, contact, status }));
    const specimens = rows("pathology_cases")
      .filter((r) => r.patient_id === pid && r.stage !== "cancelled")
      .flatMap(({ id, order_id, revision, reference, stage }) =>
        (get("pathology_events", order_id)?.items || []).map(({ site, label }) => ({
          id,
          order_id,
          revision,
          reference,
          stage,
          site,
          label,
        })),
      );
    return { visit: visits, referral: referrals, specimen: specimens };
  };
  const keyLink = (x) => (x ? `${x.id}.${x.label || ""}` : "none");
  const linkTitle = {
    visit: (v) => `#${v.id} · ${v.start.replace("T", " ")} · ${v.provider} · ${v.status}`,
    referral: (f) => `#${f.id} · ${f.contact} · ${f.status}`,
    specimen: (s) => `${s.reference} · ${s.label} · ${s.site} · ${s.stage}`,
  };
  function linkFields(data, old) {
    return [
      ["visit", "Return visit"],
      ["referral", "Outgoing referral"],
      ["specimen", "Pathology specimen"],
    ]
      .map(([k, label]) => {
        const prev = keyLink(old?.links[k]);
        const opts = [["none", "No link"], ...data[k].map((x) => [keyLink(x), linkTitle[k](x)])];
        const invalid = !opts.some((x) => x[0] === prev);
        if (invalid) opts.unshift(["", "Review the changed link"]);
        return select(k, label, opts, invalid ? "" : prev, "required");
      })
      .join("");
  }
  const linksFrom = (input, items) =>
    Object.fromEntries(
      Object.entries(items).map(([k, opts]) => {
        if (input[k] === "none") return [k, null];
        const link = opts.find((o) => keyLink(o) === input[k]);
        if (!link) throw Error("Review the current links.");
        return [k, link];
      }),
    );
  function form(op, r = null, id = null, n = null) {
    if (!write() || (r && r.patient_id !== patientId)) return;
    const ended = ["close", "void"].includes(op);
    const original = r?.source;
    const list = active().filter((e) =>
      op === "start"
        ? e.id === id
        : op === "review"
          ? eligible(e, r)
          : e.id === original.exam_id || (op === "reopen" && eligible(e, r)),
    );
    const all = list.flatMap((e) => keys(e, r).map((i) => keyLabel(e, i, r)));
    const choose = op === "start" || op === "review" || op === "reopen";
    const subject = current();
    const choices = availableLinks(patientId);
    const old = original ? keyOf({ id: original.exam_id }, original.number) : null;
    const preset =
      op === "start" && n !== null ? keyOf({ id }, Number(n)) : op === "review" ? "" : old;
    const prefilled = all.some(([k]) => k === preset) ? preset : "";
    const initial = list.find((e) => e.id === Number(prefilled.split(".")[0]));
    const asOf = initial?.next_date || r?.next_date || localDate();
    const owner = team().some((x) => x.id === r?.owner.id) ? r.owner.id : window.enamelStaff.id;
    const base = {
      action: op,
      patient_id: patientId,
      identity: { name: subject.name, dob: subject.dob ?? null },
      thread_id: r ? code(r) : null,
      previous_id: r?.id ?? null,
      request_id: requestId(),
      confirm: true,
    };
    const finish =
      op === "void" ? "Retire tracking" : op === "close" ? "Sign completion" : "Sign follow-up";
    const chooseRow = choose
      ? `<div class="wide">${select("observation", "Exam and finding", [["", "Choose an observation"], ...all], prefilled, "required")}</div>`
      : "";
    if (choose && !all.length) throw Error("Record a current examination for this region first.");
    const condition = r && changed(r);
    const purpose =
      op === "void"
        ? "Reason for retiring tracking"
        : op === "close"
          ? "Outcome and closure note"
          : "Review note";
    dialog(
      labels[op],
      note(`${subject.name} · DOB ${subject.dob || "—"} · Chart #${subject.id}`) +
        (r ? `<div class="wide">${excerpt(r, true)}</div>` : "") +
        chooseRow +
        (choose ? `<div class="wide" id="ts-evidence"></div>` : "") +
        (ended
          ? `<div class="wide">${check("complete", op === "void" ? "Tracking was created in error. Keep the signed history." : "I checked this review and all linked care is complete.", "required")}</div>`
          : select("owner", "Clinical owner", owners(), owner, "required") +
            select(
              "priority",
              "Priority",
              [
                ["routine", "Routine"],
                ["priority", "Priority"],
              ],
              r?.priority || "routine",
              "required",
            ) +
            field("next_date", "Next review", "date", asOf, "required") +
            (condition ? note(condition + ". Check all current links before signing.") : "") +
            linkFields(choices, r)) +
        field("note", purpose, "textarea", "", "required maxlength=2000") +
        confirm("I checked the patient, examination and recorded details."),
      async (data) => {
        const [exam_id, number] = (data.observation || old).split(".").map(Number);
        const payload = ended
          ? { complete: true, links: r.links }
          : {
              next_date: data.next_date,
              owner_id: Number(data.owner),
              priority: data.priority,
              links: linksFrom(data, choices),
            };
        await api("tissue/follow", { ...base, exam_id, number, note: data.note, ...payload });
      },
      finish,
      true,
    );
    if (choose) {
      const f = $("#form").elements;
      const refresh = () => {
        const [key, number] = f.observation.value.split(".").map(Number);
        const e = list.find((x) => x.id === key);
        $("#ts-evidence").innerHTML = e
          ? evidence(e, number, r)
          : notice(
              "Review the exam date and the exact location. An unmarked region cannot be recorded as clear.",
            );
        f.next_date.min = e?.service_date || "";
        for (const option of f.visit.options) {
          const a = choices.visit.find((v) => keyLink(v) === option.value);
          option.disabled = !!(
            e &&
            a &&
            (a.id === e.appointment_id || a.start.slice(0, 10) < e.service_date)
          );
          if (option.disabled && option.selected) {
            if (!Array.from(f.visit.options).some((o) => o.value === ""))
              f.visit.add(new Option("Review the return visit", ""), 0);
            f.visit.value = "";
          }
        }
      };
      f.observation.addEventListener("change", refresh);
      refresh();
    }
  }
  action("ts-begin", (id, n) => form("start", null, Number(id), n || null));
  action("ts-track", (op, key) => {
    const r = threads().find((x) => code(x) === Number(key));
    if (r) form(op, r);
  });
})();
