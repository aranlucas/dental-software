"use strict";
(() => {
  const { notice, confirm, check, dialog, requestId, byId: get, button: b, summary } = workspace;
  const due = (q) => q.lines.filter((l) => l.status === "due");
  function title(x) {
    return `${x.title} · v${x.version}${x.translation ? ` · ${x.translation.title} · ${window.enamelTranslations.tag(x.translation)}` : ""}`;
  }
  function choices(data) {
    return data
      .map((q, i) => {
        const p = patient(q.patient_id);
        return `<div class="fp-pick">${check(`pick_${i}`, `${p.name} · Visit #${q.appointment_id} · ${q.start.slice(11, 16)} · ${get("form_packets", q.packet_id).name}`, `data-packet-index="${i}"`)}
       <small>Patient #${p.id} · ${esc(p.dob || "Birth date unavailable")}</small><p>${esc(
         due(q).map(title).join(", "),
       )}</p></div>`;
      })
      .join("");
  }
  function review(plan) {
    const rows = plan.visits
      .map(
        (v) => `<section class="fp-review">
    <h4>${esc(v.person.name)} · Visit #${v.appointment_id} · ${esc(v.start.slice(11, 16))}</h4>
    <small>Patient #${v.patient_id} · ${esc(v.person.dob || "Birth date unavailable")}</small>
    ${v.forms.map((f) => `<p><strong>${esc(title(f))}</strong><small>${f.sources.map((s) => `${esc(s.name)} · #${s.appointment_id}`).join(" / ")}</small></p>`).join("")}
    </section>`,
      )
      .join("");
    return (
      summary([
        ["Patients", plan.people, plan.day],
        ["Packets", plan.packets, "Reviewed"],
        ["New drafts", plan.forms, "Blank forms"],
        ["Shared", plan.shared, "Duplicates avoided"],
      ]) +
      notice(
        "Per-visit forms stay with their appointment. A draft also satisfies other matching requests for this patient, including packets outside the selection.",
      ) +
      rows +
      confirm("I checked every patient and form. Create these drafts without issuing passes.")
    );
  }
  window.enamelPacketBatch = function (data) {
    const epoch = window.enamelSessionEpoch,
      chart = patientId,
      day = data[0]?.day;
    if (!day) throw Error("Refresh forms due to select packets.");
    let request = null,
      generation = 0;
    const controls = `<div class="actions">${b(data.length > 50 ? "Select first 50" : "Select all", "fp-choose-all")}${b("Clear", "fp-choose-none")}<span id="fp-total" role="status"></span></div>`;
    const html = `<div class="wide" id="fp-batch"><div id="fp-picker">
    ${notice(`${day} · Choose up to 50 scheduled packets that need drafts. Unavailable templates are excluded. Review up to 250 new forms together.`)}
    ${controls}<div class="fp-picks">${choices(data)}</div>
    ${b("Preview drafts", "fp-preview", "")}</div><div id="fp-check" hidden></div></div>`;
    dialog(
      "Prepare several packets",
      html,
      async (values) => {
        if (!request || !values.confirm)
          throw Error("Preview and confirm the selected packets first.");
        await api("packets/batch", request);
      },
      "Create reviewed drafts",
      true,
    );
    const root = $("#fp-batch"),
      picker = $("#fp-picker"),
      result = $("#fp-check"),
      form = $("#dialog"),
      preview = picker.querySelector('[data-work="fp-preview"]');
    const inputs = [...root.querySelectorAll("[data-packet-index]")];
    function selected() {
      return inputs.filter((n) => n.checked).map((n) => data[Number(n.dataset.packetIndex)]);
    }
    function sync() {
      generation++;
      request = null;
      const count = selected().length;
      root.querySelector("#fp-total").textContent = `${count} selected`;
      root.querySelector("#fp-total").classList.toggle("fp-over", count > 50);
      preview.disabled = count === 0 || count > 50;
      result.hidden = true;
      result.replaceChildren();
      picker.hidden = false;

      $("#form-error").textContent = count > 50 ? "Choose no more than 50 packets." : "";
    }
    root.addEventListener("change", (event) => {
      if (event.target.matches("[data-packet-index]")) sync();
    });
    root.addEventListener("click", async (event) => {
      const button = event.target.closest("[data-work]");
      if (!button) return;
      const action = button.dataset.work;
      if (!["fp-choose-all", "fp-choose-none", "fp-preview", "fp-adjust"].includes(action)) return;
      event.stopPropagation();
      if (action === "fp-adjust") {
        sync();
        preview.focus();
        return;
      }
      if (action !== "fp-preview") {
        inputs.forEach((node, i) => (node.checked = action === "fp-choose-all" && i < 50));
        sync();
        return;
      }
      const stamp = ++generation,
        payload = { day, previews: selected() };
      const current = () =>
        stamp === generation &&
        root.isConnected &&
        form.open &&
        epoch === window.enamelSessionEpoch &&
        chart === patientId;
      preview.disabled = true;
      $("#form-error").textContent = "";
      try {
        const { preview: plan, digest } = await api("packets/batch-preview", payload);
        if (!current()) return;
        picker.hidden = true;
        result.hidden = false;
        result.innerHTML = b("Change selection", "fp-adjust") + review(plan);
        request = { ...payload, confirm: true, digest, request_id: requestId() };

        result.querySelector("button").focus({ preventScroll: true });
        form.scrollTop = 0;
      } catch (error) {
        if (current()) $("#form-error").textContent = error.message;
      } finally {
        if (current()) preview.disabled = false;
      }
    });
    form.addEventListener(
      "close",
      () => {
        generation++;
        request = null;
        root.remove();
      },
      { once: true },
    );
    sync();
  };
})();
