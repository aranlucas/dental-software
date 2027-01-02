"use strict";
(() => {
  const { tools, eligible, linked, name, edit } = window.enamelHouseholds;
  const {
    action,
    actions,
    button: b,
    check,
    confirm,
    dialog,
    select,
    note,
    paper,
    notice,
    requestId,
  } = workspace;
  const path = "households/move";
  const display = (id) => (patient(id) ? name(patient(id)) : `Patient #${id}`);
  const allowed = (p) => p.status === "active" && !state.duplicate_charts?.[p.id];
  function opened(fn) {
    const version = window.enamelSessionEpoch,
      pid = patientId;
    return () => {
      const modal = $("#dialog");
      if (version !== window.enamelSessionEpoch || pid !== patientId || !modal.open) return;
      modal.addEventListener(
        "close",
        () => {
          if (!modal.open && version === window.enamelSessionEpoch && pid === patientId) fn();
        },
        { once: true },
      );
      return { skipReload: true };
    };
  }
  const asChoices = (people, empty) => [["", empty], ...people.map((p) => [p.id, name(p)])];
  function choose(h, mode) {
    const members = linked(h);
    const single = mode === "head";
    const membersList = single
      ? note(
          "Everyone stays together. Select one active member to take responsibility for this household.",
        )
      : `<fieldset class="wide hh-card"><legend>Move these members</legend><div class="hh-grid">${members.map((p) => check(`member-${p.id}`, name(p) + (p.id === h ? " · Current guarantor" : ""), `data-member="${p.id}" ${p.id === patientId ? "checked" : ""}`)).join("")}</div></fieldset>`;
    dialog(
      single ? "Change household guarantor" : "Move or separate members",
      membersList +
        `<div class="wide hh-grid" id="hh-to"></div>` +
        note(
          "The new guarantor must be active. Moving members changes how future household statements are grouped. Review authorization before saving.",
        ),
      async (d) => {
        const form = {
          source_id: h,
          destination_id: +d.dest,
          member_ids: single
            ? members.map((p) => p.id)
            : members.filter((p) => d[`member-${p.id}`]).map((p) => p.id),
          replacement_id: d.fallback ? +d.fallback : null,
        };
        if (!form.member_ids.length) throw Error("Choose at least one family member.");
        let review;
        const next = opened(() => checkPlan(form, review));
        review = await api(path + "/preview", form);
        return next();
      },
      "Review household change",
      true,
    );
    const list = $("#hh-to");
    function refresh() {
      const isSelected = (p) => single || $(`#dialog [data-member="${p.id}"]`).checked;
      const move = members.filter(isSelected),
        remaining = members.filter((p) => !isSelected(p));
      const choices = move.filter((p) => p.id !== h && allowed(p));
      const dest = list.querySelector("[name='dest']")?.value;
      const other = list.querySelector("[name='fallback']")?.value;
      const heads = single ? [] : state.patients.filter((p) => p.id !== h && eligible(p));
      const valid = [...choices, ...heads];
      const pick = valid.some((p) => p.id === +dest) ? dest : valid.length === 1 ? valid[0].id : "";
      const available = remaining.filter(allowed);
      list.innerHTML =
        select(
          "dest",
          single ? "New guarantor" : "Guarantor for selected members",
          asChoices(valid, "Choose a guarantor"),
          pick,
          "required",
        ) +
        (move.some((p) => p.id === h) && remaining.length
          ? select(
              "fallback",
              "Guarantor for remaining members",
              asChoices(available, "Choose a guarantor"),
              available.length === 1 ? available[0].id : other,
              "required",
            ) +
            (available.length
              ? ""
              : note("Select all members or leave an active member to take over."))
          : "") +
        (!single && choices.length
          ? note(
              "Select a moving member to form a new household, or select another household’s guarantor to join it.",
            )
          : "");
    }
    refresh();
    for (const box of document.querySelectorAll("#dialog [data-member]"))
      box.addEventListener("change", refresh);
  }
  function checkPlan(form, r) {
    const fmt = (id) =>
      esc(name(r.members.find((m) => m.person.id === id)?.person || { id, name: "Chart" }));
    const request_id = requestId();
    const members = table(
      ["Member", "Current guarantor", "New guarantor", ...(r.financial ? ["Balance"] : [])],
      r.members.map(({ person, from, to, amount_cents, attention }) =>
        row([
          `<strong>${fmt(person.id)}</strong><small>${esc(person.status)}</small>`,
          fmt(from),
          from === to ? "Unchanged" : `<strong>${fmt(to)}</strong>`,
          ...(r.financial
            ? [`${money(amount_cents)}<small>${esc((attention || []).join(" · "))}</small>`]
            : []),
        ]),
      ),
    );
    const accounts = r.financial
      ? table(
          ["Guarantor", "Current balance", "After change"],
          r.accounts.map((x) => row([fmt(x.id), money(x.before), money(x.after)])),
        )
      : "";
    dialog(
      "Review household change",
      `<div class="wide hh-content" data-phone-rows>${members}${accounts}</div>` +
        note(
          "Each chart keeps its own visits, ledger, payment agreements, memberships, consents and contact information. Portal passes for reassigned patients expire. Review payment authority, active plans and pending statements after the move.",
        ) +
        field("reason", "Reason for change", "textarea", "", "required maxlength=500") +
        confirm("I verified authority and reviewed the new household assignments."),
      async (d) => {
        await api(path, { form, digest: r.digest, reason: d.reason, request_id, confirm: true });
      },
      "Save household change",
      true,
    );
  }
  action("hh-transfer", (h, mode) => choose(+h, mode));
  action("hh-log", async (pid) => {
    const version = window.enamelSessionEpoch;
    const log = await api("households/history", { patient_id: +pid });
    if (version !== window.enamelSessionEpoch || patientId !== +pid) return;
    const rows = log.moves
      .map(
        (x) =>
          `<article><h3>${esc(new Date(x.at).toLocaleString())} · ${esc(x.author)}</h3><p>${esc(x.reason)}</p>${table(
            ["Patient at time of change", "Prior guarantor", "Next guarantor"],
            x.changes.map((m) =>
              row([esc(`#${m.patient_id} · ${m.name}`), esc(display(m.from)), esc(display(m.to))]),
            ),
          )}</article>`,
      )
      .join("");
    paper(
      `Household history · ${display(+pid)}`,
      rows || notice("No reviewed household moves for this chart."),
    );
  });
  tools.push((head, members) => {
    if (!head) return "";
    const available = edit() && !state.duplicate_charts?.[head.id];
    return panel(
      "Household changes",
      `<div class="body">${actions(available && members.some((p) => p.id !== head.id && allowed(p)) ? b("Change guarantor", `hh-transfer:${head.id}:head`) : "", available ? b("Move members", `hh-transfer:${head.id}:members`) : "", b("Household history", `hh-log:${patientId}`))}</div>`,
    );
  });
  window.enamelHouseholds.nextReview = opened;
})();
