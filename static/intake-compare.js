"use strict";
(() => {
  const { byId: get, action, notice, paper } = workspace;
  const changes = {
    same: "Unchanged",
    shown: "Now shown",
    hidden: "Now hidden",
    changed: "Changed",
    cleared: "Cleared",
    added: "Answered",
  };
  const reasons = {
    first: "This is the first signed intake for this template.",
    correction_pending: "A correction to the earlier intake is still in progress.",
    identity_changed:
      "Patient details changed between submissions. Review the original forms separately.",
    template_changed:
      "The questions or template version changed. Review the original forms separately.",
  };
  function answer(a) {
    const localized = window.enamelTranslations.response(a.wording);
    if (a.state !== "answered")
      return `<em>${a.state === "hidden" ? "Not shown" : "Left blank"}</em>${localized}`;
    return `<span>${esc(a.value === true ? "Yes" : a.value === false ? "No" : a.value)}</span>${localized}`;
  }
  const changed = (doc) => doc.rows.filter((x) => x.change !== "same").length;
  const caution = (doc) =>
    doc.newer
      ? notice(
          `There ${doc.newer === 1 ? "is a newer signed intake" : "are " + doc.newer + " newer signed intakes"} for this template. Check the dates and updates before using this form.`,
        )
      : "";

  const signedAt = (instant) =>
    new Date(instant).toLocaleString([], {
      day: "numeric",
      month: "short",
      year: "numeric",
      hour: "numeric",
      minute: "2-digit",
    });
  function source(s) {
    return `#${s.id} · ${esc(signedAt(s.signed_at))} · v${s.version}${s.corrects ? ` · Corrects #${s.corrects}` : ""}${window.enamelTranslations.context(s.translation)}`;
  }
  function compareRows(doc) {
    return doc.rows
      .map(
        (q) => `<section class="ic-question" data-change="${esc(q.change)}">
     <div><h4>${esc(q.label)}</h4><span class="ic-change">${esc(changes[q.change])}</span>${q.copied ? `<small>Started from prior answer</small>` : ""}</div>
     <div><small>Previous · #${doc.previous.id}</small>${answer(q.previous)}</div>
     <div><small>Selected · #${doc.current.id}</small>${answer(q.current)}</div>
    </section>`,
      )
      .join("");
  }
  let generation = 0;
  async function read(f) {
    const seq = ++generation;
    const epoch = window.enamelSessionEpoch,
      pid = patientId,
      anchor = $("#content .work-sections");
    const doc = await api(
      `patient-forms/${f.id}/comparison?patient_id=${f.patient_id}`,
      undefined,
      "GET",
    );
    if (
      seq !== generation ||
      epoch !== window.enamelSessionEpoch ||
      pid !== patientId ||
      tab !== "Forms" ||
      !anchor?.isConnected ||
      $("#dialog").open ||
      $("#work-paper").open
    )
      return;
    if (doc.current.id !== f.id || doc.patient_id !== f.patient_id)
      throw Error("Review the selected intake again.");
    return doc;
  }
  function intro(doc) {
    const before = doc.previous;
    return `<div class="ic-sources">${before ? `<div><b>Previous intake</b><p>${source(before)}</p></div>` : ""}<div><b>Selected intake</b><p>${source(doc.current)}</p></div></div>${caution(doc)}${doc.status === "comparable" ? "" : notice(reasons[doc.status])}`;
  }
  function routeIntro(doc) {
    if (doc.status !== "comparable")
      return `<div class="wide">${caution(doc)}${doc.status === "first" ? "" : notice(reasons[doc.status])}</div>`;
    return `<div class="wide">${caution(doc)}${notice(`Compared with intake #${doc.previous.id} signed ${signedAt(doc.previous.signed_at)}. Only linked questions appear below. The receiving team sees only the selected current answers.`)}</div>`;
  }
  function previous(doc, k) {
    const q = doc.rows.find((x) => x.key === k);
    return q
      ? `<div class="ic-before">${answer(q.previous)}<small>${esc(changes[q.change])}</small></div>`
      : "<em>Not shown</em>";
  }
  action("ic-show", async (id) => {
    const f = get("patient_forms", id),
      doc = await read(f);
    if (!doc) return;
    const count = changed(doc);
    paper(
      "Intake comparison",
      `<article class="ic-review"><h2>${esc(doc.patient)} · ${esc(doc.current.title)}</h2>${intro(doc)}
      ${doc.status === "comparable" ? `<div class="ic-filters"><b>${count} of ${doc.rows.length} questions changed</b>${count && count !== doc.rows.length ? `<label><input type="checkbox" id="ic-changes"> Changes only</label>` : ""}<span class="ic-mode" aria-live="polite"></span></div>${compareRows(doc)}` : ""}</article>`,
      "",
      async () => {
        const fresh = await api(
          `patient-forms/${f.id}/comparison?patient_id=${f.patient_id}`,
          undefined,
          "GET",
        );
        if (fresh.digest !== doc.digest)
          throw Error("The signed history changed. Review the comparison again before printing.");
      },
    );
    const toggle = $("#ic-changes"),
      area = $("#work-paper .ic-review");
    if (toggle)
      toggle.addEventListener("change", () => {
        area.classList.toggle("ic-only", toggle.checked);
        area.querySelector(".ic-mode").textContent = toggle.checked
          ? "Showing changes only"
          : "Showing all questions";
      });
  });
  window.enamelIntakeCompare = { read, previous, routeIntro };
})();
