"use strict";
(() => {
  function open({ container, staff, room, pass = "", request, closed, valid = () => true }) {
    const area = document.createElement("div");
    area.className = "vv-live";
    area.innerHTML = `<div class="vv-title"><div><span class="vv-overline">ENAMEL  /  VIRTUAL VISIT</span><h2></h2><p></p></div>
        <button type="button" class="vv-leave">${staff ? "End visit" : "Leave visit"}</button></div>
        <div class="vv-private"><span class="vv-status" role="status"></span><span class="vv-expires"></span></div>
        <div class="vv-body">
         <section class="vv-stage">
          <div class="vv-splash">
           <div class="vv-icon" aria-hidden="true"><svg viewBox="0 0 48 48" fill="none" stroke="currentColor" stroke-width="2.8"><rect x="4" y="11" width="26" height="26" rx="6"/><path d="M30 20 43 13V35L30 28Z"/></svg></div>
           <h3></h3><p></p>
          </div>
          <div class="vv-tools"></div>
         </section>
         <div class="vv-side">
          <div class="vv-invite" hidden><h3>One-time visit pass</h3><p>In a separate browser window, open the patient screen on this device. Use only fictional details.</p>
          <code></code><div class="vv-buttons"><button type="button" class="vv-copy">Copy pass</button><a href="/virtual.html" target="_blank" rel="noopener noreferrer">Patient screen</a></div></div>
          <div class="vv-admission" hidden><h3>Confirm visitor</h3><p></p>
             <label><input type="checkbox"/> I checked the visitor’s identity and appointment.</label>
             <button class="vv-admit" type="button" disabled>Admit visitor</button></div>
          <section class="vv-conversation" hidden><h3>Visit chat</h3><p>Temporary messages disappear when this room closes. Keep clinical notes in the chart.</p>
            <div role="log" aria-label="Visit messages" aria-live="polite" class="vv-log"></div>
            <form class="vv-compose"><label>Message<input required maxlength="1200" autocomplete="off" placeholder="Write a message"></label><button>Send</button></form>
          </section>
          <div class="vv-error" role="alert"></div>
         </div>
        </div><div class="vv-foot">Fictional data only · Local visit · No recording</div>`;
    container.replaceChildren(area);
    const get = (s) => area.querySelector(s);
    let timer = 0,
      watch = 0,
      ended = false,
      revision = -1,
      phase = "",
      busy = false,
      last = 0,
      lastPoll = Date.now(),
      media = null,
      chart = null,
      figures = null;
    const name = staff ? staff.patient : room.host_name;
    get(".vv-title h2").textContent = name;
    get(".vv-title p").textContent = [room.provider, room.start?.slice(0, 16).replace("T", " ")]
      .filter(Boolean)
      .join(" · ");
    const error = (text) => (get(".vv-error").textContent = text);
    const current = () => !ended && area.isConnected && valid();
    function finish(reason, notify = false) {
      if (ended) return;
      ended = true;
      clearTimeout(timer);
      clearInterval(watch);
      media?.stop();
      chart?.stop();
      figures?.stop();
      window.removeEventListener("pagehide", leave);
      if (notify) void request({ action: "leave" }, true).catch(() => {});
      area.replaceChildren();
      area.remove();
      closed(reason);
    }
    const leave = () => finish("The visit ended.", true);
    const code = get(".vv-invite code");
    code.textContent = pass;
    pass = "";
    get(".vv-copy").onclick = async () => {
      try {
        if (!code.textContent || phase !== "invited") return;
        await navigator.clipboard.writeText(code.textContent);
        if (current()) get(".vv-copy").textContent = "Copied";
      } catch {
        if (current()) error("Select the pass and copy it manually.");
      }
    };
    const consent = get(".vv-admission input");
    consent.onchange = () => (get(".vv-admit").disabled = !consent.checked);
    function update(next) {
      if (!current()) return;
      if (next.ended) {
        finish("The visit ended.");
        return;
      }
      lastPoll = Date.now();
      if (next.revision < revision) return;
      revision = next.revision;
      if (phase !== next.phase) {
        phase = next.phase;
        const admitted = phase === "admitted",
          waiting = phase === "waiting";
        if (phase !== "invited") code.textContent = "";
        get(".vv-status").textContent = admitted
          ? "Visit in progress"
          : waiting
            ? "In the waiting room"
            : "Pass ready";
        get(".vv-expires").textContent =
          "Ends by " +
          new Date(next.expires * 1000).toLocaleTimeString([], {
            hour: "numeric",
            minute: "2-digit",
          });
        get(".vv-invite").hidden = !(staff && phase === "invited");
        get(".vv-admission").hidden = !(staff && waiting);
        get(".vv-conversation").hidden = !admitted;
        get(".vv-splash h3").textContent = admitted
          ? staff
            ? next.visitor
            : next.host_name
          : waiting
            ? staff
              ? "Visitor waiting"
              : "Waiting for admission"
            : "Waiting for the patient";
        get(".vv-splash p").textContent = admitted
          ? "The visit is open. You can exchange messages."
          : staff
            ? "Only the invited visitor can enter this room."
            : "Stay here while the practice confirms your visit.";
        if (waiting && staff)
          get(".vv-admission p").textContent =
            `${next.visitor} agreed to the visit and is ready to join.`;
        if (admitted && window.enamelVirtualFigures) {
          figures = window.enamelVirtualFigures({ area, staff, send: action, current, error });
        }
        if (admitted && window.enamelVirtualMedia) {
          media = window.enamelVirtualMedia({
            area,
            staff: !!staff,
            send: action,
            current,
            finish,
            error,
          });
        }
      }
      if (phase === "admitted") {
        const log = get(".vv-log");
        for (const item of next.messages || []) {
          if (item.seq <= last) continue;
          last = item.seq;
          const el = document.createElement("div");
          const mine = item.staff === !!staff;
          if (mine) el.className = "vv-mine";
          const time = document.createElement("small");
          time.textContent =
            (mine ? "You" : item.staff ? room.host_name : next.visitor) +
            " · " +
            new Date(item.sent_at * 1000).toLocaleTimeString([], {
              hour: "numeric",
              minute: "2-digit",
            });
          el.append(time, document.createTextNode(item.text));
          log.append(el);
          while (log.childElementCount > 80) log.firstElementChild.remove();
          log.scrollTop = log.scrollHeight;
        }
        media?.update(next);
        figures?.update(next.display);
      }
    }
    async function action(input) {
      if (!current()) return;
      try {
        const response = await request({ ...input, after: last });
        if (!current()) return;
        update(response);
        return response;
      } catch (err) {
        if (!current()) return;
        if ([401, 403, 409].includes(err.status))
          finish("This room closed. Check the appointment and request a new pass.");
        else error(err.message || "Unable to reach the visit.");
      }
    }
    async function poll() {
      if (!current()) return;
      if (!busy) await action({ action: "poll" });
      if (current()) timer = setTimeout(poll, 1100);
    }
    get(".vv-leave").onclick = leave;
    get(".vv-admit").onclick = async () => {
      if (!consent.checked || busy) return;
      busy = true;
      try {
        await action({ action: "admit", confirm: true });
      } finally {
        busy = false;
      }
    };
    get(".vv-compose").onsubmit = async (e) => {
      e.preventDefault();
      const field = get(".vv-compose input"),
        button = get(".vv-compose button");
      const text = field.value.trim();
      if (!text || busy) return;
      error("");
      busy = true;
      button.disabled = true;
      try {
        if ((await action({ action: "message", text })) && field.value.trim() === text)
          field.value = "";
      } finally {
        busy = false;
        button.disabled = false;
      }
    };
    window.addEventListener("pagehide", leave);
    watch = setInterval(() => {
      if (!current() || Date.now() - lastPoll > 16500)
        finish("The visit lost its connection. Ask the practice to open a new room.", true);
    }, 1000);
    if (staff)
      chart = window.enamelConsultChart?.({ area, send: action, current, pid: room.patient_id });
    update(room);
    timer = setTimeout(poll, 500);
    return { finish, leave };
  }
  async function post(url, body, token = "", keepalive = false) {
    const headers = { "content-type": "application/json" };
    if (token) headers.authorization = "Bearer " + token;
    const res = await fetch(url, {
      method: "POST",
      headers,
      body: JSON.stringify(body),
      keepalive,
      cache: "no-store",
    });
    const data = await res.json();
    if (!res.ok)
      throw Object.assign(Error(data.error || "Unable to open this visit."), {
        status: res.status,
      });
    return data;
  }
  window.enamelVirtual = Object.freeze({ open, post });
})();
