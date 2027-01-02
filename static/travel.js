"use strict";
(() => {
  const {
    action,
    actions,
    button: b,
    byId: get,
    records: rows,
    dialog,
    confirm,
    select,
    note,
    notice,
    paper,
    requestId,
    role,
  } = workspace;
  const admin = () => role("admin");
  const active = () => rows("office_sites").filter((v) => v.active);
  const pair = (a, b) => [Math.min(a, b), Math.max(a, b)].join("-");
  const identity = (r) => pair(r.first_id, r.second_id);
  const site = (id, prior) => get("office_sites", id)?.name || prior;
  const title = (r) => `${site(r.first_id, r.first)} ↔ ${site(r.second_id, r.second)}`;
  const rules = () => rows("office_travel_rules");
  const current = () =>
    [...new Map(rules().map((r) => [identity(r), r])).values()].sort((a, b) =>
      title(a).localeCompare(title(b)),
    );
  const applicable = (r) =>
    get("office_sites", r.first_id)?.active && get("office_sites", r.second_id)?.active;
  const duration = (n) => (n ? `${n} minutes` : "No gap");
  function summary() {
    const active = current().filter((r) => r.minutes && applicable(r));
    return active.length
      ? `<details class="travel-info"><summary>Provider travel times</summary>
    <p>The search includes these gaps between appointments at different offices. Times apply in both directions.</p>
    ${active.map((r) => `<p><b>${esc(title(r))}</b> · ${r.minutes} minutes</p>`).join("")}</details>`
      : "";
  }
  function travelPanel() {
    const list = current();
    if (active().length < 2 && !list.length) return "";
    const text =
      "Set the minimum time a provider needs between offices. A rule covers both directions and both provider roles. It applies to their occupied portions of visits and active holds.";
    const data = list.length
      ? table(
          ["Office pair", "Travel time", "Last updated", ""],
          list.map((r) =>
            row([
              `<strong>${esc(title(r))}</strong>${applicable(r) ? "" : "<small>Office closed</small>"}`,
              duration(r.minutes),
              `${esc(new Date(r.created_at).toLocaleString())}<small>${esc(r.recorded_by?.name)}</small>`,
              actions(
                admin() && applicable(r) ? b("Edit travel time", "travel-set:" + r.id) : "",
                b("Travel history", "travel-history:" + r.id),
              ),
            ]),
          ),
        )
      : "";
    return panel(
      "Provider travel times",
      `<div class="body">${notice(text)}</div>` + data,
      admin() && active().length >= 2 ? b("Set travel time", "travel-set") : "",
    );
  }
  action("travel-history", (id) => {
    const current = get("office_travel_rules", id);
    const records = rules()
      .filter((r) => identity(r) === identity(current))
      .reverse();
    paper(
      "Travel history",
      `<article><h2>${esc(title(current))}</h2>${records.map((r) => `<h3>${duration(r.previous_minutes)} → ${duration(r.minutes)}</h3><p>${esc(r.first)} ↔ ${esc(r.second)}</p><p>${esc(new Date(r.created_at).toLocaleString())} · ${esc(r.recorded_by?.name)}</p><p>${esc(r.reason)}</p>`).join("")}</article>`,
    );
  });
  const visit = (r) =>
    `<b>${esc(r.operatory)} · ${r.held ? "Held time" : "Visit #" + r.id}</b><small>${esc(r.start.replace("T", " "))} – ${esc(r.end.replace("T", " "))}</small>`;
  function renderReview(p) {
    const info = note(
      `${p.first.name} ↔ ${p.second.name} · ${duration(p.previous_minutes)} → ${duration(p.minutes)}`,
    );
    if (p.conflicts.total)
      return (
        info +
        `<div class="travel-warning" role="alert">${p.conflicts.total} ${p.conflicts.total === 1 ? "conflict" : "conflicts"} with scheduled or held visits. Move the affected times or reduce the travel interval. ${p.conflicts.total > 20 ? "Showing the first 20." : ""}</div>
    <div data-phone-rows>${table(
      ["First booking", "Second booking", "Required"],
      p.conflicts.matches.map((m) => row([visit(m.first), visit(m.second), duration(m.minutes)])),
    )}</div>`
      );
    return (
      info +
      notice("No existing bookings or live holds conflict with this interval.") +
      field("reason", "Reason for change", "textarea", "", "required maxlength=1000") +
      confirm("I reviewed both offices and the travel time in each direction.")
    );
  }
  action("travel-set", (id) => {
    if (!admin()) return;
    const prior = get("office_travel_rules", id),
      options = active().map((x) => [x.id, `${x.code} · ${x.name}`]);
    if (options.length < 2) throw Error("Add a second active office to set travel times.");
    const token = requestId(),
      epoch = window.enamelSessionEpoch;
    let preservedReason = "",
      review = null,
      tick = 0;
    const html =
      note(
        "Set the gap in five-minute increments for both directions. Zero removes an existing gap. Review conflicts before saving. No appointments are moved.",
      ) +
      select("primary", "First office", options, prior?.first_id || options[0][0], "required") +
      select("other", "Second office", options, prior?.second_id || options[1][0], "required") +
      field(
        "minutes",
        "Travel time (minutes)",
        "number",
        prior?.minutes || 15,
        "required min=0 max=360 step=5",
      ) +
      `<div class="travel-review-button"><button type="button" class="secondary" id="travel-review-button">Check conflicts</button></div><div class="wide" id="travel-review" aria-live="polite"></div>`;
    const input = () => ({
      first_id: Number(f.primary.value),
      second_id: Number(f.other.value),
      minutes: Number(f.minutes.value),
    });
    dialog(
      "Provider travel time",
      html,
      (d) => {
        if (!review || review.conflicts.total || JSON.stringify(input()) !== review.body)
          throw Error("Review the current interval before saving it.");
        return api("office/travel/save", {
          request_id: token,
          draft: input(),
          stamp: review.stamp,
          reason: d.reason,
          confirm: !!d.confirm,
        });
      },
      "Save travel time",
      true,
    );
    const f = $("#form").elements,
      box = $("#travel-review"),
      button = $("#travel-review-button"),
      submit = $("#form button[type=submit]");
    function clear() {
      review = null;
      tick++;
      if (f.reason) preservedReason = f.reason.value;
      $("#form-error").textContent = "";
      box.textContent = "";
      submit.disabled = true;
      button.disabled = false;
    }
    for (const el of [f.primary, f.other, f.minutes]) el.oninput = clear;
    clear();
    button.onclick = async () => {
      if (!f.minutes.reportValidity()) return;
      clear();
      button.disabled = true;
      const attempt = tick,
        draft = input();
      try {
        const view = await api("office/travel/review", draft);
        if (
          tick !== attempt ||
          epoch !== window.enamelSessionEpoch ||
          !box.isConnected ||
          !$("#dialog").open
        )
          return;
        review = { ...view, body: JSON.stringify(draft) };
        box.innerHTML = renderReview(view);
        if (f.reason) f.reason.value = preservedReason;
        submit.disabled = !!view.conflicts.total;
      } catch (err) {
        if (
          tick === attempt &&
          box.isConnected &&
          epoch === window.enamelSessionEpoch &&
          $("#dialog").open
        )
          box.innerHTML = notice(err.message);
      } finally {
        if (tick === attempt) button.disabled = false;
      }
    };
    $("#dialog").addEventListener(
      "close",
      () => {
        tick++;
        review = null;
        preservedReason = "";
        if (!$("#dialog").open) submit.disabled = false;
      },
      { once: true },
    );
  });
  window.enamelTravel = { panel: travelPanel, summary };
})();
