"use strict";
(() => {
  const {
    section,
    button: b,
    actions,
    notice,
    role,
    select,
    action,
    requestId,
    remote,
    summary,
    dialog,
    confirm,
    go,
  } = workspace;
  const available = () => role("admin", "receptionist");
  const mayReview = () =>
    available() && !state.my_permissions?.blocked?.some((r) => r.key === "patient");
  const path = "duplicates/",
    title = "Duplicate review";
  const status = {
    filed: "Archived duplicate",
    open: "Needs review",
    changed: "Profile changed",
    different: "Different people",
    same: "Same person",
    later: "Check later",
    reopen: "Reopened",
  };
  const evidence = {
    name: "Same name",
    birthdate: "Same birthdate",
    different_birthdate: "Birthdates differ",
    shared_email: "Shared email",
    shared_phone: "Shared phone",
    family: "Same family",
  };
  const reasons = (list) =>
    list
      .map(
        (k) =>
          `<span class="du-tag${k === "different_birthdate" ? " du-alert" : ""}">${esc(evidence[k])}</span>`,
      )
      .join(" ") || "No shared identifiers";
  const initial = () => ({
    filter: "pending",
    q: "",
    evidence: "all",
    patient_id: null,
    offset: 0,
  });
  let settings = initial(),
    pair,
    review;
  const chart = (p) => `#${p.id} · ${p.name}`;
  const demog = (p) =>
    `<strong>${esc(chart(p))}</strong><small>${esc(p.dob || "Birthdate missing")} · ${esc(p.status)}</small>`;
  const who = (p) => `${chart(p)} · ${p.dob || "No birthdate"}`;
  const detail = (p, other) => {
    const field = (label, value, compared) =>
      `<div class="${value !== compared ? "du-diff" : ""}"><dt>${esc(label)}</dt><dd>${esc(value || "—")}</dd></div>`;
    const data = ([key, label]) => field(label, p[key], other[key]);
    const address = (x) =>
      [x.address, x.address2, x.city, x.region, x.postal_code].filter(Boolean).join(", ");
    const guarantor = (x) => (x.guarantor_id ? `Chart #${x.guarantor_id}` : "Self");
    return panel(
      esc(chart(p)),
      `<dl class="du-data">${[
        ["status", "Status"],
        ["dob", "Date of birth"],
        ["first_name", "Given name"],
        ["last_name", "Surname"],
        ["preferred_name", "Preferred name"],
        ["phone", "Phone"],
        ["mobile_phone", "Mobile"],
        ["home_phone", "Home"],
        ["work_phone", "Work"],
        ["email", "Email"],
      ]
        .map(data)
        .join(
          "",
        )}${field("Address", address(p), address(other))}${field("Guarantor", guarantor(p), guarantor(other))}${data(["primary_provider", "Provider"])}</dl>`,
      b("Open chart", "du-overview:" + p.id),
    );
  };
  function draw() {
    review = null;
    if (pair)
      return (
        toolbar(
          "Compare charts",
          "Differences are highlighted. Verify identity separately before recording a decision.",
          actions(b("Back to queue", "du-back")),
        ) + remote(path + "compare", comparison, pair)
      );
    return (
      toolbar(
        title,
        "Review possible matches after registration and imports. A shared phone or email can belong to a family.",
        actions(b("Selected chart", "du-focus"), b("Choose two charts", "du-choose", "")),
      ) + `<div id="du-queue">${filters()}<div id="du-results">${board()}</div></div>`
    );
  }
  const board = () => remote(path + "board", rows, settings);
  function filters() {
    return `<form id="du-filters" class="rcm-filters">
    ${field("q", "Search either chart", "search", settings.q, 'maxlength="300" placeholder="Name, #chart, phone, email or birthdate"')}
    ${select(
      "filter",
      "Review status",
      [
        ["pending", "Needs review or due"],
        ["changed", "Changed profiles"],
        ["due", "Due now"],
        ["later", "Check later"],
        ["same", "Same person"],
        ["different", "Different people"],
        ["filed", "Archived duplicates"],
        ["all", "All pairs"],
      ],
      settings.filter,
    )}
    ${select(
      "evidence",
      "Possible match",
      [
        ["all", "All evidence"],
        ["exact", "Name and birthdate"],
        ["name", "Same name"],
        ["contact", "Contact only"],
        ["conflict", "Birthdates differ"],
      ],
      settings.evidence,
    )}
    <button>Apply filters</button>${b("Reset", "du-reset")}</form>
    ${settings.patient_id ? notice("Showing pairs for chart #" + settings.patient_id + " only. Reset to search the whole practice.") : ""}`;
  }
  function rows(d) {
    const counts = d.counts;
    const page = actions(
      d.offset ? b("Previous pairs", `du-page:${Math.max(0, d.offset - d.page_size)}`) : "",
      d.offset + d.page_size < d.total ? b("Next pairs", `du-page:${d.offset + d.page_size}`) : "",
    );
    const show = (r) =>
      row([
        demog(r.left),
        demog(r.right),
        `<div class="du-links">${reasons(r.reasons)}</div>`,
        `<b>${esc(status[r.status])}</b>${r.status === "later" ? `<small>${r.overdue ? "Due · " : ""}${esc(r.due)}</small>` : ""}`,
        b("Compare", `du-pair:${r.left.id}:${r.right.id}`),
      ]);
    const total = d.total
      ? `${Math.min(d.total, d.offset + 1)}–${Math.min(d.total, d.offset + d.page_size)} of ${d.total}`
      : "0";
    return `<div class="du-wrap">${summary([
      ["To review", counts.pending || 0, "Including due items"],
      ["Due now", counts.due || 0, "Scheduled checks"],
      ["Same person", counts.same || 0, "Identity confirmed"],
      ["Different people", counts.different || 0, "Reviewed separately"],
    ])}
   ${d.truncated ? notice("This is a partial list. Too many shared details matched. Choose one chart or narrow the search.") : ""}
   ${panel(`Chart pairs · ${total}`, d.items.length ? table(["First chart", "Second chart", "Evidence", "Decision", "Review"], d.items.map(show)) : notice("No pairs on this page. Adjust the filters or choose two charts to compare."), page)}
   <p class="muted">The totals use this search and evidence filter across review statuses. Name variants, complete phone numbers and email addresses are matched. A birthdate alone never creates a pair.</p></div>`;
  }
  function comparison(c) {
    review = c;
    const history = c.history
      .toReversed()
      .map((h) =>
        row([
          esc(h.created_at.slice(0, 10)),
          esc(h.author),
          `<strong>${esc(status[h.action])}</strong>${h.keep_id ? ` · keep #${h.keep_id}` : ""}${h.due ? ` · ${esc(h.due)}` : ""}`,
          esc(h.reason),
        ]),
      );
    return `<div id="du-comparison"><div class="du-banner"><strong>${esc(status[c.status])}</strong><div class="du-links">${reasons(c.reasons)}</div>
    ${c.status === "filed" ? "" : mayReview() ? b("Record decision", "du-record", "") : notice("Patient updates are restricted.")}</div>
    ${c.status === "changed" ? notice("The profiles or chart link changed since the previous decision. Review the current information.") : ""}
    ${window.enamelConsolidation?.control(c) || ""}
    <div class="du-cards">${detail(c.left, c.right)}${detail(c.right, c.left)}</div>
    ${panel("Review history", history.length ? table(["Date", "Reviewed by", "Decision", "Verification note"], history) : notice("No decisions recorded for this pair."))}</div>`;
  }
  function choose(x, y) {
    const [left, right] = [+x, +y].sort((a, b) => a - b);
    if (!left || left === right) throw Error("Select two different charts.");
    pair = { left, right };
    go("Patients", title);
  }
  action("du-focus", () => {
    settings = { ...initial(), patient_id: patientId, filter: "all" };
    render();
  });
  action("du-choose", () => {
    const options = [["", "Select chart"], ...state.patients.map((p) => [p.id, who(p)])];
    dialog(
      "Choose two charts",
      select("left", "First patient", options, patientId, "required") +
        select("right", "Second patient", options, "", "required"),
      (d) => {
        choose(d.left, d.right);
        return { skipReload: true };
      },
      "Compare charts",
    );
  });
  action("du-pair", choose);
  action("du-back", () => {
    pair = null;
    render();
  });
  action("du-overview", (id) => {
    pair = null;
    go("Patients", "Overview", +id);
  });
  action("du-page", (index) => {
    settings.offset = +index;
    $("#du-results").innerHTML = board();
  });
  action("du-reset", () => {
    settings = initial();
    render();
  });
  document.addEventListener("submit", (e) => {
    if (e.target.id !== "du-filters") return;
    e.preventDefault();
    settings = { ...settings, ...Object.fromEntries(new FormData(e.target)), offset: 0 };
    $("#du-results").innerHTML = board();
  });
  action("du-record", () => {
    const c = review;
    if (!c || !mayReview() || !$("#du-comparison")) return;
    const valid = c.left.dob && c.left.dob === c.right.dob;
    const choices = [
      ["", "Choose a decision"],
      ["different", "Different people"],
      ["later", "Check later"],
    ];
    if (valid) choices.push(["same", "Same person"]);
    if (c.history.length && c.history.at(-1).action !== "reopen")
      choices.push(["reopen", "Reopen for review"]);
    const request = requestId();
    dialog(
      "Review identity",
      `<div class="wide du-context">${demog(c.left)}${demog(c.right)}</div>` +
        `<div class="wide">${notice(valid ? "A same-person decision identifies the preferred chart for a separate review. No chart data will move." : "Verify and correct missing or conflicting birthdates before marking the same person.")}</div>` +
        select("outcome", "Decision", choices, "", "required") +
        `<div id="du-dependent"></div>` +
        field(
          "reason",
          "Verification note",
          "textarea",
          "",
          'required maxlength="500" placeholder="Describe how you verified the decision. Omit clinical details."',
        ) +
        confirm("I reviewed both charts. This records the decision only."),
      async (d) => {
        await api(path + "review", {
          left: c.left.id,
          right: c.right.id,
          digest: c.digest,
          action: d.outcome,
          keep_id: d.outcome === "same" ? +d.preferred : null,
          due: d.due || "",
          reason: d.reason,
          confirm: true,
          request_id: request,
        });
      },
      "Save decision",
    );
    $("#fields [name=outcome]").addEventListener("change", (e) => {
      const key = e.target.value;
      $("#du-dependent").innerHTML =
        key === "same"
          ? select(
              "preferred",
              "Preferred chart",
              [["", "Choose the chart to keep"], ...[c.left, c.right].map((p) => [p.id, chart(p)])],
              "",
              "required",
            )
          : key === "later"
            ? field("due", "Review on", "date", localDate(), `required min="${localDate()}"`)
            : "";
    });
  });
  window.enamelDuplicates = {
    choose,
    open: (c) => {
      settings = { ...initial(), patient_id: c.id, filter: "all" };
      pair = null;
      go("Patients", title, c.id);
    },
  };
  window.addEventListener("enamel-logout", () => {
    settings = initial();
    pair = null;
    review = null;
  });
  section("Patients", "Directory", title, draw, available);
})();
