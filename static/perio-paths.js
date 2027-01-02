"use strict";
(() => {
  const G = perioPathModel,
    M = perioModel;
  const { action, button: b, dialog, select, check, requestId } = workspace;
  let ctx;
  const caption = (step) => `#${step.pos.tooth} ${step.pos.site} · ${G.label(step.key)}`;
  const options = (list, get) => list.map((p, i) => [String(i), get(p)]);
  function bar(s) {
    if (!s.guide) return "";
    const { path, from, to } = s.guide,
      v = G.status(s);
    const current = s.ended ? "End of path" : `Step ${v.index + 1} of ${v.total}`;
    const next = s.ended ? null : G.advance(s, 1);
    return `<div class="pp-bar"><div><b>${esc(path.name)} · ${current}</b><span>Teeth ${from}–${to} · ${v.remaining} blank${next ? " · Next " + caption(next) : ""}</span></div><div class="actions">${v.next ? b("First blank", "pp-blank") : ""}${v.total ? b("Review path", "pp-review") : ""}${b("Leave path", "pp-stop")}</div></div>`;
  }
  function apply(s, change) {
    Object.assign(s, change);
    ctx.reset(s);
    ctx.refresh();
  }
  function open() {
    const s = ctx.edit(),
      start = s.work,
      initial = state,
      collection = initial.my_perio_paths || { paths: [], id: null };
    const all = [...G.presets, ...collection.paths],
      active = s.guide?.path;
    if (active) all.push(active);
    const choices = options(all, (p) => p.name);
    for (const [i] of choices)
      if (+i >= G.presets.length)
        choices[i][1] = (active && +i === all.length - 1 ? "In use · " : "Mine · ") + choices[i][1];
    const chosen = active ? all.length - 1 : 0;
    const choose = (key, name, id, checked) =>
      `<label class="pp-item"><input type="checkbox" data-item="${key}" ${checked ? "checked" : ""} aria-label="Include ${esc(name)}"><span>${esc(name)}</span>${id === "passes" ? `<button type="button" class="secondary" data-action-path="reverse" aria-label="Reverse ${G.passes[key.slice(0, 2)]}">⇄</button>` : ""}<button type="button" class="secondary" data-action-path="up" aria-label="Move ${esc(name)} up">↑</button><button type="button" class="secondary" data-action-path="down" aria-label="Move ${esc(name)} down">↓</button></label>`;
    const list = (source, items, group, describe) =>
      [
        ...items,
        ...source.filter(
          (k) =>
            !items.some((other) =>
              group === "passes" ? k.slice(0, 2) === other.slice(0, 2) : other === k,
            ),
        ),
      ]
        .map((key) => choose(key, describe(key), group, items.includes(key)))
        .join("");
    const matches = () =>
      state === initial &&
      ctx.edit() === s &&
      s.work === start &&
      s.work.revision === state.perio_exams.find((x) => x.id === start.id)?.revision;
    dialog(
      "Entry path",
      `<div class="wide pp-editor">
      <p><b>${esc(personText())}</b> · Exam #${start.id} · Choose the surfaces and measurements in order. Starting a path leaves recorded values unchanged.</p>
      <div class="pp-pair">${select("path", "Start from", choices, chosen)}<div id="pp-mode"></div></div>
      <div id="pp-settings"></div>
      <div class="pp-preview" role="status"></div>
     </div>`,
      async () => {
        if (!matches()) throw Error("The chart changed. Reopen this exam.");
        const { path, from, to, op } = read(),
          index = +fieldBy("path").value - G.presets.length;
        const del = op === "forget";
        const change = del ? null : G.start(start, G.make(path, from, to));
        if (op !== "once") {
          const rows = [...collection.paths];
          if (del) rows.splice(index, 1);
          else {
            if (!path.name) throw Error("Name this entry path.");
            if (op === "update") rows[index] = path;
            else rows.push(path);
          }
          const response = await api("perio-exams/paths", {
            last_id: collection.id,
            paths: rows,
            confirm: true,
            request_id: requestId(),
          });
          if (!matches() || !root.isConnected)
            throw Error("The saved paths changed. Reload before opening another chart.");
          state.my_perio_paths = { id: response.id, paths: response.paths };
        }
        if (change) apply(s, change);
        else notify("Removed the saved path. Your draft is unchanged.");
        return { skipReload: true };
      },
      "Start path",
      true,
    );
    const root = $(".pp-editor"),
      settings = root.querySelector("#pp-settings"),
      preview = root.querySelector(".pp-preview"),
      submit = $("#form button[type=submit]");
    const fieldBy = (id) => root.querySelector(`[name="${id}"]`);
    const items = (group) =>
      [...root.querySelectorAll(`[data-group="${group}"] [data-item]:checked`)].map(
        (x) => x.dataset.item,
      );
    function personText() {
      return current()?.name || "Selected patient";
    }
    function read() {
      const op = fieldBy("mode").value;
      const path = {
        name: fieldBy("path_name").value.trim() || (op === "once" ? "Custom path" : ""),
        keys: items("keys"),
        passes: items("passes"),
        group: fieldBy("group").value,
        sites: fieldBy("sites").value,
        skip_filled: fieldBy("skip_filled").checked,
        exclude_implants: fieldBy("exclude_implants").checked,
      };
      return { path, from: +fieldBy("from_tooth").value, to: +fieldBy("to_tooth").value, op };
    }
    function draw() {
      const index = +fieldBy("path").value,
        p = all[index],
        mine = collection.paths[index - G.presets.length];
      const modes = [
        ["once", "This exam only"],
        ["save", "Save a personal copy"],
      ];
      if (mine)
        modes.push(["update", "Update this saved path"], ["forget", "Remove this saved path"]);
      root.querySelector("#pp-mode").innerHTML = select("mode", "Use or save", modes);
      settings.innerHTML = `<div class="pp-pair">${field("path_name", "Path name", "text", p.name, 'maxlength="60"')}${select("group", "Finish measurements for", Object.entries(G.names), p.group)}</div>
      <div class="pp-pair pp-lists">
      <section><h4>Surface order</h4><div data-group="passes">${list(G.presets[0].passes, p.passes, "passes", G.describe)}</div>
      ${select("sites", "Sites on each surface", Object.entries(G.sites), p.sites)}
      <div class="pp-pair">${field("from_tooth", "Lowest tooth", "number", s.guide?.from || 1, 'min="1" max="32" required')}${field("to_tooth", "Highest tooth", "number", s.guide?.to || 32, 'min="1" max="32" required')}</div></section>
      <section><h4>Measurement order</h4><div data-group="keys">${list(M.keys, p.keys, "keys", G.label)}</div></section>
      </div>
      <div class="pp-pair">${check("skip_filled", "Skip recorded readings", p.skip_filled ? "checked" : "")}${check("exclude_implants", "Skip implants", p.exclude_implants ? "checked" : "")}</div>
      <small>The path skips missing and excluded teeth. Tooth range applies only to this exam. Keep patient details out of saved path names.</small>`;
      update();
    }
    function update() {
      const { path, from, to, op } = read(),
        del = op === "forget";
      settings.hidden = del;
      for (const input of settings.querySelectorAll("input,select,button")) input.disabled = del;
      submit.textContent = {
        once: "Start path",
        save: "Save and start",
        update: "Update and start",
        forget: "Remove saved path",
      }[op];
      if (del) {
        preview.textContent = `Remove ${all[+fieldBy("path").value].name} from your saved list? Current chart and measurements stay unchanged.`;
        return;
      }
      try {
        const guide = G.make(path, from, to),
          status = G.status({ work: start, guide });
        const steps = path.skip_filled ? status.gaps : status.list;
        preview.innerHTML = `<b>${steps.length} steps · ${status.remaining} blank · ${status.total - status.remaining} recorded</b><span>${steps.length ? steps.slice(0, 6).map(caption).join(" → ") + (steps.length > 6 ? " …" : "") : status.total ? "All filled. Turn off Skip recorded readings to review." : "Choose a range with eligible teeth."}</span>`;
      } catch (e) {
        preview.textContent = e.message;
      }
    }
    root.addEventListener("change", (e) => {
      if (e.target.name === "path") draw();
      else update();
    });
    root.addEventListener("input", (e) => {
      if (e.target.type === "number") update();
    });
    root.addEventListener("click", (e) => {
      const node = e.target.closest("[data-action-path]");
      if (!node) return;
      e.preventDefault();
      const row = node.closest(".pp-item"),
        key = row.querySelector("input"),
        what = node.dataset.actionPath;
      if (what === "reverse") {
        const code = key.dataset.item;
        key.dataset.item = code.slice(0, 2) + (code.endsWith("+") ? "-" : "+");
        const title = G.describe(key.dataset.item);
        row.querySelector("span").textContent = title;
        key.setAttribute("aria-label", "Include " + title);
        for (const btn of row.querySelectorAll("button"))
          if (btn !== node)
            btn.setAttribute("aria-label", `Move ${title} ${btn.dataset.actionPath}`);
      } else if (what === "up") row.previousElementSibling?.before(row);
      else row.nextElementSibling?.after(row);
      node.focus({ preventScroll: true });
      update();
    });
    draw();
  }
  function review() {
    const s = ctx.edit(),
      data = G.status(s),
      g = s.guide,
      work = s.work;
    dialog(
      "Review entry path",
      `<div class="wide"><strong>${esc(g.path.name)}</strong> · ${data.total - data.remaining} recorded of ${data.total}
   ${select(
     "target",
     "Go to step",
     data.list.map((step, i) => [
       i,
       `${i + 1}. ${caption(step)} · ${M.name(M.at(work, step.pos.tooth, step.pos.site)?.[step.key])}`,
     ]),
     Math.max(0, data.index),
   )}
   <div class="pp-table"><table><thead><tr><th>Step</th><th>Tooth</th><th>Site</th><th>Reading</th><th>Value</th></tr></thead><tbody>${data.list
     .map((step, i) => {
       const v = M.at(work, step.pos.tooth, step.pos.site)?.[step.key];
       return `<tr><td>${i + 1}</td><td>${step.pos.tooth}</td><td>${step.pos.site}</td><td>${G.label(step.key)}</td><td>${v == null ? "Blank" : M.name(v)}</td></tr>`;
     })
     .join("")}</tbody></table></div></div>`,
      (d) => {
        if (ctx.edit() !== s || s.guide !== g || s.work !== work || !data.list[+d.target])
          throw Error("Choose a current step.");
        apply(s, { ...data.list[+d.target], ended: false });
        return { skipReload: true };
      },
      "Go to step",
      true,
    );
  }
  action("pp-path", open);
  action("pp-review", review);
  action("pp-blank", () => {
    const s = ctx.edit();
    apply(s, G.start(s.work, s.guide, true));
  });
  action("pp-stop", () => apply(ctx.edit(), { guide: null, ended: false }));
  window.enamelPerioPaths = { initialize: (refs) => (ctx = refs), bar };
})();
