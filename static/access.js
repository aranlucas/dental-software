"use strict";
(() => {
  const {
    role,
    section,
    action,
    button: b,
    remote,
    actions,
    dialog,
    note,
    notice,
    confirm,
    go,
    summary,
  } = workspace;
  const warning = document.createElement("dialog");
  warning.id = "access-idle";
  warning.setAttribute("aria-labelledby", "access-idle-title");
  warning.setAttribute("aria-describedby", "access-idle-detail");
  warning.innerHTML = `<h2 id="access-idle-title">Your session is ending</h2><p id="access-idle-detail"></p><p id="access-error" role="alert"></p><div class="actions"><button type="button" class="secondary" id="access-leave">Sign out now</button><button type="button" id="access-stay">Stay signed in</button></div>`;
  document.body.append(warning);
  const stay = warning.querySelector("#access-stay"),
    error = warning.querySelector("#access-error");
  let timer = null,
    policy = null,
    records = null,
    pending = null;
  const updates = $("#work-update");
  const clearChanges = () => {
    if (updates) updates.hidden = true;
  };
  window.enamelWorkChanged = { reset: clearChanges };
  function stop() {
    clearChanges();
    clearInterval(timer);
    timer = null;
    policy = null;
    records = null;
    pending = null;
    if (warning.open) warning.close();
    error.textContent = "";
  }
  function apply(next, at) {
    policy.idle = next.idle_minutes * 60000;
    policy.serverUntil = at + next.remaining_seconds * 1000;
    policy.hardUntil = at + next.absolute_seconds * 1000;
  }
  function deadline() {
    return Math.min(policy.last + policy.idle, policy.serverUntil, policy.hardUntil);
  }
  function expire() {
    const message =
      Date.now() >= policy.hardUntil
        ? "Your eight-hour sign-in ended. Sign in again."
        : "Signed out after inactivity. Sign in again.";
    stop();
    void window.enamelLogout(message);
  }
  async function pulse(active = false) {
    if (!policy || pending) return;
    const requested = Date.now(),
      ticket = policy;
    policy.checked = requested;
    pending = ticket;
    if (active) ticket.dirty = false;
    try {
      const token = state.workspace_token;
      const next = await api("access/activity", { active, workspace_token: token });
      if (policy !== ticket) return;
      apply(next, requested);
      // A response about an old snapshot must not mark newly loaded data stale.
      if (updates && next.workspace_changed && token && token === state.workspace_token)
        updates.hidden = false;
      if (active && warning.open) {
        warning.close();
        error.textContent = "";
      }
    } catch {
      if (ticket === policy) {
        if (active) ticket.dirty = true;
        if (warning.open)
          error.textContent = "Unable to verify your session. Check the connection.";
      }
    } finally {
      if (pending === ticket) {
        pending = null;
        stay.disabled = false;
      }
    }
  }
  function tick() {
    if (!policy) return;
    const now = Date.now(),
      seconds = Math.ceil((deadline() - now) / 1000);
    if (seconds <= 0) {
      expire();
      return;
    }
    if (seconds <= 30) {
      const absolute = policy.hardUntil - now <= 30000;
      stay.hidden = absolute;
      stay.disabled = !!pending;
      warning.querySelector("p").textContent =
        `${absolute ? "Your eight-hour session ends" : "You will be signed out after inactivity"} in ${seconds} seconds. Unsaved edits will be lost.`;
      if (!warning.open) warning.showModal();
    }
    // A passive status check never renews an unattended session.
    if (!pending && now - policy.checked >= 20000) void pulse(policy.dirty && !warning.open);
  }
  function activity(event) {
    if (!policy || !event.isTrusted || warning.open) return;
    const now = Date.now();
    if (now >= deadline()) {
      event.preventDefault();
      event.stopImmediatePropagation();
      expire();
      return;
    }
    policy.last = now;
    policy.dirty = true;
    if (now - policy.checked >= 15000 || deadline() - now < 45000) void pulse(true);
  }
  for (const key of ["keydown", "pointerdown", "wheel", "input", "touchstart"])
    document.addEventListener(key, activity, { capture: true, passive: false });
  window.addEventListener("enamel-session-start", (event) => {
    stop();
    const now = Date.now();
    policy = { last: now, checked: now, dirty: false };
    apply(event.detail, now);
    timer = setInterval(tick, 1000);
  });
  window.addEventListener("enamel-logout", stop);
  function checkFocus() {
    if (!policy || document.hidden) return;
    tick();
    if (policy && !pending) void pulse(policy.dirty && !warning.open);
  }
  window.addEventListener("focus", checkFocus);
  document.addEventListener("visibilitychange", checkFocus);
  warning.addEventListener("cancel", (e) => e.preventDefault());
  stay.addEventListener("click", () => {
    if (!policy || pending) return;
    if (Date.now() >= deadline()) {
      expire();
      return;
    }
    policy.last = Date.now();
    stay.disabled = true;
    void pulse(true);
  });
  $("#access-leave").addEventListener("click", () => window.enamelLogout());

  function show(data) {
    records = data;
    const list = records.sessions,
      here = list.find((s) => s.current);
    if (!here) return notice("This session ended. Please sign in again.");
    const admin = role("admin"),
      mine = list.filter((s) => s.staff_id === here.staff_id && !s.current);
    const details = [
      ["This workstation", here.station || "Unnamed", "A name applies to this sign-in"],
      ["Idle timeout", data.minutes + " min", "Warns 30 seconds before sign-out"],
      ["Session ends", date(here.expires_at), "Eight hours after sign-in"],
      [
        "Active sessions",
        admin ? list.length : 1 + mine.length,
        admin ? "Across all staff" : "For your account",
      ],
    ];
    const rowHTML = (s) => `<li>
 <div><strong>${esc(s.name)}</strong> <small>${esc(s.role.replace("_", " "))}</small></div>
 <div><strong>${esc(s.station || "Unnamed")}</strong><small>${s.current ? "This session" : "Session " + esc(s.session_id.slice(0, 6))}</small></div>
 <div>${esc(date(s.issued_at))}<small>Signed in</small></div>
 <div>${esc(date(s.last_active))}<small>Last activity</small></div>
 <div>${esc(date(s.idle_at))}<small>Ends if idle</small></div>
 ${s.current ? b("Name station", "access-label") : b("End session", `access-end:${s.session_id}`)}</li>`;
    return `<div id="access-page">${toolbar("Sign-in & sessions", `Signed in as ${esc(window.enamelStaff.username)}. Session names help identify shared workstations.`, actions(b("Refresh sessions", "refresh"), b("Change password", "access-password", "")))}
 ${summary(details)}
 ${window.enamelFactor.panel(data.factor)}
 ${window.enamelPermissions?.mine() || ""}
 ${panel(admin ? "Staff sessions" : "My sessions", `<ul class="access-list">${[here, ...list.filter((s) => !s.current)].map(rowHTML).join("")}</ul>`, actions(mine.length ? b("Sign out my other sessions", "access-end:mine") : "", admin ? b("Idle sign-out", "access-limit") : ""))}
 ${notice("Closing a tab leaves its session listed until it expires. Use Sign out before handing a workstation to someone else. Ending a session can discard unsaved work.")}</div>`;
  }
  section("Manage", "Practice setup", "Sign-in & sessions", () => remote("access/sessions", show));
  action("access-profile", () => go("Manage", "Sign-in & sessions"));
  action("access-label", () => {
    const mine = records.sessions.find((s) => s.current);
    dialog(
      "Name this workstation",
      field(
        "station",
        "Workstation name",
        "text",
        mine.station,
        'maxlength="64" required placeholder="Front desk 1"',
      ) + note("Visible to you and administrators until you sign out. Omit patient information."),
      (d) => api("access/label", d),
      "Save name",
    );
  });
  action("access-limit", () => {
    const { minutes, revision } = records;
    dialog(
      "Automatic sign-out",
      field("minutes", "Minutes without activity", "number", minutes, "required min=2 max=240") +
        note(
          "Applies immediately to all staff. Sessions that already exceed a shorter limit end as soon as it is saved. The eight-hour maximum stays in effect.",
        ) +
        confirm("I reviewed the effect on staff and unsaved work."),
      async (d) => {
        await api("access/policy", { minutes: +d.minutes, revision, confirm: true });
        await pulse(false);
      },
      "Save limit",
    );
  });
  action("access-end", (key) => {
    const list = records.sessions
      .filter(
        (s) =>
          !s.current &&
          (key === "mine" ? s.staff_id === window.enamelStaff.id : s.session_id === key),
      )
      .slice(0, 200);
    if (!list.length) throw Error("Refresh sessions and choose an active sign-in.");
    dialog(
      "End sessions",
      note(
        "Access ends immediately on the server. Open workspaces check for changes about every 20 seconds while connected.",
      ) +
        `<div class="wide access-end">${list.map((s) => `<p><strong>${esc(s.name)}</strong> · ${esc(s.station || "Unnamed")} · ${esc(date(s.issued_at))}</p>`).join("")}</div>` +
        confirm(
          `End ${list.length} other session${list.length === 1 ? "" : "s"}. Unsaved work may be lost.`,
        ),
      () => api("access/sign-out", { session_ids: list.map((s) => s.session_id), confirm: true }),
      "Confirm sign-out",
    );
  });
  action("access-password", () => {
    const epoch = window.enamelSessionEpoch;
    dialog(
      "Change my password",
      note(
        "Use at least 12 characters. Changing your password ends all sessions for this account, including this one.",
      ) +
        field(
          "current_password",
          "Current password",
          "password",
          "",
          "autocomplete=current-password required",
        ) +
        field(
          "password",
          "New password",
          "password",
          "",
          "autocomplete=new-password minlength=12 required",
        ) +
        field(
          "repeat",
          "Repeat new password",
          "password",
          "",
          "autocomplete=new-password minlength=12 required",
        ) +
        window.enamelFactor.proofField(records.factor) +
        confirm("Sign out on all workstations and require the new password."),
      async (d) => {
        if (d.repeat !== d.password) throw Error("The new passwords do not match.");
        await api("access/password", {
          current_password: d.current_password,
          password: d.password,
          factor_code: d.factor_code,
        });
        if (epoch === window.enamelSessionEpoch)
          window.dispatchEvent(new Event("enamel-password-changed"));
        return { skipReload: true };
      },
      "Change and sign out",
    );
  });
  $("#dialog").addEventListener("close", () => {
    for (const input of document.querySelectorAll("#dialog input[type=password]")) input.value = "";
  });
})();
