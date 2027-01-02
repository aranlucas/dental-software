"use strict";
(() => {
  const { find, timeline } = window.enamelSurgery;
  const { effective, editable, base, revision, timeField, nowButton, time, fmt, extensions } =
    timeline;
  const { dialog, select, button: b, action, check, note, confirm, facts } = workspace;
  const markers = {
    activity: "Activity",
    respiration: "Respiration",
    circulation: "Circulation",
    consciousness: "Consciousness",
    oxygenation: "Oxygenation",
  };
  const statuses = {
    observing: "Observing",
    review: "Further review",
    handoff: "Handoff",
    other: "Other",
  };
  const measures = [
    ["airway", "Airway and breathing", 1000],
    ["pain", "Pain", 500],
    ["nausea", "Nausea", 500],
    ["bleeding", "Bleeding", 500],
    ["hydration", "Hydration", 500],
    ["interventions", "Interventions", 1000],
    ["response", "Response", 1000],
    ["plan", "Next steps", 2000],
  ];
  const scores = (previous) => `<div class="surgery-score wide">
   ${check("scored", "Record modified Aldrete components", previous?.score ? "checked" : "")}
   <div id="surgery-scores">
   <p>Enter the observer’s recorded points. The total is arithmetic only. No decision about discharge is made here.</p>
   <div class="surgery-domains">${Object.entries(markers)
     .map(([key, label]) =>
       select(
         key,
         label,
         [["", "—"], "0", "1", "2"],
         previous?.score?.components[key] ?? "",
         "required",
       ),
     )
     .join("")}</div>
   <output id="surgery-total" aria-live="polite"></output>
   </div></div>`;
  function total(form) {
    const use = form.scored.checked;
    $("#surgery-scores").hidden = !use;
    const values = Object.keys(markers).map((key) => {
      const el = form.namedItem(key);
      el.disabled = !use;
      return el.value;
    });
    const n = values.filter(Boolean).length;
    $("#surgery-total").textContent =
      n === values.length
        ? `Recorded total · ${values.reduce((p, i) => p + Number(i), 0)} / 10`
        : `${n} of ${values.length} recorded`;
  }
  function edit(c, previous) {
    if (!c || !editable(c) || !c.timing?.recovery) return;
    const q = base(c, previous);
    const a = previous?.assessment || {};
    const sets = effective(c)
      .filter((r) => r.action === "observation" && r.at >= c.timing.recovery)
      .reverse();
    const measurements = sets.length
      ? `<div class="wide surgery-measurement">${select("measurement_id", "Recovery measurements", [["", "No linked measurements"], ...sets.map((r) => [r.id, `${time(c, r.at)} · #${r.id} · ${r.source}`])], previous?.measurement?.id ?? "")}<div id="recovery-reading"></div></div>`
      : "";
    dialog(
      previous ? "Correct recovery review" : "Record recovery review",
      note(`${current().name} · ${c.procedure} · Transfer ${fmt(c.timing.recovery)}`) +
        timeField(c, "at", "Assessment time", previous?.at) +
        field("provider", "Observer", "text", a.provider || "", "required maxlength=150") +
        select(
          "status",
          "Review status",
          [["", "Choose status"], ...Object.entries(statuses)],
          a.status || "",
          "required",
        ) +
        nowButton(c, "at") +
        measurements +
        field(
          "observation",
          "Recovery observations",
          "textarea",
          a.observation || "",
          "required maxlength=2000",
        ) +
        scores(previous) +
        measures
          .map(([k, label, max]) =>
            field(
              k,
              label,
              k === "plan" ? "textarea" : "text",
              a[k] || "",
              `maxlength=${max} ${k === "plan" ? "required" : ""}`,
            ),
          )
          .join("") +
        revision(previous) +
        confirm(
          "I reviewed the time, observations and any entered scores. Sign this recovery entry.",
        ),
      async (d) =>
        api("surgery/review", {
          ...q,
          action: "recovery_review",
          at: d.at,
          measurement_id: d.measurement_id ? Number(d.measurement_id) : null,
          assessment: {
            provider: d.provider,
            status: d.status,
            observation: d.observation,
            ...Object.fromEntries(measures.map(([k]) => [k, d[k]])),
          },
          components: d.scored
            ? Object.fromEntries(Object.keys(markers).map((k) => [k, Number(d[k])]))
            : null,
          reason: d.reason || "",
          confirm: !!d.confirm,
        }),
      previous ? "Sign correction" : "Sign review",
      true,
    );
    const form = $("#form").elements;
    const refresh = () => {
      total(form);
      form.response.required = !!form.interventions.value.trim();
      if (sets.length) {
        const m = sets.find((r) => r.id === Number(form.measurement_id.value));
        $("#recovery-reading").textContent = m ? `${fmt(m.at)} · ${m.measurements}` : "";
      }
    };
    $("#fields").addEventListener("change", refresh);
    $("#dialog").addEventListener(
      "close",
      () => $("#fields").removeEventListener("change", refresh),
      { once: true },
    );
    refresh();
  }
  function line(c, r) {
    const a = r.assessment;
    return `<p>${esc(a.provider)} · ${esc(statuses[a.status])}</p>
 <p class="surgery-narrative">${esc(a.observation)}</p>
 ${
   r.score
     ? `<p><b>Modified Aldrete · ${r.score.total} / 10</b><br>${Object.entries(markers)
         .map(([key, label]) => `${label} ${r.score.components[key]}`)
         .join(" · ")}</p>`
     : ""
 }
 ${r.measurement ? `<p>Readings #${r.measurement.id} · ${esc(time(c, r.measurement.at))} · ${esc(r.measurement.measurements)}</p>` : ""}${facts(Object.fromEntries(measures.map(([k, label]) => [label, a[k]])))}`;
  }
  function summary(c, list) {
    const reviews = list.filter((r) => r.action === "recovery_review");
    if (reviews.length < 2) return "";
    return `<section class="recovery-trend"><h4>Recovery reviews</h4>${table(
      ["Time", "Observer", "Review", "Recorded total"],
      reviews.map((r) =>
        row([
          esc(time(c, r.at)),
          esc(r.assessment.provider),
          esc(statuses[r.assessment.status]),
          r.score ? `${r.score.total} / 10` : "—",
        ]),
      ),
    )}</section>`;
  }
  action("surgery-review", (id, key) => {
    const c = find(id);
    if (!c) return;
    const old = key
      ? effective(c).find((r) => r.id === Number(key) && r.action === "recovery_review")
      : null;
    if (!key || old) edit(c, old);
  });
  extensions.recovery_review = {
    line,
    summary,
    tools: (c) => (c.stage === "recovery" ? b("Recovery review", `surgery-review:${c.id}`) : ""),
    button: (c, r) => b("Correct review", `surgery-review:${c.id}:${r.id}`),
  };
})();
