"use strict";
(() => {
  const {
    section,
    button: b,
    byId: get,
    records: all,
    role,
    action,
    check,
    select,
    dialog,
    actions,
    note,
    notice,
    go,
    remote,
    paper,
    requestId,
    summary,
    events,
    confirm,
  } = workspace;
  const clinical = () => role("admin", "clinician"),
    admin = () => role("admin");
  const name = (id) => get("form_templates", id)?.title || `Form #${id}`;
  const interval = (p) =>
    ({
      visit: "Every appointment",
      once: "Once",
      days: `Every ${p.interval} day${p.interval === 1 ? "" : "s"}`,
      months: `Every ${p.interval} month${p.interval === 1 ? "" : "s"}`,
    })[p.frequency];
  const audiences = {
    all: "All patients",
    new: "No completed visits",
    returning: "Returning patients",
  };
  const types = { once: "Once", visit: "Every appointment", months: "By month", days: "By day" };
  const descriptions = {
    due: "Needs draft",
    current: "Signed",
    ready: "Ready",
    started: "In progress",
    unavailable: "Unavailable",
  };
  let focus = "",
    scope = "visits",
    filter = "all",
    queue = [];
  window.addEventListener("enamel-logout", () => {
    focus = "";
    scope = "visits";
    filter = "all";
    queue = [];
  });
  function config() {
    const packets = all("form_packets").slice().reverse();
    const list = (retired) => {
      const rows = packets.filter((p) => (p.status === "retired") === retired);
      return rows.length
        ? panel(
            retired ? "Retired packets" : "Available packets",
            table(
              ["Packet", "Patients", "Renewal", "Forms", ""],
              rows.map((p) =>
                row([
                  `<strong>${esc(p.name)}</strong><small>Version ${p.version}</small>`,
                  esc(audiences[p.audience]),
                  `${esc(interval(p))}<small>${p.on_update ? "Renew on template change" : "Keep existing renewals"}</small>`,
                  p.template_ids.map((id) => `<div>${esc(name(id))}</div>`).join(""),
                  actions(
                    b("Details", `fp-info:${p.id}`),
                    admin() && !retired
                      ? b("Revise", `fp-config:${p.id}`) + b("Retire", `fp-retire:${p.id}`)
                      : "",
                  ),
                ]),
              ),
            ),
          )
        : "";
    };
    return (
      toolbar(
        "Form packets",
        "Group intake and consent templates and choose when they are due.",
        admin() ? b("Create packet", "fp-config", "") : "",
      ) +
      (packets.length
        ? list(false) + list(true)
        : notice(
            "Create at least one intake or consent template in Patient forms, then combine them into a reusable packet.",
          )) +
      panel(
        "Preparing paperwork",
        `<div class="body"><p>Open Forms due to check each visit. Prepare creates the missing drafts together. Choose Share ready forms to review a patient pass before issuing it.</p>${actions(b("See forms due", "jump:Forms:" + patientId + ":Forms due"), b("View templates", "jump:Forms:" + patientId + ":Patient forms"))}</div>`,
      )
    );
  }
  section("Forms", "Patient forms", "Forms due", due);
  section("Forms", "Patient forms", "Packets", config);
  action("fp-config", (id) => {
    const p = get("form_packets", id),
      templates = all("form_templates").filter(
        (t) =>
          t.active &&
          ["intake", "consent"].includes(get("form_template_versions", t.current_version_id)?.kind),
      );
    if (!templates.length)
      throw Error("Create an intake or consent template under Patient forms first.");
    dialog(
      p ? "Revise form packet" : "Create form packet",
      field("name", "Packet name", "text", p?.name || "", "required maxlength=140") +
        select("audience", "Applies to", Object.entries(audiences), p?.audience || "all") +
        select("frequency", "Renewal", Object.entries(types), p?.frequency || "once") +
        field("interval", "Interval", "number", p?.interval || 6, "required min=1 max=3650") +
        `<div class="wide">${check("on_update", "Require a new signature if a template version changes", p?.on_update === false ? "" : "checked")}</div>` +
        `<div class="wide"><h3>Include forms</h3><div class="procedure-checks">${templates.map((t) => check(`t_${t.id}`, `${t.title} · v${get("form_template_versions", t.current_version_id).version}`, p?.template_ids.includes(t.id) ? "checked" : "")).join("")}</div></div>` +
        note(
          "Only active consent and intake forms can be offered to patients. Due dates are based on the signature date. A correction keeps the original renewal date.",
        ),
      (d) =>
        api("packets/create", {
          name: d.name,
          audience: d.audience,
          frequency: d.frequency,
          interval: Number(d.interval) || 0,
          on_update: !!d.on_update,
          template_ids: templates.filter((t) => d[`t_${t.id}`]).map((t) => t.id),
          previous_id: p?.id ?? null,
          revision: p?.revision ?? null,
        }),
      p ? "Save new version" : "Save packet",
      true,
    );
    const repeat = $("#fields [name=frequency]"),
      n = $("#fields [name=interval]");
    function change() {
      n.disabled = !["months", "days"].includes(repeat.value);
      n.max = repeat.value === "months" ? 120 : 3650;
      n.closest("label").hidden = n.disabled;
    }
    repeat.addEventListener("change", change);
    change();
  });
  action("fp-info", (id) => {
    const p = get("form_packets", id);
    paper(
      "Form packet",
      `<article><h1>${esc(p.name)}</h1><p>Version ${p.version} · ${esc(p.status)} · ${esc(p.recorded_by.name)} · ${esc(date(p.created_at))}</p><p>${esc(audiences[p.audience])} · ${esc(interval(p))}</p>
   <p>${p.on_update ? "New template versions require a new signature." : "Prior versions remain current through the regular due date."}</p><h2>Linked templates</h2>${p.template_ids.map((id) => `<p>#${id} · ${esc(name(id))}</p>`).join("")}${events(p)}</article>`,
    );
  });
  action("fp-retire", (id) => {
    const p = get("form_packets", id);
    dialog(
      "Retire packet",
      note(
        `${p.name} will no longer appear on the due list. Previously prepared forms and patient signatures stay on file.`,
      ) + field("reason", "Reason", "textarea", "", "required"),
      (d) => api(`packets/${p.id}/archive`, { revision: p.revision, reason: d.reason }),
      "Retire packet",
    );
  });
  window.enamelVisitForms = (pid, when) => {
    focus = when;
    scope = "patient";
    filter = "all";
    go("Forms", "Forms due", pid);
  };
  function due() {
    focus ||= localDate();
    queue = [];
    const url =
      `packets/due?day=${focus}` +
      (scope === "patient" && patientId ? `&patient_id=${patientId}` : "");
    return (
      toolbar(
        "Forms due",
        "Review outstanding paperwork before issuing a local patient pass.",
        actions(b("Refresh", "refresh"), b("Manage packets", `jump:Forms:${patientId}:Packets`)),
      ) +
      `<div class="rcm-filters" id="fp-filters">${field("fp_day", "Review date", "date", focus, "required")}${select(
        "fp_scope",
        "Show",
        [
          ["visits", "Scheduled visits"],
          ["patient", `Selected patient · ${current()?.name || "Choose patient"}`],
        ],
        scope,
      )}${select(
        "fp_filter",
        "Status",
        [
          ["all", "All packets"],
          ["due", "Needs drafts"],
          ["ready", "Ready to share"],
          ["started", "In progress"],
          ["current", "All signed"],
          ["unavailable", "Unavailable"],
        ],
        filter,
      )}</div>` +
      (all("form_packets").some((p) => p.status === "active")
        ? remote(url, draw)
        : notice("No active packets. Open Manage packets to set one up."))
    );
  }
  document.addEventListener("change", (e) => {
    if (!e.target.closest("#fp-filters")) return;
    const date = $("#fp-filters input").value;
    if (!date) return;
    focus = date;
    scope = $("#fp-filters [name=fp_scope]").value;
    filter = $("#fp-filters [name=fp_filter]").value;
    render();
  });
  const buttons = (q, i) => {
    const ready = q.lines.filter((l) => l.status === "ready").map((l) => l.form_id);
    const blocked = q.lines.some((l) => l.status === "unavailable");
    return actions(
      clinical() && !blocked && q.lines.some((l) => l.status === "due")
        ? b("Prepare packet", `fp-prepare:${i}`, "")
        : "",
      clinical() && ready.length
        ? b("Share ready forms", `make-pass:${ready.join(",")}:${q.patient_id}`, "")
        : "",
      q.lines.some((l) => ["due", "ready"].includes(l.status))
        ? b("Print packet", `fp-print:${i}`)
        : "",
      b("Patient record", `jump:Forms:${q.patient_id}:Patient forms`),
    );
  };
  function draw(data) {
    queue = data.rows;
    const flat = queue.flatMap((p) => p.lines),
      count = (status) => flat.filter((l) => l.status === status).length;
    const shown = queue
      .map((q, i) => [q, i])
      .filter(
        ([q]) =>
          filter === "all" ||
          (filter === "current"
            ? q.lines.every((l) => l.status === "current")
            : q.lines.some((l) => l.status === filter)),
      );
    return (
      summary([
        ["Packets", queue.length, "For this date"],
        ["Needs draft", count("due"), "Outstanding forms"],
        ["Ready to share", count("ready"), "Blank drafts"],
        ["Signed", count("current"), "Current through this date"],
      ]) +
      (!shown.length
        ? notice("No matching packets. Try a different date or the selected patient view.")
        : shown
            .map(([q, i]) => {
              const p = get("form_packets", q.packet_id),
                patientLabel = patient(q.patient_id)?.name;
              if (!patientLabel || !p)
                return notice("Patient or packet details changed. Refresh to view.");
              return panel(
                `${esc(patientLabel)} · ${esc(p.name)}`,
                `<div class="body"><p>${q.appointment_id ? `Visit #${q.appointment_id} · ${esc(q.start.replace("T", " "))}` : "Patient review without a visit"} · ${esc(interval(p))}</p>` +
                  table(
                    ["Form", "Last signed", "Next due", "Status", ""],
                    q.lines.map((l) =>
                      row([
                        `${esc(l.title || name(l.template_id))}${l.version ? ` <small>v${l.version}</small>` : ""}`,
                        esc(l.last || "—"),
                        esc(l.next || (l.status === "current" ? "Current" : "—")),
                        `<span class="badge ${l.status === "due" ? "warm" : l.status === "unavailable" ? "gray" : ""}">${esc(descriptions[l.status])}</span>`,
                        l.form_id ? b(`Open #${l.form_id}`, `fp-open:${l.form_id}`) : "",
                      ]),
                    ),
                  ) +
                  buttons(q, i) +
                  "</div>",
              );
            })
            .join(""))
    );
  }
  action("fp-open", (id) => {
    const f = get("patient_forms", id);
    go("Forms", "Forms due", f.patient_id);
    openPatientForm(f.id);
  });
  action("fp-prepare", (i) => {
    const q = queue[i],
      p = get("form_packets", q.packet_id),
      items = q.lines.filter((l) => l.status === "due"),
      request_id = requestId();
    dialog(
      "Prepare patient forms",
      note(
        `${patient(q.patient_id).name} · ${q.day} · ${p.name}${q.appointment_id ? ` · Visit #${q.appointment_id}` : ""}`,
      ) +
        `<div class="wide">${items.map((l) => `<div class="work-line"><b>${esc(l.title)}</b>Version ${l.version}</div>`).join("")}</div>` +
        confirm(
          "I checked the patient and forms. Create the missing drafts without issuing a pass.",
        ),
      () => api("packets/prepare", { preview: q, request_id }),
      "Create drafts",
    );
  });
  action("fp-print", (i) => {
    const q = queue[i],
      p = get("form_packets", q.packet_id),
      person = patient(q.patient_id);
    const pages = q.lines
      .filter((l) => ["ready", "due"].includes(l.status))
      .map((l) => {
        const t = get("form_template_versions", l.version_id);
        if (!t) throw Error("Template changed. Refresh and try again.");
        const questions = t.fields
          .map(
            (f) =>
              `<section class="fp-question"><b>${esc(f.label)}${f.required ? " *" : ""}</b><p>${f.type === "select" ? f.options.map((o) => `☐ ${esc(o)}`).join(" &nbsp; ") : f.type === "checkbox" ? "☐ Yes &nbsp; ☐ No" : f.type === "date" ? "Date ______________________" : "___________________________________________________"}</p></section>`,
          )
          .join("");
        return `<article><small>${esc(p.name)} · ${esc(q.day)} · Template #${l.template_id} · Version ${l.version}${l.form_id ? ` · Draft #${l.form_id}` : ""}</small><h1>${esc(t.title)}</h1><p>${esc(person.name)} · Patient #${person.id}${q.appointment_id ? ` · Visit #${q.appointment_id}` : ""}</p><p class="ik-value">${esc(t.body)}</p>${questions}
      <section class="fp-question"><p>Signature _________________________________ &nbsp; Date _______________</p><p>Print name _____________________ Relationship _____________________</p><small>Fictional patient information only · Manual copy</small></section></article>`;
      });
    paper(
      "Print form packet",
      pages.join("") ||
        `<article><h2>${esc(person.name)} · ${esc(p.name)}</h2><p>No blank forms due. Open the signed record or the draft to print it individually.</p></article>`,
    );
  });
})();
