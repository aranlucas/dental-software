"use strict";
(() => {
  const {
    button: b,
    dialog,
    action,
    role,
    select,
    requestId,
    confirm,
    facts,
    notice,
    paper,
  } = workspace;
  const M = toothNumbering,
    options = Object.entries(M.systems);
  const allowed = () => role("admin", "clinician", "read_only");
  const persisted = () => state.my_tooth_numbering || { id: null, system: "universal" };
  const system = () => session || persisted().system;
  const title = () => M.systems[system()];
  const code = (t) => M.convert(t, system()) || `U ${t}`;
  const full = (t) =>
    system() === "universal" || !M.convert(t, system())
      ? `Tooth ${t}`
      : `${title()} ${code(t)} · Universal ${t}`;
  const summary = (t) =>
    system() === "universal" || !M.convert(t, system()) ? "" : ` · ${title()} ${code(t)}`;
  const report = (t) =>
    system() === "universal"
      ? `#${t}`
      : M.describe(t)
        ? `${title()} ${code(t)} (Universal ${t})`
        : `Universal ${t}`;
  const here = () => allowed() && current();
  let session = null,
    liveChart = false;
  window.addEventListener("enamel-logout", () => {
    session = null;
  });
  function chart(renderer) {
    liveChart = true;
    try {
      return renderer();
    } finally {
      liveChart = false;
    }
  }
  function controls(lookup = true) {
    if (!here()) return "";
    const note =
      system() === "universal"
        ? ""
        : `<span class="nt-message">${esc(title())} labels · Forms, stored teeth and claims use Universal.</span>`;
    return `<div class="nt-controls">${b("Labels · " + title(), "nt-choose")}${lookup ? b("Look up tooth", "nt-open") : ""}${b("Numbering key", "nt-key")}${lookup ? window.enamelModel?.open(chartTooth) || "" : ""}${note}</div>`;
  }
  function crosswalk(t) {
    if (!here() || system() === "universal") return "";
    return M.describe(t)
      ? `<div class="nt-current"><span>${esc(title())}</span><b>${esc(code(t))}</b><span>Universal</span><b>${esc(t)}</b></div>`
      : notice("Additional tooth · Universal reference only");
  }
  function range(text, primary) {
    return `<section><h3>${esc(text)}</h3>${table(
      ["Region", "Universal", "FDI", "Palmer", "Haderup"],
      M.entries
        .filter((x) => x.primary === primary)
        .map((x) =>
          row([esc(toothInfo(x.universal).name), ...options.map(([k]) => `<b>${esc(x[k])}</b>`)]),
        ),
    )}</section>`;
  }
  action("nt-key", () => {
    if (!here()) return;
    const intro =
      "Patient’s right and left. Read codes with their named system. Supernumerary teeth retain their Universal IDs and have no direct conversion here.";
    paper(
      "Tooth numbering key",
      `<article class="nt-key"><h2>Dental numbering key</h2><p>${esc(intro)}</p>${range("Permanent teeth", false)}${range("Primary teeth", true)}</article>`,
    );
  });
  const hints = {
    universal: "Permanent 1–32, primary A–T. Additional teeth use 51–82 or AS–TS.",
    fdi: "FDI uses a quadrant followed by the position from the center. For example, 11 is Universal 8. FDI 51 is the primary tooth E.",
    palmer:
      "Alphanumeric Palmer uses UR, UL, LL or LR, then 1–8 for permanent teeth or A–E for primary. UR1 is Universal 8.",
    haderup:
      "Use + for upper and − for lower. Put it after the number on the patient’s right and before on the left. Primary numbers start with zero. 1+ is Universal 8.",
  };
  const examples = ["3", "8", "18", "25", "E", "K"];
  function preview(which) {
    return `<p>${esc(hints[which])}</p><div class="nt-examples">${examples.map((t) => `<div><b>${esc(M.convert(t, which))}</b><small>Universal ${esc(t)}</small></div>`).join("")}</div>`;
  }
  action("nt-choose", () => {
    if (!here()) return;
    const pref = persisted(),
      request_id = requestId(),
      canSave = role("admin", "clinician");
    dialog(
      "Tooth labels",
      `<div class="wide nt-choice">${select("system", "Display system", options, system())}<div id="nt-example" aria-live="polite"></div></div>
      <div class="wide">${notice("Applies to the live tooth chart and Quick chart, with an extra reference on periodontal measurements. Check both numbers before entry. Chart annotations, reports, text inputs and insurance files retain Universal IDs.")}</div>
      <div class="wide">${
        canSave
          ? select(
              "duration",
              "Remember this choice",
              [
                ["session", "Until sign-out"],
                ["staff", "My default on this and other devices"],
              ],
              "session",
            )
          : notice("This choice lasts until sign-out.")
      }</div>
      ${confirm("I checked the examples and the Universal record IDs.")}`,
      async (d) => {
        const which = d.system;
        if (!Object.hasOwn(M.systems, which) || !d.confirm)
          throw Error("Review the selected tooth labels.");
        if (canSave && d.duration === "staff") {
          const epoch = window.enamelSessionEpoch;
          if (pref.system !== which)
            await api("tooth-numbering", {
              system: which,
              last_id: pref.id,
              confirm: true,
              request_id,
            });
          if (epoch === window.enamelSessionEpoch) session = null;
          return;
        }
        session = which;
        render();
        return { skipReload: true };
      },
      "Apply labels",
    );
    const form = $("#form").elements,
      host = $("#nt-example");
    function show() {
      host.innerHTML = preview(form.system.value);
      form.confirm.checked = false;
    }
    form.system.addEventListener("change", show);
    form.duration?.addEventListener("change", show);
    show();
  });
  action("nt-open", () => {
    if (!here() || !$("#chart-workspace")) return;
    dialog(
      "Look up a tooth",
      `<div class="wide nt-choice">${select("notation", "Numbering used by the source", options, system())}
       ${field("site", "Tooth code", "text", "", "required maxlength=6 autocomplete=off spellcheck=false autocapitalize=characters")}
       <small id="nt-hint"></small><div id="nt-result" aria-live="polite"></div></div>
       ${confirm("I checked the tooth name, side and Universal ID.")}`,
      (d) => {
        const site = M.parse(d.notation, d.site);
        if (!site || !d.confirm) throw Error("Verify the code and source numbering system.");
        if (!$("#chart-workspace")) throw Error("Reopen the tooth chart.");
        act("tooth-select:" + site);
        return { skipReload: true };
      },
      "Show on chart",
    );
    const f = $("#form").elements,
      result = $("#nt-result");
    function update() {
      f.confirm.checked = false;
      const name = f.notation.value;
      $("#nt-hint").textContent = hints[name];
      const u = M.parse(name, f.site.value);
      f.confirm.disabled = !u;
      if (!u) {
        result.innerHTML = f.site.value
          ? notice("No tooth matches in this system. Verify the code and numbering source.")
          : "";
        return;
      }
      const t = toothInfo(u),
        d = M.describe(u);
      result.innerHTML = `<div class="nt-site"><strong>${esc(t.name)}</strong><p>${esc(current().name)} · #${patientId}${d ? " · " + (t.right ? "Patient’s right" : "Patient’s left") : ""}</p>
            ${d ? facts(Object.fromEntries(options.map(([k, n]) => [n, d[k]]))) : notice("Additional Universal tooth only. No arch position is inferred.")}</div>`;
    }
    f.notation.addEventListener("change", () => {
      f.site.value = "";
      update();
      f.site.focus();
    });
    f.site.addEventListener("input", update);
    update();
    f.site.focus();
  });
  window.enamelNotation = {
    controls,
    crosswalk,
    code,
    full,
    summary,
    report,
    chart,
    title,
    system,
    chartTitle: () => (liveChart ? title() : "Universal"),
    chartCode: (t) => (liveChart ? code(t) : String(t)),
    chartExtra: (t) => (liveChart ? summary(t) : ""),
  };
})();
