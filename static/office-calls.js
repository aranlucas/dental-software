"use strict";
(() => {
  const opener = $("#office-calls-open"),
    counter = $("#oc-count");
  const view = document.createElement("dialog");
  view.id = "office-calls";
  view.setAttribute("aria-label", "Room requests");
  document.body.append(view);
  const { role, select, requestId, check, button: b, action } = workspace;
  const path = "office-calls/";
  const eligible = () => role("admin", "clinician", "receptionist", "billing");
  const get = (name) => api(path + name, undefined, "GET");
  const node = (selector) => view.querySelector(selector);
  const who = {
    all: "Everyone",
    clinician: "Clinical team",
    billing: "Billing",
    receptionist: "Front desk",
    admin: "Administrators",
  };
  const colors = { teal: "Teal", blue: "Blue", gold: "Amber", plum: "Plum" };
  const labels = {
    waiting: "Waiting",
    claimed: "On the way",
    done: "Completed",
    cancelled: "Cancelled",
    expired: "Expired",
  };
  const modes = {
    all: "Open requests",
    mine: "For me",
    sent: "My requests",
    history: "Recent history",
  };
  let banner,
    epoch = 0,
    sequence = 0,
    timer,
    revision,
    active = [],
    busy = false,
    polling = false,
    display,
    station,
    destination,
    scope,
    editing,
    initialRoom,
    notifySound = false,
    audio;
  const key = (s) => [s.kind, s.label, s.site?.id].join("/");
  const location = (s) => [s.label, s.site?.name].filter(Boolean).join(" · ");
  const button = (name, event, cls = "secondary", extra = "") =>
    `<button type="button" data-call="${esc(event)}" class="${cls}" ${extra}>${esc(name)}</button>`;
  function quiet() {
    banner?.remove();
    banner = null;
  }
  function close() {
    sequence++;
    editing = null;
    initialRoom = null;
    display = null;
    if (view.open) view.close();
    view.replaceChildren();
  }
  function reset() {
    epoch++;
    clearInterval(timer);
    timer = null;
    revision = null;
    close();
    station = null;
    destination = "auto";
    scope = "all";
    active = [];
    opener.hidden = true;
    opener.title = "Room requests";
    opener.classList.remove("sc-pending");
    counter.hidden = true;
    counter.textContent = "";
    quiet();
    busy = polling = notifySound = false;
    audio?.close?.().catch(() => {});
    audio = null;
  }
  function tone() {
    if (!notifySound || !audio || audio.state !== "running") return;
    const time = audio.currentTime;
    const src = audio.createOscillator(),
      gain = audio.createGain();
    src.type = "sine";
    src.frequency.value = 660;
    gain.gain.setValueAtTime(0, time);
    gain.gain.linearRampToValueAtTime(0.055, time + 0.015);
    gain.gain.exponentialRampToValueAtTime(0.0001, time + 0.22);
    src.connect(gain);
    gain.connect(audio.destination);
    src.start(time);
    src.stop(time + 0.23);
  }
  function showCount(next) {
    const incoming = next.some((r) => !active.some((p) => p.id === r.id));
    active = next;
    counter.hidden = !active.length;
    counter.textContent = active.length > 99 ? "99+" : String(active.length);
    opener.classList.toggle("sc-pending", active.length > 0);
    if (incoming && active.length && !view.open) {
      tone();
      quiet();
      banner = document.createElement("button");
      banner.id = "oc-banner";
      banner.type = "button";
      banner.addEventListener("click", () => {
        scope = "mine";
        open();
      });
      document.body.append(banner);
    }
    if (banner)
      banner.textContent = `${active.length} room ${active.length === 1 ? "request" : "requests"} · View`;
    if (!active.length || view.open) quiet();
  }
  function status(text) {
    const box = node("#oc-status");
    if (box) box.textContent = text;
  }
  async function poll() {
    if (!eligible() || document.hidden || polling || busy) return;
    polling = true;
    const stamp = epoch,
      index = sequence;
    try {
      const s = await get("signal" + (revision === null ? "" : "?since=" + revision));
      if (stamp !== epoch || index !== sequence) return;
      const changed = s.revision !== revision;
      revision = s.revision;
      showCount((s.requests || active).filter((r) => r.expires > s.now));
      if (view.open && !editing && display) {
        if (
          changed ||
          display.active.some((r) => r.expires <= s.now) ||
          display.signal.revision !== revision
        )
          await reload();
        else {
          display.signal.now = s.now;
          for (const el of view.querySelectorAll("[data-elapsed]"))
            el.textContent = elapsed(+el.dataset.elapsed, s.now);
        }
      }
    } catch {
      if (stamp === epoch && index === sequence)
        status("Unable to refresh. Check your connection.");
    } finally {
      if (stamp === epoch) polling = false;
    }
  }
  const elapsed = (from, at) =>
    at - from >= 60 ? `${Math.floor((at - from) / 60)} min` : "Less than a minute";
  const at = (time) =>
    new Date(time * 1000).toLocaleString(undefined, {
      month: "short",
      day: "numeric",
      hour: "numeric",
      minute: "2-digit",
    });
  function audience(item) {
    return item.recipient?.name || who[item.audience];
  }
  const staff = () => display.team.filter((t) => t.id !== window.enamelStaff.id);
  const person = () => staff().find((t) => destination === "to-" + t.id);
  const target = (p) => (destination === "auto" ? p.audience : destination);
  const here = () => display.stations.find((s) => key(s) === station);
  function callCard(r) {
    const control = (label, intent, style) =>
      button(label, `act:${r.id}:${r.revision}:${intent}`, style);
    const closed = ["done", "cancelled", "expired"].includes(r.status);
    return `<article class="oc-card oc-${esc(r.color)}">
   <div><strong>${esc(r.label)}</strong><small>${esc(location(r.station))} · ${esc(r.recorded_by.name)} → ${esc(audience(r))}</small></div>
   <div><strong>${esc(labels[r.status])}</strong><small>${r.helper ? esc(r.helper.name) + " · " : ""}${closed ? esc(at(r.sent)) : `<time data-elapsed="${r.sent}">${esc(elapsed(r.sent, display.signal.now))}</time>`}</small></div>
   <div class="actions">${r.can_claim ? control("On my way", "claim", "") : ""}${r.can_complete ? control("Complete", "complete", "") : ""}${r.can_release ? control("Release", "release") : ""}${r.can_cancel ? control("Cancel request", "cancel") : ""}</div>
   <details><summary>History · #${r.id}</summary><p>${esc(at(r.sent))} · ${esc(r.recorded_by.name)} sent request</p>
   ${r.events.map((e) => `<p>${esc(at(e.at))} · ${esc(e.recorded_by.name)} · ${esc(e.action === "release" ? "Released" : labels[e.status])}</p>`).join("")}
   <p>${r.status === "expired" ? "Expired" : "Automatic expiry"} · ${esc(at(r.expires))}</p></details></article>`;
  }
  function quick() {
    if (!display.can_send)
      return `<p class="muted">Your permission group allows responses only.</p>`;
    const options = [
      ["auto", "Button default"],
      ...Object.entries(who),
      ...staff().map((t) => ["to-" + t.id, t.name + " · " + t.role]),
    ];
    if (!options.some(([k]) => k === destination)) {
      destination = "unavailable";
      options.push(["unavailable", "Choose another recipient"]);
      status("That person is no longer available. Choose another recipient.");
    }
    return `<div class="oc-fields">
   ${select("station", "Request from", [["", "Choose a location"], ...display.stations.map((s) => [key(s), location(s)])], station)}
   ${select("audience", "Alert", options, destination)}</div>
   <p class="muted">Choose a button to send immediately. Visible to all working staff. Requests expire in one hour.</p>
   <div class="oc-presets">${
     display.presets
       .filter((p) => p.active)
       .map((p) => {
         const open = display.active.some(
           (r) => r.preset_key === p.key && key(r.station) === station,
         );
         const group = target(p);
         const to = person()?.name || who[group];
         const reachable =
           person() ||
           staff().some((t) => t.role === "admin" || t.role === group || group === "all");
         const unavailable = destination === "unavailable";
         return `<button type="button" class="oc-preset oc-${esc(p.color)}" data-call="send:${esc(p.key)}" ${!here() || open || unavailable ? "disabled" : ""}>
    <b>${esc(p.label)}</b><small>${open ? "Already open" : unavailable ? "Select recipient" : "To " + esc(to) + (reachable ? "" : " · No responders")}</small></button>`;
       })
       .join("") || "No active buttons."
   }</div>`;
  }
  function setup() {
    if (editing) {
      const p = editing;
      return `<form id="oc-config">
    <h3>${p.key ? "Edit button" : "New button"}</h3>
    <label>Button label<input name="label" required maxlength="36" value="${esc(p.label || "")}"></label>
    <div class="oc-fields">
    ${select("audience", "Default team", Object.entries(who), p.audience)}
    ${select("color", "Color", Object.entries(colors), p.color)}</div>
    ${check("active", "Button available", p.active === false ? "" : "checked")}
    ${check("confirm", "This label is suitable for the whole office and has no patient details.", "required")}
    <div class="actions"><button type="submit">Save button</button>${button("Discard", "stop-edit")}</div>
    </form>`;
    }
    return `<div class="oc-config-list">${button("New button", "edit", "")}
   ${display.presets
     .map(
       (p) => `<div class="oc-setting oc-${esc(p.color)}">
      <div><strong>${esc(p.label)}</strong><small>${esc(who[p.audience])} · ${p.active ? "Enabled" : "Hidden"}</small></div>
      ${button("Edit", "edit:" + p.key, "secondary", `aria-label="Edit ${esc(p.label)}"`)}
   </div>`,
     )
     .join("")}</div>`;
  }
  function draw() {
    const mine = display.active.filter(
      (r) => r.can_claim || r.helper?.id === window.enamelStaff.id,
    );
    const shown =
      scope === "history"
        ? display.history
        : scope === "mine"
          ? mine
          : scope === "sent"
            ? display.active.filter((r) => r.sender)
            : display.active;
    node("#oc-content").innerHTML = `<div class="oc-switch">
    ${Object.entries({ ...modes, ...(role("admin") ? { setup: "Buttons" } : {}) })
      .map(([k, label]) =>
        button(
          label,
          "mode:" + k,
          "secondary",
          `aria-pressed="${scope === k}" ${editing ? "disabled" : ""}`,
        ),
      )
      .join("")}</div>
   ${
     scope === "setup"
       ? setup()
       : `${scope === "all" || scope === "sent" ? quick() : ""}
   <h3>${esc(modes[scope])} · ${shown.length}</h3>
   ${scope === "history" ? '<p class="muted">Closed and expired items among the last 100 requests. The practice retains older records.</p>' : ""}
   ${shown.map(callCard).join("") || '<div class="oc-empty">No requests here.</div>'}`
   }`;
  }
  async function reload() {
    const index = ++sequence;
    const d = await get("board");
    if (index !== sequence || !view.open) return;
    display = d;
    revision = d.signal.revision;
    showCount(d.active.filter((r) => r.can_claim).map(({ id, expires }) => ({ id, expires })));
    if (initialRoom) {
      const room = d.stations.find((s) => s.kind === "room" && s.label === initialRoom);
      station = room ? key(room) : "";
      if (!room) status("The selected room is unavailable. Choose a location.");
      initialRoom = null;
    }
    if (!here()) station = "";
    if (destination === "unavailable")
      status("That person is no longer available. Choose another recipient.");
    draw();
  }
  async function open(room = null) {
    if (!eligible() || view.open) return;
    quiet();
    initialRoom = room;
    editing = null;
    if (room) scope = "all";
    view.innerHTML = `<div class="oc-head"><h2>Room requests</h2><div class="actions">
   ${button(notifySound ? "Tone on" : "Tone off", "tone")}${button("Refresh", "refresh", "secondary", 'aria-label="Refresh requests"')}
   ${button("×", "close", "icon", 'aria-label="Close room requests"')}</div></div>
   <p id="oc-status" role="status"></p><div id="oc-content">Loading…</div>`;
    view.showModal();
    const ticket = sequence + 1;
    try {
      await reload();
    } catch (error) {
      if (view.open && ticket === sequence) status(error.message);
    }
  }
  async function write(route, body, success) {
    if (busy) return;
    const stamp = epoch;
    busy = true;
    sequence++;
    const current = sequence;
    try {
      await api(path + route, body);
      if (current !== sequence || !view.open) return;
      status(success);
      editing = null;
      if (route === "request") scope = "all";
      await reload();
    } catch (error) {
      if (current === sequence && view.open) status(error.message);
    } finally {
      if (stamp === epoch) busy = false;
    }
  }
  async function perform(op, a, b, c) {
    if (op === "close") {
      close();
      return;
    }
    if (busy) return;
    status("");
    if (op === "refresh") {
      if (editing) {
        status("Save or discard these button changes first.");
        return;
      }
      await reload();
      return;
    }
    if (op === "tone") {
      if (!notifySound) {
        if (!window.AudioContext) throw Error("Audio is unavailable in this window.");
        audio ||= new AudioContext();
        await audio.resume();
        if (!view.open || !audio) return;
      }
      notifySound = !notifySound;
      node("[data-call=tone]").textContent = notifySound ? "Tone on" : "Tone off";
      tone();
      return;
    }
    if (!display) return;
    if (op === "mode") {
      scope = a;
      draw();
      return;
    }
    if (op === "send") {
      const p = display.presets.find((p) => p.key === a);
      const selected = person() || null;
      if (!here() || !p?.active || destination === "unavailable") return;
      await write(
        "request",
        {
          station: here(),
          preset_key: p.key,
          preset_id: p.id,
          recipient: selected,
          audience: selected ? null : target(p),
          request_id: requestId(),
          confirm: true,
        },
        `Sent · ${p.label} · ${location(here())}`,
      );
    }
    if (op === "act")
      await write(
        "respond",
        { id: +a, revision: +b, action: c },
        {
          claim: "The team can see that you are on the way.",
          release: "Available for another responder.",
          cancel: "Request cancelled.",
          complete: "Request completed.",
        }[c],
      );
    if (op === "edit" && role("admin")) {
      sequence++;
      editing = display.presets.find((p) => p.key === a) || { color: "teal", audience: "all" };
      draw();
      node("[name=label]")?.focus();
    }
    if (op === "stop-edit") {
      editing = null;
      await reload();
    }
  }
  view.addEventListener("submit", async (e) => {
    if (e.target.id !== "oc-config") return;
    e.preventDefault();
    if (!editing || !role("admin")) return;
    const d = Object.fromEntries(new FormData(e.target));
    await write(
      "preset",
      {
        key: editing.key || "",
        previous_id: editing.id ?? null,
        label: d.label,
        audience: d.audience,
        color: d.color,
        active: !!d.active,
        confirm: !!d.confirm,
        request_id: requestId(),
      },
      "Button saved.",
    );
  });
  view.addEventListener("change", (e) => {
    const t = e.target;
    if (!t.matches("[name=station],[name=audience]") || editing || busy) return;
    if (t.name === "station") station = t.value;
    else destination = t.value;
    draw();
    node(`[name="${t.name}"]`)?.focus({ preventScroll: true });
  });
  view.addEventListener("click", async (e) => {
    const k = e.target.closest("[data-call]")?.dataset.call;
    if (!k) return;
    const stamp = epoch;
    try {
      await perform(...k.split(":"));
    } catch (error) {
      if (stamp === epoch) status(error.message);
    }
  });
  view.addEventListener("cancel", (e) => {
    e.preventDefault();
    close();
  });
  opener.addEventListener("click", () => {
    scope = "all";
    open();
  });
  function begin() {
    reset();
    if (!eligible()) return;
    opener.hidden = false;
    poll();
    timer = setInterval(poll, 5000);
  }
  action("oc-visit-request", (id) => {
    const a = workspace.byId("appointments", id);
    if (a) open(a.operatory);
  });
  window.enamelCalls = {
    button: (a) =>
      eligible() &&
      a.start.slice(0, 10) === localDate() &&
      !["completed", "cancelled", "broken"].includes(a.status)
        ? b("Request help", `oc-visit-request:${a.id}`)
        : "",
  };
  window.addEventListener("enamel-session-start", begin);
  window.addEventListener("enamel-logout", reset);
  window.addEventListener("focus", poll);
  document.addEventListener("visibilitychange", poll);
  reset();
})();
