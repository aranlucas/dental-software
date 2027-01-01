"use strict";
(() => {
  const {
    role,
    records,
    button: b,
    actions,
    action,
    notice,
    dialog,
    confirm,
    requestId,
  } = workspace;
  const { timeline, pending, plans } = window.enamelSequences;
  const root = (p) => p.root_id || p.id;
  const clinic = () => role("admin", "clinician");
  function history(item) {
    const versions = records("visit_sequences")
      .filter((p) => p.patient_id === item.patient_id && root(p) === root(item))
      .reverse();
    return `<details class="sq-versions"><summary>Sequence history · ${versions.length} ${versions.length === 1 ? "version" : "versions"}</summary>${versions.map((v) => `<section><strong>Version ${v.version} · ${esc(v.name)} · ${esc(v.status)}</strong><small>${esc(date(v.created_at))} · ${esc(v.recorded_by.name)}</small>${v.reason ? `<p>${esc(v.reason)}</p>` : ""}<ol>${v.entries.map((e, i) => `<li>Queue #${e.queue_id} · ${i ? `${e.after_days} days after prior visit` : `First target ${esc(v.first_target)}`} · Queue revision ${e.queue_revision}</li>`).join("")}</ol></section>`).join("")}</details>`;
  }
  function controls(item) {
    const id = item.id;
    return actions(
      clinic() && item.status === "active"
        ? b("Revise order", `sq-revise:${id}:revise`) +
            b("Retire sequence", `sq-revise:${id}:retire`)
        : "",
    );
  }
  window.enamelSequenceRevision = { history, controls };
  let draft = null;
  window.addEventListener("enamel-logout", () => {
    draft = null;
  });
  $("#dialog").addEventListener("close", () => {
    if (!$("#dialog").open) draft = null;
  });
  const active = (d) =>
    d && draft === d && d.pid === patientId && d.epoch === window.enamelSessionEpoch;
  function available(d, i, jump) {
    if (d.retire || !pending(d.order[i].q)) return -1;
    let n = i + jump;
    while (n >= 0 && n < d.order.length) {
      if (pending(d.order[n].q)) return n;
      n += jump;
    }
    return -1;
  }
  function cards(d) {
    return d.order
      .map((v, i) => {
        const locked = d.retire || !pending(v.q);
        const move = (delta, label) =>
          available(d, i, delta) >= 0 ? b(label, `sq-move:${i}:${delta}`) : "";
        return `<div class="sq-edit-card"><strong>${i + 1}. ${esc(v.q.reason)} · #${v.q.id}</strong>
   <small>${esc(v.q.status)} · ${esc(v.q.provider)} · ${esc(v.q.operatory)}</small>
   ${v.a ? `<p>Booked ${esc(v.a.start.replace("T", " "))}</p>` : ""}
   ${i ? (locked ? `<p>${v.entry.after_days} days after prior visit</p>` : field("sqgap" + i, `Days before visit ${i + 1}`, "number", d.gaps[i], "min=0 max=730 required")) : ""}
   ${!locked ? actions(move(-1, "Move earlier"), move(1, "Move later")) : ""}
   <p class="sq-target" id="sq-date-${i}"></p></div>`;
      })
      .join("");
  }
  function refresh(d, reset = true) {
    if (reset) $("#sq-revise-confirm input").checked = false;
    let base = $("#form").elements.namedItem("sqfirst")?.value || d.item.first_target;
    for (const [i, v] of d.order.entries()) {
      const gap = $("#form").elements.namedItem("sqgap" + i);
      if (gap) d.gaps[i] = gap.value;
      const n = Number(d.gaps[i]);
      if (i)
        base =
          base && d.gaps[i] !== "" && Number.isInteger(n) && n >= 0 && n <= 730
            ? dayOffset(base, n)
            : "";
      $("#sq-date-" + i).textContent = base
        ? `Target ${base}${v.date && v.date < base ? " · Visit earlier than target" : ""}`
        : "Check interval";
      if (v.date) base = v.date;
    }
  }
  action("sq-move", (id, direction) => {
    const d = draft;
    if (!active(d)) throw Error("Reopen the visit sequence.");
    const i = +id,
      j = available(d, i, +direction);
    if (j < 0) return;
    [d.order[i], d.order[j]] = [d.order[j], d.order[i]];
    $("#sq-order").innerHTML = cards(d);
    refresh(d);
  });
  action("sq-revise", (id, mode) => {
    const item = plans().find(
      (p) => p.id === +id && p.patient_id === patientId && p.status === "active",
    );
    if (!clinic() || !item) throw Error("Refresh the visit sequence.");
    const retire = mode === "retire",
      order = timeline(item);
    const d = {
      item,
      order,
      gaps: order.map((v) => v.entry.after_days),
      retire,
      epoch: window.enamelSessionEpoch,
      pid: patientId,
      req: requestId(),
    };
    draft = d;
    const fixed = retire || !pending(order[0].q);
    const copy = retire
      ? "Pending visits return to the tracker as standalone requests. Booked visits stay on the schedule. This action cannot be undone."
      : "Move pending visits and review the new dates. Intervals stay with their positions. Scheduled, closed and completed visits stay fixed.";
    dialog(
      retire ? "Retire visit sequence" : "Revise visit sequence",
      `<div class="wide"><b>${esc(current().name)} · ${esc(item.name)} · Version ${item.version}</b>
 ${notice(copy)}${!retire && item.case_id ? notice("Keep the phase order of the accepted case.") : ""}</div>` +
        (!retire
          ? field("sqname", "Sequence name", "text", item.name, "required maxlength=140")
          : "") +
        (!fixed ? field("sqfirst", "First target", "date", item.first_target, "required") : "") +
        `<div class="wide" id="sq-order">${cards(d)}</div>` +
        field("sqreason", "Reason for scheduling staff", "text", "", "required maxlength=140") +
        `<div class="wide" id="sq-revise-confirm">${confirm(retire ? "Release the visits and retain their booking history." : "Keep these visits in the reviewed order.")}</div>`,
      async (f) => {
        if (!active(d) || !f.confirm) throw Error("Review this visit sequence before saving.");
        const entries = d.order.map((v, i) => ({
          queue_id: v.q.id,
          queue_revision: v.q.revision,
          appointment_start: v.a?.start ?? null,
          after_days: +d.gaps[i],
        }));
        await api("sequences/revise", {
          patient_id: d.pid,
          previous_id: item.id,
          mode,
          name: retire ? item.name : f.sqname,
          first_target: fixed ? item.first_target : f.sqfirst,
          entries,
          reason: f.sqreason,
          request_id: d.req,
          confirm: true,
        });
      },
      retire ? "Confirm retirement" : "Save new version",
      true,
    );
    refresh(d, false);
    for (const node of [
      $("#sq-order"),
      $("#form").elements.namedItem("sqfirst"),
      $("#form").elements.namedItem("sqname"),
      $("#form").elements.namedItem("sqreason"),
    ]) {
      node?.addEventListener("input", () => {
        if (active(d)) refresh(d);
      });
    }
  });
})();
