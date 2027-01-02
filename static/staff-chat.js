"use strict";
(() => {
  const launch = document.querySelector("#staff-chat-open");
  const modal = document.createElement("dialog");
  modal.id = "sc-chat";
  modal.setAttribute("aria-label", "Staff chat");
  document.body.append(modal);
  const ui = (selector) => modal.querySelector(selector);
  const path = "staff-chat/";
  const get = (route) => api(path + route, undefined, "GET");
  const post = (route, body) => api(path + route, body);
  const user = () => window.enamelStaff?.id;
  const allowed = () => workspace.role("admin", "clinician", "billing", "receptionist");
  const stamp = (value) =>
    new Date(value).toLocaleString(undefined, {
      month: "short",
      day: "numeric",
      hour: "numeric",
      minute: "2-digit",
    });
  const button = (text, doIt, kind = "secondary", attrs = "") =>
    `<button type="button" class="${kind}" data-sc="${esc(doIt)}" ${attrs}>${esc(text)}</button>`;
  const signalView = document.querySelector("#sc-count");
  let box,
    thread,
    archive,
    version = 0,
    epoch = 0,
    polling = false,
    interval,
    writing = false,
    threadView = null,
    historyToken = 0,
    filter = "",
    nextRequest;
  const drafts = new Map();
  const blank = () => ({ text: "", quote: null });
  function draft() {
    if (!drafts.has(thread)) drafts.set(thread, blank());
    return drafts.get(thread);
  }
  function reset() {
    if (modal.open) modal.close();
    clearInterval(interval);
    interval = null;
    epoch++;
    version++;
    historyToken++;
    polling = writing = false;
    drafts.clear();
    nextRequest = null;
    archive = false;
    box = thread = threadView = null;
    filter = "";
    launch.hidden = true;
    launch.title = "Staff chat";
    launch.classList.remove("sc-pending");
    modal.replaceChildren();
    signalView.textContent = "";
    signalView.hidden = true;
  }
  reset();
  const valid = (token) => token === epoch && allowed();
  const drawCount = (d) => {
    signalView.hidden = !d.unread;
    signalView.textContent = d.unread > 99 ? "99+" : String(d.unread || "");
    launch.title = d.unread ? `Staff chat · ${d.unread} unread` : "Staff chat";
    launch.classList.toggle("sc-pending", d.unread > 0);
  };
  function fail(error) {
    if (ui("#sc-warning"))
      ui("#sc-warning").textContent = error?.message || "Try refreshing the conversation.";
  }
  function close() {
    version++;
    historyToken++;
    threadView = null;
    box = null;
    if (modal.open) modal.close();
    modal.replaceChildren();
  }
  const activeThread = () => box?.threads.find((t) => t.id === thread);
  const others = (t) => t.members.filter((p) => p.id !== user());
  const name = (t) => t.title || others(t)[0]?.name || "Staff member";
  const recent = (id) => box?.roster.some((p) => p.id === id && p.recent);
  const dot = (id) => `<i aria-hidden="true" class="sc-dot ${recent(id) ? "sc-present" : ""}"></i>`;
  function list() {
    const q = filter.trim().toLowerCase();
    const items = box.threads.filter(
      (t) =>
        t.archived === archive &&
        [name(t), ...t.members.map((p) => p.name)].join(" ").toLowerCase().includes(q),
    );
    ui("#sc-list").innerHTML =
      items
        .map(
          (
            t,
          ) => `<button type="button" class="sc-thread" data-sc="open:${t.id}" aria-pressed="${thread === t.id}">
 <span><strong>${t.title ? "" : dot(others(t)[0]?.id)}${esc(name(t))}</strong>
 <small>${t.closed ? "Membership changed" : t.title ? `${t.members.length} people` : esc(others(t)[0]?.role)} · ${esc(stamp(t.sent_at))}</small></span>
 ${t.unread ? `<b class="sc-new">${t.unread} unread</b>` : ""}</button>`,
        )
        .join("") ||
      `<p class="muted sc-empty">${q ? "No matching conversations." : archive ? "Nothing archived." : "Start a conversation with your team."}</p>`;
    ui("#sc-groups").innerHTML =
      button("Inbox", "inbox", "secondary", `aria-pressed="${!archive}"`) +
      button("Archived", "archive", "secondary", `aria-pressed="${archive}"`);
    ui("#sc-new").hidden = !box.can_send;
  }
  function layout() {
    modal.innerHTML = `<div class="sc-head"><h2>Staff chat</h2><div class="actions"><button type="button" id="sc-new" data-sc="new" hidden>New chat</button>
 ${button("Refresh", "refresh", "secondary", 'aria-label="Refresh chats"')}${button("×", "close", "icon", 'aria-label="Close staff chat"')}</div></div>
 <div class="sc-columns"><div class="sc-sidebar">
 <div id="sc-groups"></div><label>Find a conversation<input id="sc-find" type="search" value="${esc(filter)}"></label>
 <div id="sc-list" aria-label="Conversations"></div></div>
 <div id="sc-room"></div></div><p id="sc-warning" role="alert"></p>`;
  }
  const back = () => button("Chats", "back", "secondary sc-back");
  function empty() {
    thread = null;
    threadView = null;
    historyToken++;
    modal.classList.remove("sc-view");
    ui("#sc-room").innerHTML =
      `<div class="sc-empty"><h3>Team conversations</h3><p>Choose a conversation to open its messages. A green dot means a staff member was recently active.</p>
 <p>${box.can_send ? "Keep patient details in the chart. Use chat for routine office coordination." : "Your permission group allows reading only."}</p></div>`;
    list();
  }
  const personOption = (
    p,
  ) => `<label class="sc-person"><input type="checkbox" name="recipient" value="${p.id}" ${draft().recipients?.has(p.id) ? "checked" : ""}>
 <span>${dot(p.id)}${esc(p.name)}<small>${esc(p.role)} · #${p.id} · ${p.recent ? "Recently active" : "No recent activity"}</small></span></label>`;
  function composer() {
    return `<div class="sc-compose">
 <div id="sc-quote"></div>
 <label>${thread === "new" ? "First message" : "Message"}<textarea rows="3" maxlength="2000" name="body" placeholder="Keep patient details in the chart.">${esc(draft().text)}</textarea></label>
 <div><small>Office coordination only. Messages are retained.</small>${button("Send", "send", "", "")}</div></div>`;
  }

  function selected() {
    if (!ui("#sc-selected")) return;
    ui("#sc-selected").innerHTML = [...draft().recipients.values()]
      .map((p) =>
        button(
          `${p.name} ×`,
          `remove:${p.id}`,
          "secondary",
          `aria-label="${esc(`Remove ${p.name} #${p.id}`)}"`,
        ),
      )
      .join("");
    ui("#sc-title").hidden = draft().recipients.size <= 1;
  }
  function start() {
    if (!box.can_send) return;
    thread = "new";
    historyToken++;
    threadView = null;
    modal.classList.add("sc-view");
    list();
    const d = draft();
    if (!d.recipients) d.recipients = new Map();
    const people = box.roster.filter((p) => p.id !== user());
    ui("#sc-room").innerHTML =
      `<div class="sc-room-head">${back()}<strong>New conversation</strong></div>
 <div class="sc-setup">${
   people.length
     ? `<label>Find staff<input type="search" id="sc-people"></label>
 <div id="sc-selected"></div><label id="sc-title" ${d.recipients.size > 1 ? "" : "hidden"}>Group name<input name="title" maxlength="120" value="${esc(d.title || "")}"></label>
 <div class="sc-picker">${people.map(personOption).join("")}</div>`
     : `<p>There are no other active staff who can use chat.</p>`
 }
 </div>${people.length ? composer() : ""}`;
    selected();
    ui("#sc-people")?.focus();
  }
  function quote() {
    const message = draft().quote;
    if (!ui("#sc-quote")) return;
    ui("#sc-quote").innerHTML = message
      ? `<span>Reply to ${esc(message.name)} · ${esc(message.body.slice(0, 100))}</span>${button("×", "unquote", "icon", 'aria-label="Remove reply"')}`
      : "";
  }
  function renderHeader(t) {
    const seen = others(t).filter((m) => m.seen >= t.latest);
    const seenText =
      seen.length && t.sender_id === user()
        ? `Read by ${seen.map((p) => p.name).join(", ")}`
        : t.closed
          ? "Membership changed"
          : "";
    ui("#sc-room-header").innerHTML =
      `<div class="sc-room-head">${back()}<div><strong>${esc(name(t))}</strong><small>${esc(seenText || `${t.members.length} participants`)}</small></div>
 ${button(t.archived ? "Restore" : "Archive", "archive-current")}</div>
 <details class="sc-members"><summary>Participants · ${t.members.length}</summary><div>${t.members.map((p) => `<span>${p.retired ? "" : dot(p.id)}${esc(p.name)} · ${esc(p.role)} · #${p.id}${p.retired ? " (former)" : ""}</span>`).join("")}</div></details>`;
  }
  function renderMessages(t, toBottom = true) {
    const records = threadView.entries;
    const list = ui("#sc-history");
    const last = records.at(-1);
    const seenThrough = t.seen;
    let marked = false;
    const mayReply = !t.closed && box.can_send && !t.archived;
    const offset = list.scrollHeight - list.scrollTop;
    list.innerHTML =
      (threadView.earlier ? button("Earlier messages", "older") : "") +
      records
        .map((entry) => {
          const mine = entry.author_id === user(),
            unread = !mine && entry.id > seenThrough;
          const marker = unread && !marked ? '<div class="sc-unread">Unread</div>' : "";
          if (unread) marked = true;
          return (
            marker +
            `<div class="sc-bubble ${mine ? "sc-mine" : ""}" data-message="${entry.id}">
   <div><b>${esc(mine ? "You" : entry.name)}</b> <time datetime="${esc(entry.sent_at)}">${esc(stamp(entry.sent_at))}</time>${mayReply ? button("Reply", `reply:${entry.id}`, "sc-reply") : ""}</div>
   ${entry.quote ? `<blockquote>${esc(entry.quote.name)} · ${esc(entry.quote.text)}</blockquote>` : ""}<p>${esc(entry.body)}</p></div>`
          );
        })
        .join("");
    ui("#sc-read").innerHTML = t.unread && last ? button(`Mark read · ${t.unread}`, "mark") : "";
    list.scrollTop = toBottom ? list.scrollHeight : list.scrollHeight - offset;
  }
  async function open(id, older = false) {
    const t = box.threads.find((x) => x.id === id);
    if (!t) {
      empty();
      return;
    }
    const token = ++historyToken;
    let bottom = true;
    const same = thread === id && !!threadView && !!ui("#sc-history");
    thread = id;
    if (!same) {
      threadView = null;
      ui("#sc-room").innerHTML =
        `<div id="sc-room-header"></div><div id="sc-history" class="sc-history" role="log" aria-live="polite">Loading…</div><div id="sc-read"></div>
  ${t.closed ? '<p class="sc-empty">Membership changed. Start a new conversation to send more messages.</p>' : !box.can_send ? '<p class="sc-empty">Your permission group allows reading only.</p>' : t.archived ? '<p class="sc-empty">Restore this conversation to reply.</p>' : composer()}`;
      quote();
    } else {
      const el = ui("#sc-history");
      bottom = !older && el.scrollTop + el.clientHeight >= el.scrollHeight - 35;
    }
    modal.classList.add("sc-view");
    list();
    renderHeader(t);
    const before = older ? `?before=${threadView.entries[0].id}` : "";
    const reply = await get("history/" + thread + before);
    if (token !== historyToken || !modal.open || thread !== id) return;
    if (older) reply.entries = [...reply.entries, ...threadView.entries];
    else if (same && reply.earlier) {
      // Preserve older pages only when the refreshed slice overlaps. If a
      // whole page arrived off screen, let the user fetch that gap first.
      const i = threadView.entries.findIndex((e) => e.id === reply.entries[0].id);
      if (i >= 0) {
        reply.entries = [...threadView.entries.slice(0, i), ...reply.entries];
        reply.earlier = threadView.earlier;
      }
    }
    threadView = reply;
    renderMessages(t, bottom);
  }
  async function refresh(initial = false, preferred = null) {
    const current = ++version;
    const fresh = await get("list");
    if (current !== version || !modal.open) return;
    const old = activeThread();
    box = fresh;
    drawCount(box.signal);
    if (preferred !== null) {
      thread = preferred;
      archive = false;
      filter = "";
      ui("#sc-find").value = "";
      threadView = null;
    }
    if (thread === "new") {
      if (!box.can_send) empty();
      else if (initial) start();
      else list();
      return;
    }
    const t = activeThread();
    if (!t) {
      empty();
      return;
    }
    archive = t.archived;
    if (!old || t.closed !== old.closed || t.archived !== old.archived) threadView = null;
    if (!threadView || old.latest !== t.latest || initial || preferred !== null) {
      await open(t.id);
    } else {
      list();
      renderHeader(t);
      if (t.seen !== old.seen) renderMessages(t, false);
    }
  }
  async function poll() {
    if (polling || writing || !allowed() || document.hidden) return;
    const current = epoch;
    const versionAtStart = version;
    polling = true;
    try {
      const sig = await get("signal");
      if (!valid(current) || versionAtStart !== version) return;
      drawCount(sig);
      if (modal.open && box && box.signal.token !== sig.token) await refresh();
    } catch (error) {
      if (valid(current)) fail(error);
    } finally {
      if (epoch === current) polling = false;
    }
  }
  async function show() {
    if (!allowed() || modal.open) return;
    const token = epoch;
    layout();
    modal.showModal();
    ui("#sc-list").textContent = "Loading…";
    try {
      await refresh(true);
    } catch (error) {
      if (valid(token)) fail(error);
    }
  }
  function block(value) {
    writing = value;
    for (const el of modal.querySelectorAll(
      ".sc-columns button:not([data-sc=close]),.sc-columns textarea,.sc-columns input,#sc-new,[data-sc=refresh]",
    ))
      el.disabled = value;
  }
  async function send() {
    const d = draft(),
      body = d.text.trim();
    if (!body) throw Error("Type a message.");
    let fields;
    if (thread === "new") {
      const recipients = [...d.recipients.values()];
      if (!recipients.length) throw Error("Choose one or more recipients.");
      if (recipients.length > 1 && !d.title?.trim()) throw Error("Name this group conversation.");
      fields = { recipients, title: recipients.length > 1 ? d.title.trim() : "", body };
    } else fields = { thread_id: thread, body, reply_id: d.quote?.id ?? null };
    const key = JSON.stringify(fields);
    if (nextRequest?.key !== key) nextRequest = { key, id: workspace.requestId() };
    const input = { ...fields, request_id: nextRequest.id };
    const token = epoch,
      source = thread;
    block(true);
    version++;
    try {
      const answer = await post("send", input);
      if (!valid(token)) return;
      drafts.delete(source);
      nextRequest = null;
      if (!modal.open || thread !== source) return;
      const area = ui("textarea");
      if (area) area.value = "";
      await refresh(false, answer.thread_id);
    } finally {
      if (epoch === token) {
        block(false);
        ui("textarea")?.focus();
      }
    }
  }
  async function mark(action) {
    const t = activeThread(),
      last = threadView?.entries.at(-1);
    if (!t || !last) return;
    const token = epoch;
    version++;
    block(true);
    try {
      await post("mark", { thread_id: t.id, through: last.id, action });
      if (!valid(token) || !modal.open) return;
      if (action !== "read") {
        archive = action === "restore";
        empty();
      }
      await refresh();
    } finally {
      if (epoch === token) block(false);
    }
  }
  async function perform(key, id) {
    if (key === "close") {
      close();
      return;
    }
    if (writing) return;
    ui("#sc-warning").textContent = "";
    if (key === "refresh") {
      await refresh(true);
      return;
    }
    if (!box) return;
    if (key === "inbox" || key === "archive") {
      archive = key === "archive";
      empty();
    }
    if (key === "back") empty();
    if (key === "new") start();
    if (key === "remove") {
      draft().recipients.delete(+id);
      const el = ui(`[name=recipient][value="${+id}"]`);
      if (el) el.checked = false;
      selected();
    }
    if (key === "open") await open(+id);
    if (key === "older") await open(thread, true);
    if (key === "mark") await mark("read");
    if (key === "archive-current") await mark(activeThread().archived ? "restore" : "archive");
    if (key === "reply" || key === "unquote") {
      draft().quote = key === "reply" ? threadView?.entries.find((x) => x.id === +id) : null;
      quote();
      ui("textarea")?.focus();
    }
    if (key === "send") await send();
  }
  modal.addEventListener("click", async (e) => {
    const action = e.target.closest("[data-sc]")?.dataset.sc;
    if (!action) return;
    const token = epoch;
    try {
      await perform(...action.split(":"));
    } catch (error) {
      if (valid(token)) fail(error);
    }
  });
  modal.addEventListener("input", (e) => {
    const t = e.target;
    if (t.id === "sc-find") {
      filter = t.value;
      if (box) list();
      return;
    }
    if (t.id === "sc-people") {
      for (const row of modal.querySelectorAll(".sc-person"))
        row.hidden = !row.textContent.toLowerCase().includes(t.value.toLowerCase().trim());
    }
    if (t.name === "recipient") {
      const people = draft().recipients;
      if (t.checked) {
        if (people.size >= 30) {
          t.checked = false;
          fail(Error("Choose up to 30 colleagues."));
          return;
        }
        const { id, name, role } = box.roster.find((p) => p.id === +t.value);
        people.set(id, { id, name, role });
      } else people.delete(+t.value);
      selected();
    }
    if (t.name === "title") draft().title = t.value;
    if (t.name === "body") draft().text = t.value;
  });
  modal.addEventListener("keydown", (e) => {
    if (
      e.key === "Enter" &&
      (e.ctrlKey || e.metaKey) &&
      e.target.matches("textarea") &&
      !e.isComposing
    ) {
      e.preventDefault();
      ui("[data-sc=send]")?.click();
    }
  });
  modal.addEventListener("cancel", (e) => {
    e.preventDefault();
    close();
  });
  launch.addEventListener("click", show);
  window.addEventListener("enamel-session-start", () => {
    reset();
    if (!allowed()) return;
    launch.hidden = false;
    launch.classList.remove("sc-pending");
    launch.title = "Staff chat";
    poll();
    interval = setInterval(poll, 8000);
  });
  window.addEventListener("enamel-logout", reset);
  window.addEventListener("focus", poll);
  document.addEventListener("visibilitychange", poll);
})();
