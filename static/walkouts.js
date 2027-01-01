"use strict";
(() => {
  const {
    section,
    button: b,
    role,
    records: rows,
    byId: get,
    action,
    note,
    dialog,
    check,
    confirm,
    paper,
    notice,
    actions,
    requestId,
    events,
    go,
  } = workspace;
  const title = "Walkouts",
    kind = "walkouts",
    path = "cashier/walkouts";
  const visible = () => role("admin", "billing", "read_only"),
    edit = () => role("admin", "billing");
  const head = (p) => p.guarantor_id || p.id;
  const held = (id) => rows("collection_events").findLast((x) => x.patient_id === id)?.hold;
  const members = (p) => rows("patients").filter((x) => head(x) === head(p));
  const moneyDue = (n) => (n < 0 ? `${money(-n)} credit` : money(n));
  let recent = null;
  window.addEventListener("enamel-logout", () => {
    recent = null;
  });
  function totals(a) {
    const changes =
      a.charges + a.adjustments + a.refunds - a.insurance_payments - a.patient_payments;
    const items = [
      ["Previous balance", a.prior, true],
      ["Charges", a.charges],
      ["Adjustments", a.adjustments || null],
      ["Refunds and returns", a.refunds || null],
      ["Insurance payments", a.insurance_payments ? -a.insurance_payments : null],
      ["Patient payments", -a.patient_payments],
      a.balance == null ? ["Net activity", changes] : ["Closing balance", a.balance, true],
    ];
    return `<dl class="wo-totals">${items
      .filter(([, value]) => value != null)
      .map(
        ([label, value, balance]) =>
          `<div><dt>${label}</dt><dd>${balance ? moneyDue(value) : money(value || 0)}</dd></div>`,
      )
      .join("")}</dl>`;
  }
  function line(entry) {
    const t = entry.treatment;
    const caption = t ? [t.code, t.description].filter(Boolean).join(" · ") : entry.label;
    const extra = t
      ? [t.tooth && `Tooth ${t.tooth}`, t.surfaces, t.provider].filter(Boolean).join(" · ")
      : entry.method;
    return `<div class="wo-line"><div>${esc(caption)}${extra ? `<small>${esc(extra)}</small>` : ""}</div><b>${money(entry.amount_cents)}</b></div>`;
  }
  function upcoming(a) {
    if (!a) return `<p class="wo-next">No upcoming appointment on file.</p>`;
    const time = a.start.replace("T", " ").slice(0, 16);
    return `<div class="wo-next"><b>Next appointment</b><span>${esc([time, a.provider, a.site].filter(Boolean).join(" · "))}</span>
     <small>${esc([a.address, a.phone].filter(Boolean).join(" · "))}</small></div>`;
  }
  function sheet(s, id) {
    const group = s.members.length > 1;
    return `<article class="wo-page">
    <div class="wo-eyebrow"><span>${id ? `Walkout #${id}` : "Review before saving"}</span><span>Fictional practice</span></div>
    <h2>${group ? "Family visit statement" : "Visit statement"}</h2>
    <p>Activity on ${esc(s.day)} · Prepared ${esc(s.printed_as_of)}</p>
    ${s.members
      .map(
        (m) => `<div class="wo-member">
      <h3>${esc(m.name)}</h3>
      ${m.entries.map(line).join("") || "<p>No activity this day.</p>"}
      ${totals(m.amounts)}${s.show_next ? upcoming(m.appointment) : ""}
    </div>`,
      )
      .join("")}
    ${group ? `<div class="wo-combined"><h3>Selected accounts combined</h3>${totals(s.amounts)}</div>` : ""}
    ${s.message ? `<p class="wo-message">${esc(s.message)}</p>` : ""}
    <p class="wo-foot">${s.show_balance ? "Balances reflect posted activity through the selected day. Pending insurance benefits are excluded." : "This statement shows the selected day only. Prior balances are omitted."}
    ${s.show_next ? " Appointment details reflect the preparation date. Please confirm any changes with the office." : ""}</p>
   </article>`;
  }
  function history(item) {
    const s = item.snapshot,
      blocked = item.status !== "saved",
      fresh = item.id === recent;
    const available = s.members.every((m) => {
      const p = patient(m.patient_id);
      return (
        p && p.name === m.name && head(p) === item.selection.guarantor_id && !held(m.patient_id)
      );
    });
    return `<div class="wo-row ${fresh ? "wo-recent" : ""}">
     <div><b>Walkout #${item.id} · ${esc(s.day)}</b><small>${esc(s.members.map((m) => m.name).join(", "))}</small><small>${esc(date(item.created_at))} · ${esc(item.recorded_by.name)}</small></div>
     <div><b>${money(s.amounts.charges)}</b><small>Charges</small></div>
     <div><b>${money(s.amounts.patient_payments)}</b><small>Patient payments</small></div>
     ${blocked ? `<div>${badge("withdrawn")}</div>` : actions(available ? b(`Print walkout #${item.id}`, `wo-print:${item.id}`, fresh ? "" : "secondary") : "<small>Check recipients or holds.</small>", edit() ? b("Withdraw", `wo-withdraw:${item.id}`) : "")}
     ${blocked ? `<details><summary>Withdrawal history</summary>${events(item)}</details>` : ""}
   </div>`;
  }
  function view() {
    const p = current();
    if (!p) return notice("Select a patient to see their visit statements.");
    const items = rows(kind)
      .filter((x) => x.selection.members.includes(patientId))
      .reverse();
    return (
      toolbar(
        "Visit statements",
        `${esc(p.name)} · One day's services, payments and adjustments.`,
        actions(
          b("Family checkout", `jump:Finance:${patientId}`),
          edit() ? b("New walkout", "wo-open", "") : "",
        ),
      ) +
      (held(patientId)
        ? notice("A statement hold is active. Check Collections before issuing a visit statement.")
        : "") +
      panel(
        "Walkout history",
        items.map(history).join("") ||
          `<div class="body">${notice("No visit statements have been issued for this patient.")}</div>`,
      ) +
      notice(
        "Reprints use the saved amounts and appointment details. Withdraw a saved statement to prevent further reprints. Account entries and collections activity are unchanged.",
      )
    );
  }
  section("Finance", "Checkout", title, view, visible);
  section("Account", "Ledger & insurance", title, view, visible);
  action("wo-open", (pidArg, activityDate) => {
    if (pidArg) {
      if (!patient(Number(pidArg)))
        throw Error("Refresh the patient list before preparing the statement.");
      go("Finance", "Walkouts", Number(pidArg));
    }
    const p = current(),
      people = members(p),
      epoch = window.enamelSessionEpoch,
      req = requestId(),
      pid = p.id;
    if (held(pid)) throw Error("Review the statement hold in Collections before proceeding.");
    let version = 0,
      prepared = null;
    const options = people.filter((m) => m.id !== pid);
    dialog(
      "New walkout",
      `<div class="wide" id="wo-options">` +
        note(
          `${p.name} is included. Review any other recipients and confirm permission before sharing confidential information.`,
        ) +
        field(
          "day",
          "Activity date",
          "date",
          activityDate || localDate(),
          `required max="${localDate()}"`,
        ) +
        (options.length
          ? `<fieldset class="wide"><legend>Additional family accounts</legend>${options.map((m) => check("member_" + m.id, m.name + (held(m.id) ? " · Statement hold" : ""), held(m.id) ? "disabled" : "")).join("")}</fieldset>`
          : "") +
        check("show_balance", "Include previous and closing balances") +
        check("show_next", "Show each next appointment") +
        field("message", "Patient message (optional)", "textarea", "", "maxlength=700 rows=3") +
        `</div><div class="wide"><button id="wo-check" type="button" class="secondary">Preview walkout</button></div><div id="wo-result" aria-live="polite" class="wide"></div>`,
      async (d) => {
        if (!prepared || !d.confirm)
          throw Error("Preview the selected accounts and confirm the details first.");
        const saved = await api(path + "/save", { ...prepared, request_id: req, confirm: true });
        if (epoch === window.enamelSessionEpoch && pid === patientId) {
          recent = saved.id;
          go(tab === "Account" ? "Account" : "Finance", title, pid);
        }
      },
      "Save walkout",
      true,
    );
    const form = $("#form"),
      optionsBox = $("#wo-options"),
      output = $("#wo-result"),
      trigger = $("#wo-check");
    const clear = () => {
      prepared = null;
      version++;
      output.replaceChildren();
      $("#form-error").textContent = "";
    };
    optionsBox.addEventListener("input", clear);
    $("#dialog").addEventListener(
      "close",
      () => {
        version++;
        prepared = null;
        output.replaceChildren();
        optionsBox.replaceChildren();
      },
      { once: true },
    );
    trigger.addEventListener("click", async () => {
      clear();
      if (!form.reportValidity()) return;
      const currentVersion = version;
      const valid = () =>
        epoch === window.enamelSessionEpoch &&
        pid === patientId &&
        version === currentVersion &&
        output.isConnected &&
        $("#dialog").open;
      trigger.disabled = true;
      try {
        const d = Object.fromEntries(new FormData(form));
        const selection = {
          patient_id: pid,
          guarantor_id: head(p),
          members: [pid, ...options.filter((x) => d["member_" + x.id]).map((x) => x.id)],
          day: d.day,
          show_balance: !!d.show_balance,
          show_next: !!d.show_next,
          message: d.message,
        };
        const { snapshot, digest } = await api(path + "/preview", selection);
        if (!valid()) return;
        prepared = { selection, digest };
        output.innerHTML =
          sheet(snapshot, null) +
          confirm(
            "I reviewed the amounts and verified permission to include all selected accounts.",
          );
        output.scrollIntoView({ block: "start" });
      } catch (err) {
        if (valid()) $("#form-error").textContent = err.message;
      } finally {
        trigger.disabled = false;
      }
    });
  });
  action("wo-print", async (id) => {
    const pid = patientId,
      epoch = window.enamelSessionEpoch;
    const item = await api(`${path}/${id}`, undefined, "GET");
    if (
      epoch !== window.enamelSessionEpoch ||
      pid !== patientId ||
      !item.snapshot.members.some((m) => m.patient_id === pid)
    )
      return;
    paper(`Walkout #${item.id}`, sheet(item.snapshot, item.id));
  });
  action("wo-withdraw", (id) => {
    const item = get(kind, id);
    dialog(
      "Withdraw walkout",
      note(
        `Visit statement #${id} · ${item.snapshot.members.map((m) => m.name).join(", ")} · ${item.snapshot.day}. Reprinting will be disabled. Charges and payments stay on the account.`,
      ) +
        field("reason", "Withdrawal reason", "textarea", "", "required maxlength=700") +
        confirm("I checked the statement and want to withdraw it."),
      async (d) =>
        api(`${path}/${id}/withdraw`, {
          patient_id: item.patient_id,
          revision: item.revision,
          reason: d.reason,
          confirm: !!d.confirm,
        }),
      "Withdraw walkout",
    );
  });
})();
