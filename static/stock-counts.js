"use strict";
(() => {
  const {
    records: rows,
    byId: get,
    section,
    action,
    actions,
    button: b,
    role,
    go,
    dialog,
    select,
    requestId,
    summary,
    notice,
    note,
    confirm,
    paper,
    facts,
    download,
  } = workspace;
  const visible = () => role("admin", "clinician", "read_only"),
    admin = () => role("admin"),
    write = () =>
      role("admin", "clinician") &&
      !state.my_permissions?.blocked?.some((x) => x.key === "supplies");
  const open = (r) => ["planned", "counting", "review"].includes(r.status);
  const key = window.enamelSiteStock.key;
  const mine = (r) => r.owner?.id === window.enamelStaff.id;
  const canCount = (r) => admin() || (write() && (!r.owner || mine(r)));
  const available = () => rows("supply_counts").slice().reverse();
  const record = (id) => get("supply_counts", id);
  const entry = (r) => get("supply_count_steps", r.submission_id);
  const stepHistory = (r) => rows("supply_count_steps").filter((s) => s.count_id === r.id);
  const office = (r) => r.office || "Unassigned";
  const label = (r) => `#${r.id} · ${r.location}`;
  const desc = (r) => `${office(r)} · ${r.category || "All categories"}`;
  const text = (name, label, required = true) =>
    field(name, label, "textarea", "", `${required ? "required " : ""}maxlength=1000`);
  const stateName = {
    planned: "Planned",
    counting: "Counting",
    review: "Needs review",
    posted: "Posted",
    cancelled: "Cancelled",
  };
  const verbs = {
    plan: "Schedule count",
    start: "Start count",
    cancel: "Cancel count",
    recount: "Start recount",
    assign: "Assign counter",
    approve: "Post count",
    submit: "Submit for review",
    progress: "Save progress",
  };
  const empty = () => ({ status: "open", office: "working", query: "", page: 0 });
  let filter = empty();
  window.addEventListener("enamel-logout", () => {
    filter = empty();
  });
  const selected = () =>
    filter.office === "working" ? window.enamelOfficePicker?.selected() || "" : filter.office;
  const matching = () =>
    available()
      .filter(
        (r) =>
          (!selected() || String(r.site_id || 0) === String(selected())) &&
          (filter.status === "all" ||
            (filter.status === "open" && open(r)) ||
            (filter.status === "mine" && mine(r) && open(r)) ||
            filter.status === r.status) &&
          (!filter.query ||
            key([label(r), office(r), r.category, r.owner?.name].join(" ")).includes(filter.query)),
      )
      .sort(
        (a, b) =>
          Number(open(b)) - Number(open(a)) || (open(a) ? a.due.localeCompare(b.due) : b.id - a.id),
      );
  function buttons(r) {
    const permission = admin(),
      counter = canCount(r),
      working = r.status === "counting",
      planned = r.status === "planned",
      review = r.status === "review";
    const act = (id, name = verbs[id], main = false) =>
      b(name, `sc-${id}:${r.id}`, main ? "" : "secondary");
    return actions(
      planned && counter ? act("start", verbs.start, true) : "",
      working && counter ? act("enter", "Enter counts", true) : "",
      working ? act("sheet", "Print worksheet") : "",
      r.submission_id ? act("review", review ? "Review differences" : "Posted count", review) : "",
      permission && (working || review) ? act("recount") : "",
      permission && (planned || working) ? act("assign") : "",
      permission && open(r) ? act("cancel") : "",
      act("history", "Count history"),
    );
  }
  function draw() {
    const all = matching(),
      n = all.length,
      limit = 24,
      next = all.filter(open);
    filter.page = Math.max(0, Math.min(filter.page, Math.ceil(n / limit) - 1));
    const start = filter.page * limit,
      sub = all.slice(start, start + limit);
    const values = summary([
      ["Open", next.length, "Matching counts"],
      ["Due now", next.filter((x) => x.due <= localDate()).length, "Today or overdue"],
      [
        "Counting",
        next.filter((x) => x.status === "counting").length,
        "Quantities remain unchanged",
      ],
      ["Needs review", next.filter((x) => x.status === "review").length, "Approval required"],
    ]);
    const controls = `<div class="body ss-controls">
    ${select("sc-office", "Count office", [["working", "Working office or all"], ["", "All offices"], ["0", "Unassigned"], ...window.enamelSiteStock.sites()], filter.office)}
    ${select("sc-status", "Count status", [["open", "All open"], ["mine", "My open counts"], ["all", "All counts"], ...Object.entries(stateName)], filter.status)}
    ${field("sc-search", "Shelf, category or staff", "search", filter.query)}
    ${b("Filter counts", "sc-filter")}</div>`;
    const head = toolbar(
      "Physical counts",
      "Count a shelf or category, review differences and post approved changes.",
      actions(admin() ? b("Schedule count", "sc-plan", "") : ""),
    );
    const body = n
      ? table(
          ["Count / shelf", "Due", "Counter", "Progress", ""],
          sub.map((r) =>
            row([
              `<b>${esc(label(r))}</b><small>${esc(desc(r))}</small>`,
              `<span class="${r.due < localDate() && open(r) ? "ss-low" : ""}">${esc(r.due)}</span><small>${r.interval_days ? `Every ${r.interval_days} days` : "One time"}</small>`,
              esc(r.owner?.name || "Unassigned"),
              `<b>${stateName[r.status]}</b>${r.round ? `<small>${r.observations.length} / ${r.lines.length} lots · Round ${r.round}</small>` : ""}${r.changes != null ? `<small>${r.changes} ${r.changes === 1 ? "adjustment" : "adjustments"}</small>` : ""}`,
              buttons(r),
            ]),
          ),
        ) +
        `<div class="body ss-foot"><span>${start + 1}–${start + sub.length} of ${n}</span>${actions(b("Previous", "sc-page:-1", "secondary", start ? "" : "disabled"), b("Next", "sc-page:1", "secondary", start + limit < n ? "" : "disabled"))}</div>`
      : `<div class="body">${notice("No matching counts. Schedule a count after recording stock on a shelf.")}</div>`;
    return `<div class="ss-wrap sc-wrap">${head}${values}${panel("Shelf counts", controls + body, actions(n ? b("Export counts", "sc-download") : "", b("Refresh", "refresh")))}
      <p class="muted">The worksheet hides system balances. Continue routine stock use as needed. A changed lot, hold or new delivery requires a fresh count before posting.</p></div>`;
  }
  section("Supplies", "Inventory", "Physical counts", draw, visible);
  action("sc-filter", () => {
    const read = (n) => $(".sc-wrap [name=sc-" + n + "]").value;
    filter = {
      status: read("status"),
      office: read("office"),
      query: key(read("search")),
      page: 0,
    };
    render();
  });
  action("sc-page", (step) => {
    filter.page += Number(step);
    render();
  });
  action("sc-download", () =>
    download(
      "physical-counts-" + localDate(),
      [
        [
          "Count",
          "Office",
          "Shelf",
          "Category",
          "Due",
          "Counter",
          "Status",
          "Count round",
          "Lots",
          "Changed lots",
          "Net cents",
          "Posted",
        ],
        ...matching().map((r) => [
          r.id,
          office(r),
          r.location,
          r.category || "All",
          r.due,
          r.owner?.name || "",
          stateName[r.status],
          r.round,
          r.lines.length,
          r.changes ?? "",
          r.status === "posted" ? entry(r)?.comparison.net_cents : "",
          r.posted_on || "",
        ]),
      ],
      "csv",
    ),
  );
  const counterSelect = (people, owner) =>
    select(
      "owner",
      "Assigned counter",
      [["", "Any eligible counter"], ...people.map((u) => [u.id, `${u.name} · ${u.role}`])],
      owner || "",
    );
  const fetchOwners = () => api("supplies/counts/owners", {});
  const same = (epoch) =>
    epoch === window.enamelSessionEpoch && admin() && tab === "Supplies" && !$("#dialog").open;
  action("sc-plan", async () => {
    if (!admin()) return;
    const epoch = window.enamelSessionEpoch;
    const [d, people] = await Promise.all([api("supplies/sites", {}), fetchOwners()]);
    if (!same(epoch)) return;
    const shelves = d.locations.filter(
      (p) => p.units && !available().some((r) => open(r) && key(r.location) === key(p.location)),
    );
    if (!shelves.length)
      throw Error(
        "Choose a shelf with positive stock and no open count. Add stock in Inventory first.",
      );
    const first = Math.max(
      0,
      shelves.findIndex((p) => p.site_id === Number(selected())),
    );
    const token = requestId(),
      html =
        note(
          "Only lots with a positive balance when counting starts appear on the sheet. Count every unit, including expired or held stock. Record an unlisted lot in Inventory and restart the count.",
        ) +
        select(
          "shelf",
          "Count shelf",
          shelves.map((p, i) => [i, `${p.site_name || "Unassigned"} · ${p.location}`]),
          first,
          "required",
        ) +
        '<div id="sc-categories"></div>' +
        counterSelect(people) +
        field(
          "due",
          "Count due",
          "date",
          d.day,
          `required min=${d.day} max=${dayOffset(d.day, 365)}`,
        ) +
        field(
          "interval",
          "Repeat after posting (days)",
          "number",
          0,
          "min=0 max=365 step=1 required",
        ) +
        text("instructions", "Count instructions") +
        confirm("I checked the shelf, scope and date. Zero days schedules one count.");
    dialog(
      "Schedule physical count",
      html,
      async (input) => {
        const shelf = shelves[input.shelf];
        await api("supplies/counts", {
          location: shelf.location,
          assignment_id: shelf.last ?? null,
          category: input.category,
          owner_id: Number(input.owner) || null,
          due: input.due,
          interval_days: Number(input.interval),
          instructions: input.instructions,
          request_id: token,
          confirm: !!input.confirm,
        });
        filter = { ...empty(), office: "" };
      },
      "Schedule count",
      true,
    );
    const f = $("#form").elements;
    function refresh() {
      const shelf = shelves[f.shelf.value];
      const cats = new Map();
      d.levels.forEach((r) => {
        if (!r.lots.some((l) => key(l.location) === key(shelf.location))) return;
        const category = get("supply_items", r.item_id)?.category;
        if (category) cats.set(key(category), category);
      });
      $("#sc-categories").innerHTML = select(
        "category",
        "Supply category",
        [["", "All categories"], ...Array.from(cats.values()).sort()],
        "",
      );
      f.confirm.checked = false;
    }
    f.shelf.onchange = refresh;
    refresh();
  });
  function payload(r, action, request_id, d) {
    return {
      action,
      id: r.id,
      revision: r.revision,
      reason: d.reason,
      request_id,
      confirm: !!d.confirm,
    };
  }
  const heading = (r) => note(`${label(r)} · ${desc(r)} · Due ${r.due}. ${r.instructions}`);
  async function actionDialog(r, how, owners) {
    const token = requestId(),
      title = verbs[how];
    const info = {
      start:
        "Start this count with a fresh list of active lots. Other stock activity can continue.",
      assign:
        "Saved entries remain on this sheet. Reassign the count or make it available to any eligible counter.",
      recount:
        "Start a new round with the latest lots. The original observations stay in history. Enter all physical quantities again.",
      cancel: "Close this request and stop the repeat schedule. Stock will remain unchanged.",
    };
    const html =
      heading(r) +
      note(info[how]) +
      (owners ? counterSelect(owners, r.owner?.id) : "") +
      (how === "start" ? "" : text("reason", "Reason")) +
      confirm("I checked the shelf and the action.");
    dialog(
      `${title} · #${r.id}`,
      html,
      (d) =>
        api("supplies/counts/step", {
          ...payload(r, how, token, d),
          ...(owners ? { owner_id: Number(d.owner) || null } : {}),
        }),
      title,
    );
  }
  for (const how of ["start", "cancel", "recount"])
    action("sc-" + how, (id) => actionDialog(record(id), how));
  action("sc-assign", async (id) => {
    const epoch = window.enamelSessionEpoch,
      owners = await fetchOwners();
    if (same(epoch)) await actionDialog(record(id), "assign", owners);
  });
  const name = (l) => `${l.sku} · ${l.name}`;
  const lot = (l) => `Lot #${l.lot_id} · ${l.batch}`;
  const condition = (l) =>
    [l.held ? "Held" : "", l.expiry && l.expiry < localDate() ? "Expired" : ""]
      .filter(Boolean)
      .join(" · ");
  function sheet(r) {
    return table(
      ["Item", "Lot and batch", "Expiry", "Unit", "Physical count"],
      r.lines.map((l) =>
        row([
          `<b>${esc(name(l))}</b><small>${esc(l.barcode || "")}</small>`,
          esc(lot(l)),
          `${esc(l.expiry || "—")}<small>${esc(condition(l))}</small>`,
          esc(l.unit),
          "____________",
        ]),
      ),
    );
  }
  action("sc-sheet", (id) => {
    const r = record(id);
    paper(
      "Physical count sheet",
      `<article><h2>Physical count ${esc(label(r))} · Round ${r.round}</h2>
      <p>${esc(desc(r))} · ${esc(r.owner?.name || "Unassigned")} · Due ${esc(r.due)}</p><p>${esc(r.instructions)}</p>
      <p>Count each lot including expired and held stock. Enter zero if missing. Report unlisted stock before submission.</p>
      ${sheet(r)}<p>Discrepancies ___________________________________________</p><p>Counted by ________________________ Date __________________</p></article>`,
    );
  });
  action("sc-enter", (id) => {
    const r = record(id),
      token = requestId();
    const saved = new Map(r.observations.map((m) => [m.lot_id, m.quantity]));
    function line(l) {
      return `<div class="sc-line" data-count-lot="${l.lot_id}"><div><b>${esc(name(l))}</b><small>${esc(lot(l))} · ${esc(l.expiry || "No expiry")}</small>${condition(l) ? `<small class="ss-low">${esc(condition(l))} · Count separately</small>` : ""}</div>
        ${field("lot_" + l.lot_id, "Units · #" + l.lot_id, "number", saved.get(l.lot_id) ?? "", "min=0 max=1000000 step=1 inputmode=numeric")}</div>`;
    }
    const content =
      heading(r) +
      note(
        "Include held and expired units. Enter zero for a missing lot and leave uncounted lots blank. If stock is unlisted, pause and ask an administrator to check inventory.",
      ) +
      `<div class="wide sc-entry">${field("barcode", "Scan barcode, SKU or batch", "search", "", "autocomplete=off")}<p class="muted" id="sc-picked" role="status">Press Enter to focus a matching lot.</p>
        <div class="sc-lines">${r.lines.map(line).join("")}</div><p role="status" id="sc-total"></p></div>` +
      select(
        "mode",
        "Save as",
        [
          ["progress", "Save progress"],
          ["submit", "Submit for review"],
        ],
        "progress",
      ) +
      text("reason", "Counter notes", false) +
      confirm("I counted the marked lots on this shelf.");
    dialog(
      "Enter physical counts",
      content,
      (input) => {
        const observations = r.lines
          .filter((l) => input["lot_" + l.lot_id] !== "")
          .map((l) => ({ lot_id: l.lot_id, quantity: Number(input["lot_" + l.lot_id]) }));
        if (!observations.length)
          throw Error("Enter a physical quantity or zero for at least one lot.");
        if (input.mode === "submit" && observations.length !== r.lines.length)
          throw Error("Enter every physical quantity or save partial progress.");
        if (input.mode === "submit" && !input.reason.trim())
          throw Error("Enter counter notes for the reviewer.");
        return api("supplies/counts/step", {
          ...payload(r, input.mode, token, input),
          observations,
        });
      },
      "Save progress",
      true,
    );
    const f = $("#form").elements;
    const progress = () => {
      const remaining = r.lines.filter((l) => f["lot_" + l.lot_id].value === "").length;
      $("#sc-total").textContent =
        `${r.lines.length - remaining} of ${r.lines.length} counted · ${remaining} remaining`;
    };
    $("#fields .sc-lines").oninput = progress;
    progress();
    f.mode.onchange = () => {
      f.reason.required = f.mode.value === "submit";
      $("#form button[type=submit]").textContent = verbs[f.mode.value];
      f.confirm.checked = false;
    };
    f.barcode.onkeydown = (event) => {
      if (event.key !== "Enter") return;
      event.preventDefault();
      const q = key(f.barcode.value);
      const matches = q
        ? r.lines.filter((l) =>
            [l.sku, l.barcode, l.batch, "#" + l.lot_id].some((v) => v && key(v) === q),
          )
        : [];
      document.querySelectorAll("#fields .sc-line").forEach((el) =>
        el.classList.toggle(
          "sc-match",
          matches.some((l) => l.lot_id === Number(el.dataset.countLot)),
        ),
      );
      const pick = matches.find((l) => f["lot_" + l.lot_id].value === "") || matches[0];
      $("#sc-picked").textContent = pick
        ? `${matches.length} matching ${matches.length === 1 ? "lot" : "lots"} · Check ${lot(pick)} before entering units.`
        : "No match on this count sheet.";
      f.barcode.value = "";
      if (pick) {
        const target = f["lot_" + pick.lot_id];
        target.focus();
        target.select();
      }
    };
    $("#fields .sc-lines").onkeydown = (e) => {
      if (e.key === "Enter") {
        e.preventDefault();
        f.barcode.focus();
      }
    };
  });
  function detail(s) {
    const c = s.comparison;
    const change = (n) => (n > 0 ? "+" + n : String(n));
    return (
      `<h3>Round ${s.round} · ${esc(s.recorded_by.name)}</h3><p>${esc(s.reason)}</p>` +
      facts({
        Lots: c.lines.length,
        Changed: c.changed,
        Added: c.added,
        Removed: c.removed,
        "Value difference": money(c.net_cents),
      }) +
      `<div class="sc-comparison" data-phone-rows>${table(
        ["Supply / batch", "Expected", "Counted", "Change", "Value"],
        c.lines.map((l) =>
          row([
            `<b>${esc(name(l))}</b><small>${esc(lot(l))} · ${esc(l.unit)}</small>`,
            l.expected,
            l.counted,
            `<b class="${l.difference ? "ss-low" : ""}">${change(l.difference)}</b>`,
            money(l.variance_cents),
          ]),
        ),
      )}</div>`
    );
  }
  action("sc-review", (id) => {
    const r = record(id),
      s = entry(r);
    if (!s) throw Error("Review is unavailable. Refresh the list.");
    const token = requestId();
    if (!admin() || r.status !== "review") {
      paper(
        "Physical count review",
        `<article><h2>${esc(label(r))} · ${stateName[r.status]}</h2><p>${esc(desc(r))}</p>${detail(s)}</article>`,
      );
      return;
    }
    const content =
      heading(r) +
      `<div class="wide ss-wrap">${detail(s)}</div>` +
      note(
        `${s.comparison.changed === 1 ? "1 lot balance" : s.comparison.changed + " lot balances"} will change. The review keeps the original cost and any hold. ${r.interval_days ? "A new count will be due in " + r.interval_days + " days." : "This is a one-time count."}`,
      ) +
      text("reason", "Review note") +
      confirm("I reviewed the physical counts and approve these changes.");
    dialog(
      `Review differences · #${r.id}`,
      content,
      (d) =>
        api("supplies/counts/step", { ...payload(r, "approve", token, d), submission_id: s.id }),
      "Post count",
      true,
    );
  });
  action("sc-history", (id) => {
    const r = record(id);
    const h = stepHistory(r);
    const history = h
      .map((s) => {
        const note = s.comparison ? detail(s) : `<p>${esc(s.reason || "")}</p>`;
        const details =
          s.action === "progress"
            ? `<p>Saved ${s.observations.length} observations in round ${s.round}</p>`
            : s.action === "approve"
              ? `<p>${s.movement_ids.length ? `Stock movements ${s.movement_ids.map((id) => "#" + id).join(", ")}` : "No quantity changes."}</p>`
              : s.action === "assign"
                ? `<p>Assigned to ${esc(s.owner?.name || "Any eligible counter")}</p>`
                : "";
        return `<section><h3>${esc(verbs[s.action])} · ${esc(s.recorded_by.name)} · ${esc(new Date(s.created_at).toLocaleString())}</h3>${note}${details}</section>`;
      })
      .join("");
    paper(
      "Count history",
      `<article><h2>${esc(label(r))} · ${stateName[r.status]}</h2><p>${esc(desc(r))} · Due ${esc(r.due)}</p><p>${esc(r.instructions)}</p>
       ${facts({ "Created by": r.recorded_by.name, "Current owner": r.owner?.name || "Unassigned", "Count round": r.round, "Previous count": r.previous_id, "Next count": r.next_id, "Posted on": r.posted_on })}${history}</article>`,
    );
  });
  action("sc-open", (id) => {
    filter = { ...empty(), status: "all", office: "", query: "#" + id + " ·" };
    go("Supplies", "Physical counts");
  });
  window.enamelWorkday?.source(
    "stock_counts",
    "Physical counts",
    "Team",
    () =>
      available()
        .filter(open)
        .map((r) => ({
          id: r.id,
          label: `${stateName[r.status]} · ${r.location}`,
          detail: desc(r),
          due: r.due,
          owner: r.status === "review" ? undefined : r.owner,
          action: `sc-open:${r.id}`,
        })),
    visible,
  );
})();
