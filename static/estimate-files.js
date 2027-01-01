"use strict";
(() => {
  const {
    action,
    role,
    records: rows,
    byId: get,
    button: b,
    actions,
    notice,
    dialog,
    confirm,
    requestId,
    note,
    paper,
    events,
    download,
  } = workspace;
  const edit = () => role("admin", "billing");
  const files = (r) =>
    rows("estimate_files").filter((f) => f.estimate_id === r.id && f.patient_id === r.patient_id);
  const held = (r) => files(r).some((f) => f.status === "prepared");
  const path = (id) => `exchange/estimates/${id}`;
  const source = (id) => `exchange/estimate-files/${id}`;
  const control = (f) => String(f.control).padStart(9, "0");
  const summary = (f) => window.enamelFileReview.fileSummary(f);
  const file = (id) => get("estimate_files", id);
  let focus = null;
  window.addEventListener("enamel-logout", () => {
    focus = null;
  });
  function focused(r) {
    if (focus !== r.id) return false;
    focus = null;
    return true;
  }
  function draw(r) {
    const previous = files(r).reverse();
    if (!previous.length && (!edit() || r.status !== "draft")) return "";
    const detail = rows("estimate_file_details").findLast((d) => d.estimate_id === r.id);
    const profile = rows("exchange_profiles").findLast((p) => p.plan_id === r.plan_id);
    const useProfile = profile?.carrier === r.carrier && profile?.plan_name === r.plan_name;
    let tools = "";
    if (r.status === "draft" && edit() && !held(r)) {
      tools =
        notice(
          "Prepare a test 837D for primary dental coverage. A benefit request carries no date of service. No payment claim will be created.",
        ) +
        (useProfile
          ? actions(
              b("Estimate file details", `pef-details:${r.id}`),
              detail ? b("Preview estimate file", `pef-preview:${r.id}`, "") : "",
            )
          : role("admin")
            ? actions(b("Set up test profile", `ex-profile:${r.plan_id}`))
            : notice("An administrator can set up this payer in Claim files."));
    }
    return `<div class="pde-files"><h4>Benefit files · Test only</h4>${tools}${previous
      .map(
        (f) => `<div class="pde-file">
  <div><strong>837D · ${control(f)}</strong> ${badge(f.status)} <small>${esc(date(f.created_at))} · ${esc(f.profile.values.receiver_name)}</small></div>
  ${actions(
    window.enamelPricing.buttons(f, r),
    b("Inspect estimate file", `pef-view:${f.id}`),
    b("Download estimate 837D", `pef-download:${f.id}`),
    f.status === "prepared" && edit()
      ? b("Record file handoff", `pef-status:${f.id}:recorded`, "")
      : "",
    f.status === "prepared" && edit()
      ? b("Retire estimate file", `pef-status:${f.id}:retired`)
      : "",
  )}</div>`,
      )
      .join("")}</div>`;
  }
  window.enamelEstimateFiles = Object.freeze({
    draw,
    held,
    focused,
    focusAfterSave: (id) => {
      focus = id;
    },
  });
  function active(id) {
    const node = document.querySelector(`.pde-entry[data-request="${Number(id)}"]`),
      epoch = window.enamelSessionEpoch;
    return () =>
      node?.isConnected && node.open && epoch === window.enamelSessionEpoch && !$("#dialog").open;
  }
  const select = (r) => ({
    patient_id: r.patient_id,
    source_digest: r.source_digest,
    last_id: r.last_id,
    profile_id: r.profile_id,
  });
  action("pef-details", async (id) => {
    const current = active(id);
    const r = await api(path(id), undefined, "GET");
    if (!current()) return;
    window.enamelFileReview.openDetails(r, async (values, confirmed) => {
      await api(path(id) + "/details", { ...select(r), confirm: confirmed, values });
      focus = r.estimate_id;
    });
  });
  action("pef-preview", async (id) => {
    const current = active(id);
    const r = await api(path(id), undefined, "GET");
    if (!current()) return;
    if (!r.valid)
      throw Error("Estimate or payer information changed. Review the file details again.");
    const selection = select(r);
    const { batch, data, digest } = await api(path(id) + "/preview", selection);
    if (!current()) return;
    const request_id = requestId();
    dialog(
      "Preview benefit request",
      `<div class="wide ex-snapshot">${summary(batch)}<details><summary>Inspect test interchange</summary><pre>${esc(data)}</pre></details></div>` +
        note(
          "Saving holds the draft until you retire the file or record an outside handoff. The test file has no completed-service date. Documents stay separate.",
        ) +
        confirm("I verified this test estimate and its planned services."),
      async (d) => {
        await api(path(id) + "/prepare", {
          selection,
          digest,
          request_id,
          date: batch.date,
          time: batch.time,
          confirm: !!d.confirm,
        });
        focus = r.estimate_id;
      },
      "Prepare estimate file",
      true,
    );
  });
  async function read(id, use) {
    const f = file(id),
      current = active(f.estimate_id);
    const result = await api(source(id), undefined, "GET");
    if (current()) await use(f, result.data);
  }
  action("pef-view", (id) =>
    read(id, (f, data) =>
      paper(
        "Test benefit request",
        `<article class="ex-snapshot"><h2>837D · Predetermination</h2><p>Test only · No payment request · ${esc(f.status)}</p>${summary(f)}${events(f)}<pre>${esc(data)}</pre></article>`,
        b("Estimate manifest", `pef-manifest:${id}`),
      ),
    ),
  );
  action("pef-download", (id) =>
    read(id, (f, data) => download(`test-estimate-837d-${f.control}`, data, "edi")),
  );
  action("pef-manifest", (id) => {
    const f = file(id);
    return download(`test-estimate-${f.control}-manifest`, {
      control: f.control,
      type: "Test dental predetermination",
      date: f.date,
      time: f.time,
      status: f.status,
      digest: f.digest,
      items: f.items,
      events: f.events,
      profile: f.profile,
    });
  });
  action("pef-status", (id, target) => {
    const f = file(id),
      retire = target === "retired";
    dialog(
      retire ? "Retire estimate file" : "Record estimate file handoff",
      `<div class="wide ex-snapshot">${summary(f)}</div>` +
        note(
          retire
            ? "Keep the historical test file and release this draft for review."
            : "Record today's simulated handoff. No data is transmitted. The request will move to Sent.",
        ) +
        field(
          "note",
          retire ? "Retirement reason" : "Handoff reference",
          "text",
          "",
          "required maxlength=80",
        ) +
        (retire
          ? ""
          : field(
              "follow_up",
              "Follow-up date",
              "date",
              dayOffset(localDate(), 7),
              `required min="${localDate()}"`,
            )) +
        confirm(retire ? "I verified the file to retire." : "I checked the recorded handoff."),
      async (d) => {
        await api(source(id) + "/status", {
          patient_id: f.patient_id,
          revision: f.revision,
          confirm: !!d.confirm,
          target,
          note: d.note,
          ...(retire ? {} : { follow_up: d.follow_up }),
        });
        focus = f.estimate_id;
      },
      retire ? "Retire file" : "Save file handoff",
      true,
    );
  });
})();
