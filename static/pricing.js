"use strict";
(() => {
  const {
    records: rows,
    byId: get,
    role,
    action,
    button: b,
    note,
    paper,
    facts,
    dialog,
    confirm,
    requestId,
  } = workspace;
  function buttons(f, r) {
    if (f.status !== "recorded") return "";
    const history = rows("estimate_pricing").find((x) => x.file_id === f.id);
    if (history) return b("Review pricing 835", `prc-review:${history.id}`);
    if (["sent", "information"].includes(r.status) && role("admin", "billing"))
      return b("Import pricing 835", `prc-open:${f.id}`);
    return "";
  }
  window.enamelPricing = Object.freeze({ buttons });
  function evidence(item) {
    const a = item.advice,
      q = a.claims[0],
      e = item.estimate;
    const services = e.lines.map((l) => {
      const s = q.lines.find((line) => line.control === `ENAMEL-EST-${l.procedure_id}`);
      return row([
        `<b>${esc(s.code)}</b><small>Procedure #${l.procedure_id} · ${esc(l.decision)}</small>`,
        money(s.fee_cents),
        money(l.benefit_cents),
        money(l.reduction_cents),
        `${money(l.patient_cents)}<small>Deductible ${money(l.deductible_cents)}</small>`,
        s.adjustments
          .map((x) => `<small>${esc(x.group)} ${esc(x.reason)} · ${money(x.amount_cents)}</small>`)
          .join("") + s.remarks.map((x) => `<small>${esc(x)}</small>`).join(""),
      ]);
    });
    services.push(
      row([
        "<b>Total</b>",
        money(q.fee_cents),
        money(e.benefit_cents),
        money(e.reduction_cents),
        `<b>${money(e.patient_cents)}</b><small>Deductible ${money(e.deductible_cents)}</small>`,
        "",
      ]),
    );
    return (
      facts({
        Patient: q.patient,
        Member: q.member_id,
        Payer: a.carrier,
        Payee: a.payee,
        Trace: a.reference,
        "Payer control": q.payer_reference,
        "Benefit reference": `${e.reference} · ${q.estimate_reference ? "From G3" : "Manual entry"}`,
        "835 date": a.received_on,
        Received: e.received_on,
        Validity: `${e.effective} – ${e.expires}`,
      }) +
      `<div class="pde-result">${table(["Service", "Fee", "Plan estimate", "Reduction", "Patient share", "Adjustments"], services)}</div>` +
      note("Pricing only · No payment. Deductibles are included in the patient share.") +
      note(item.note)
    );
  }
  action("prc-review", (id) => {
    const item = get("estimate_pricing", id);
    paper(
      "Pricing response",
      `<article class="pde-print"><h2>Original pricing response · 835</h2><p>Request #${item.estimate_id} · ${esc(item.recorded_by?.name)} · ${esc(date(item.created_at))}</p>${evidence(item)}</article>`,
    );
  });
  action("prc-open", (id) => {
    const f = get("estimate_files", id),
      r = get("predeterminations", f.estimate_id),
      epoch = window.enamelSessionEpoch;
    const path = `predet/${r.id}/pricing`,
      request_id = requestId();
    let version = 0,
      reviewed = null;
    dialog(
      "Import pricing response",
      note(
        `${r.name} · ${r.carrier} · Request #${r.id} · ${money(r.total_cents)}. Choose a single fictional, pricing-only 835. The original file and bank fields will be discarded.`,
      ) +
        `<label class="wide">Pricing file<input type="file" id="prc-input" accept=".835,.edi,.txt"></label>` +
        field(
          "content",
          "Or paste pricing transaction",
          "textarea",
          "",
          "rows=4 maxlength=1000000",
        ) +
        field(
          "received_on",
          "Received on",
          "date",
          localDate(),
          `required min="${r.sent_on}" max="${localDate()}"`,
        ) +
        field("reference", "Benefit reference if missing from file", "text", "", "maxlength=80") +
        field("effective", "Valid from", "date", "", "required") +
        field("expires", "Valid through", "date", "", "required") +
        field("note", "Review note", "textarea", "", "required maxlength=800 rows=2") +
        `<div class="wide"><button type="button" class="secondary" id="prc-preview">Preview pricing</button></div><div class="wide" aria-live="polite" id="prc-result"></div>`,
      async (d) => {
        if (!reviewed || !d.confirm)
          throw Error("Preview the current pricing and confirm the amounts.");
        await api(path, { ...reviewed, request_id, confirm: true });
        window.enamelEstimateFiles.focusAfterSave(r.id);
      },
      "Record pricing estimate",
      true,
    );
    const output = $("#prc-result"),
      button = $("#prc-preview"),
      file = $("#prc-input"),
      form = $("#form");
    const reset = () => {
      reviewed = null;
      version++;
      output.replaceChildren();
      $("#form-error").textContent = "";
    };
    const invalidate = (e) => {
      if (!output.contains(e.target)) reset();
    };
    form.addEventListener("input", invalidate);
    $("#dialog").addEventListener(
      "close",
      () => {
        form.removeEventListener("input", invalidate);
        reviewed = null;
        version++;
        file.value = "";
        if (output.isConnected) form.elements.content.value = "";
      },
      { once: true },
    );
    button.addEventListener("click", async () => {
      reset();
      if (!form.reportValidity()) return;
      const stamp = version,
        active = () =>
          version === stamp &&
          epoch === window.enamelSessionEpoch &&
          output.isConnected &&
          $("#dialog").open;
      button.disabled = true;
      try {
        const inputs = Object.fromEntries(new FormData(form)),
          chosen = file.files[0];
        if (!!chosen === !!inputs.content?.trim())
          throw Error("Choose a file or paste one transaction.");
        if (chosen?.size > 1000000) throw Error("Choose a file of 1 MB or less.");
        const content = chosen ? await chosen.text() : inputs.content;
        if (!active()) return;
        const data = {
          ...inputs,
          content,
          file_id: f.id,
          patient_id: r.patient_id,
          revision: r.revision,
        };
        const { result, digest } = await api(path + "-preview", data);
        if (!active()) return;
        reviewed = { ...data, digest };
        output.innerHTML =
          evidence(result) +
          confirm("I reviewed the matched services, benefits and patient share.");
        const labels = Array.from(output.querySelectorAll("thead th"), (cell) => cell.textContent);
        output.querySelectorAll("td").forEach((cell) => {
          cell.dataset.label = labels[cell.cellIndex];
        });
        output.scrollIntoView({ block: "nearest" });
      } catch (e) {
        if (active()) $("#form-error").textContent = e.message;
      } finally {
        button.disabled = false;
      }
    });
  });
})();
