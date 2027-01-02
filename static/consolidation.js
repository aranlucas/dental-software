"use strict";
(() => {
  const {
    action,
    button: b,
    notice,
    role,
    remote,
    confirm,
    dialog,
    requestId,
    actions,
  } = workspace;
  const path = "duplicates/";
  const target = (id) => state.duplicate_charts?.[id] || 0;
  const clinical = () => role("admin", "clinician", "read_only");
  const admin = () => role("admin");
  let plan;
  function control(c) {
    plan = null;
    const [x, y] = c.links || [];
    const keep = x || y || c.history.at(-1)?.keep_id;
    if (c.status === "filed" && x !== c.right.id && y !== c.left.id)
      return notice(
        `An archived chart in this pair is already linked to chart #${keep}. Start from the preferred chart to review that link.`,
      );
    if (!admin() || !keep || !["same", "filed"].includes(c.status)) return "";
    const msg =
      c.status === "same"
        ? `Chart #${keep} is preferred. Review open work before archiving its duplicate.`
        : `Chart #${keep} is the working chart. The archived chart remains available for review.`;
    return `<div class="du-file"><span>${esc(msg)}</span>${b(c.status === "same" ? "Review archival" : "Review restoration", `du-check:${c.left.id}:${c.right.id}:${keep}`)}</div><div id="du-plan"></div>`;
  }
  const label = (p) => `#${p.id} · ${p.name}`;
  function inventory(d) {
    plan = d;
    const { counts, balance_cents, blockers } = d.inventory;
    const restore = d.action === "restore";
    const details = Object.entries(counts)
      .map(([k, n]) => `<div><dt>${esc(k.replaceAll("_", " "))}</dt><dd>${n}</dd></div>`)
      .join("");
    return panel(
      restore ? "Restore an archived chart" : "Archive as a duplicate",
      `<div class="body du-plan">
      <div class="du-cards"><div><small>Preferred chart</small><strong>${esc(label(d.primary))}</strong></div>
      <div><small>${restore ? "Restore" : "Archive"} · ${esc(d.previous_status)} → ${esc(d.next_status)}</small><strong>${esc(label(d.source))}</strong></div></div>
      <p>Duplicate account balance · <strong>${money(balance_cents)}</strong></p>
      ${details ? `<details><summary>Records staying on chart #${d.source.id}</summary><dl class="du-counts">${details}</dl></details>` : ""}
      ${blockers.length ? `<h3>Resolve before archiving</h3><ul>${blockers.map((x) => `<li>${esc(x.reason)} · ${x.count}</li>`).join("")}</ul>` : ""}
      ${d.history.length ? `<details><summary>Earlier links</summary>${d.history.map((r) => `<p>${esc(r.created_at.slice(0, 10))} · ${esc(r.name)} · ${r.action === "file" ? "Archived under" : "Restored from"} #${r.keep_id} · ${esc(r.reason)}</p>`).join("")}</details>` : ""}
      ${notice(restore ? "This will make the chart independent again. Previous passes stay closed. Compare the identities again before filing a new link." : "Review the duplicate’s alerts, medications and outstanding clinical obligations separately. Filing locks new activity on the duplicate and closes its passes. No visits, account entries, consents or clinical records are copied.")}
      ${!blockers.length ? actions(b(restore ? "Restore chart" : "Archive duplicate", "du-sign", "")) : ""}</div>`,
    );
  }
  action("du-check", (x, y, k) => {
    if (admin() && $("#du-plan"))
      $("#du-plan").innerHTML = remote(path + "preview", inventory, {
        left: +x,
        right: +y,
        keep_id: +k,
      });
  });
  action("du-sign", () => {
    const d = plan;
    if (!d || !admin() || !$("#du-plan")) return;
    const restore = d.action === "restore";
    const keep = d.primary.id,
      id = d.source.id;
    const request = requestId();
    dialog(
      restore ? "Restore duplicate" : "Confirm duplicate",
      `<div class="wide">${notice(`${restore ? "Restore" : "Archive"} ${label(d.source)}. Preferred chart ${label(d.primary)}.`)}</div>` +
        field(
          "chart_number",
          "Duplicate chart number",
          "text",
          "",
          'inputmode="numeric" required autocomplete="off"',
        ) +
        field("reason", "Link decision", "textarea", "", 'required maxlength="500"') +
        confirm(
          restore
            ? "I verified the original status and want separate charts again."
            : "I verified identity, reviewed clinical and account history, and arranged follow-up on the preferred chart.",
        ),
      async (val) => {
        await api(path + "file", {
          left: Math.min(keep, id),
          right: Math.max(keep, id),
          action: d.action,
          keep_id: keep,
          digest: d.digest,
          reason: val.reason,
          chart_number: val.chart_number,
          request_id: request,
          confirm: true,
        });
      },
      restore ? "Confirm restoration" : "Confirm archival",
    );
  });
  const history = document.createElement("dialog");
  history.id = "du-history";
  history.setAttribute("aria-label", "Linked clinical history");
  document.body.append(history);
  let options;
  function historyBody(d) {
    const show = d.events
      .map(
        (e) =>
          `<details><summary><strong>${esc(e.date)} · Chart #${e.chart_id}</strong> · ${esc(e.kind.replaceAll("_", " "))} #${e.id}<small>${esc(String(e.record.title || e.record.description || e.record.body || e.record.reason || e.record.note || e.record.provider || "").slice(0, 135))}</small></summary>${clinicalPrintRecord(e)}</details>`,
      )
      .join("");
    const end = d.offset + d.events.length;
    return `<div class="du-cards">${d.people.map((p) => `<div><strong>${esc(label(p.chart))}</strong><small>${esc(p.chart.dob)} · ${esc(p.chart.status)}</small>${p.alerts ? `<p>${esc(p.alerts)}</p>` : ""}</div>`).join("")}</div>
   <div class="du-banner"><strong>${d.total} ${d.total === 1 ? "entry" : "entries"}</strong>${d.total ? `${d.offset + 1}–${end}` : ""}${d.offset ? b("Previous entries", "du-turn:" + (d.offset - 60)) : ""}${end < d.total ? b("More entries", "du-turn:" + end) : ""}</div>${show || notice("No clinical entries match these filters.")}`;
  }
  function results() {
    $("#du-events").innerHTML = remote(path + "timeline", historyBody, options);
  }
  function closeHistory() {
    if (history.open) history.close();
    history.replaceChildren();
    options = null;
  }
  history.addEventListener("cancel", (e) => {
    e.preventDefault();
    closeHistory();
  });
  history.addEventListener("submit", (e) => {
    e.preventDefault();
    options = { ...options, ...Object.fromEntries(new FormData(e.target)), offset: 0 };
    results();
  });
  action("du-close", closeHistory);
  action("du-turn", (offset) => {
    options.offset = +offset;
    results();
    history.scrollTop = 0;
  });
  action("du-history", (keep, source) => {
    if (!clinical() || target(+source) !== +keep) return;
    options = { keep_id: +keep, duplicate_id: +source, offset: 0 };
    history.innerHTML = `<div class="du-banner"><h2>Linked clinical history</h2>${b("Close history", "du-close")}</div>
   ${notice("Read-only comparison. Verify which chart each entry came from. Patient copies and portal selections remain separate.")}
   <form class="rcm-filters">${field("from", "From", "date")}${field("through", "Through", "date")}${field("q", "Find entries", "search", "", "maxlength=200")}<button>Filter entries</button></form><div id="du-events"></div>`;
    history.showModal();
    results();
  });
  function banner(tab) {
    const pid = patientId;
    const keep = target(pid);
    if (!keep && !["Patients", "Chart", "Treatment", "Imaging", "Account", "Forms"].includes(tab))
      return "";
    const archived = keep
      ? [pid]
      : Object.keys(state.duplicate_charts || {})
          .map(Number)
          .filter((id) => target(id) === pid);
    if (!archived.length) return "";
    const id = keep || pid;
    return `<div class="du-archive"><strong>${keep ? "Archived duplicate · use chart #" + id + " for new work" : "Linked history · " + archived.length + " archived"}</strong>
   ${archived
     .map((source) =>
       actions(
         b(
           keep ? "Open preferred chart" : "Open archived #" + source,
           `jump:Patients:${keep || source}:Overview`,
         ),
         clinical()
           ? b(
               "Compare history" + (archived.length > 1 ? ` #${source}` : ""),
               `du-history:${id}:${source}`,
             )
           : "",
         admin()
           ? b(
               "Manage link" + (archived.length > 1 ? ` #${source}` : ""),
               `du-pair:${id}:${source}`,
             )
           : "",
       ),
     )
     .join("")}</div>`;
  }
  window.addEventListener("enamel-logout", () => {
    plan = null;
    closeHistory();
  });
  window.enamelConsolidation = { control, banner };
})();
