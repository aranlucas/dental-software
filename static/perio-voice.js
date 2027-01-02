"use strict";
(() => {
  const M = perioModel,
    C = perioCommands,
    V = window.enamelSpeech;
  const { dialog, check, facts } = workspace;
  const display = (entry) => [
    entry.tooth,
    entry.site || "Tooth",
    C.title(entry.key),
    M.name(entry.before),
    M.name(entry.after),
  ];
  const message = "Use a separate phrase for each navigation command or group of measurements.";
  function open({ initial, current, apply, convention }) {
    if (!V.activeRole() || !current())
      throw Error("Reopen the current draft before using commands.");
    let mic,
      frame = initial,
      changes = [],
      history = [],
      fault = false;
    const exam = initial.work,
      pid = patientId;
    dialog(
      "Perio commands",
      `<div id="vc-root" class="wide">
     <div class="vc-context"><b>${esc(currentPatientLabel(pid))}</b><span>${esc(exam.exam_date)} · Exam #${exam.id} · Draft</span></div>
     <div class="vc-position" aria-live="polite"></div>
     ${initial.guide ? `<div class="pp-preview"><b>${esc(initial.guide.path.name)} · Guided entry</b><span>Say “values” followed by readings to follow the path. The step list below shows the expected measurements.</span><span id="pp-next"></span></div>` : ""}
     ${V.markup()}
     <div class="vc-entry"><label>Chart command<input type="text" maxlength="180" autocorrect="off" spellcheck="false" autocomplete="off" placeholder="Depth 3 2 3"></label><button type="button" data-vc="run">Enter command</button></div>
     <div class="vc-feedback" role="status"></div>
     <div class="vc-tools"><button type="button" data-vc="undo" class="secondary">Undo command</button><button type="button" data-vc="read" class="secondary">Read last entry</button><button type="button" data-vc="ack" class="secondary" hidden>Dismiss rejected phrase</button></div>
     <details class="dict-help"><summary>Command examples and limits</summary>
      ${facts({ "Go to": "Tooth 4, Tooth 12 lingual, Site MB, Next, Previous tooth", Numbers: "Depth 3 2 3, Margin minus one zero two, Junction two, Site grade one, Mobility one, Furcation two", Flags: "Mark bleeding, No plaque, Clear bleeding, Bleeding yes no yes", Control: "Clear site, Undo, Read back, Pause" })}
      <p>${esc(message)} Say up to 12 whole readings at a time. Tooth numbers use Universal 1–32. The first site on a side follows chart order. A site name selects a single point. Missing and skipped teeth are bypassed.</p>
      <p>A single mark, whole-tooth grade or clear stays on the current site. Site grades and lists advance one site per reading. MGJ skips upper lingual sites. Clear site clears only the current measurement. Read back stops listening before speaking. ${esc(convention)}</p>
     </details>
     <p class="vc-total"></p><div class="vc-queue" tabindex="0" aria-label="Proposed readings"></div>
     ${check("vc_review", "I checked every proposed site and value against the exam.", "required")}
     <small>Changes go to the unsaved draft as one undo step. Save the draft separately.</small>
    </div>`,
      () => {
        if (!V.activeRole() || !current() || !root.isConnected)
          throw Error("This draft changed. Close the commands and review the chart.");
        if (mic.active() || fault || input.value.trim() || !verified.checked || !changes.length)
          throw Error("Finish entry, stop listening and review all the readings first.");
        apply(frame);
        mic.dispose();
        return { skipReload: true };
      },
      "Apply readings to draft",
      true,
    );
    const root = $("#vc-root"),
      input = root.querySelector(".vc-entry input"),
      verified = root.querySelector("[name=vc_review]"),
      output = root.querySelector(".vc-queue"),
      feedback = root.querySelector(".vc-feedback"),
      submit = $("#form [type=submit]");
    const control = (name) => root.querySelector(`[data-vc="${name}"]`);
    function available() {
      const on = !!mic?.active();
      input.disabled = on;
      control("run").disabled = on;
      control("undo").disabled = on || !history.length;
      control("read").disabled = on || !history.some((h) => h.changes.length);
      verified.disabled = on || !changes.length || fault || !!input.value.trim();
      submit.disabled = verified.disabled || !verified.checked;
      control("ack").hidden = !fault;
    }
    function renderQueue() {
      verified.checked = false;
      changes = C.difference(exam, frame.work);
      const changed = changes.filter((r) => r.before != null).length;
      root.querySelector(".vc-total").textContent =
        `${changes.length} proposed · ${changed} replacing existing readings`;
      root.querySelector(".vc-position").innerHTML =
        `<b>${esc(frame.ended ? (frame.guide ? "End of path" : "End of chart") : "Tooth " + frame.pos.tooth + " · " + frame.pos.site)}</b><span>${esc(C.title(frame.key))}</span>`;

      if (frame.guide) {
        const upcoming = [];
        let cursor = frame;
        while (!cursor.ended && upcoming.length < 6) {
          upcoming.push(`#${cursor.pos.tooth} ${cursor.pos.site} ${C.title(cursor.key)}`);
          cursor = { ...cursor, ...perioPathModel.next(cursor) };
        }
        root.querySelector("#pp-next").textContent = upcoming.join(" → ") || "End of path";
      }
      output.innerHTML = changes.length
        ? `<table><thead><tr>${["Tooth", "Site", "Reading", "Before", "Draft"].map((l) => `<th>${l}</th>`).join("")}</tr></thead><tbody>${changes
            .map(
              (r) =>
                `<tr${r.before != null ? ' class="vc-replace"' : ""}>${display(r)
                  .map((item) => `<td>${esc(item)}</td>`)
                  .join("")}</tr>`,
            )
            .join("")}</tbody></table>`
        : `<p>Pending measurements will appear here.</p>`;
      available();
    }
    function showFeedback(text, isFault = false) {
      fault = isFault;
      feedback.textContent = text;
      feedback.classList.toggle("vc-error", isFault);
      available();
    }
    function undo() {
      const prior = history.pop();
      if (prior) frame = prior.before;
      showFeedback(prior ? `Removed “${prior.text}”.` : "No earlier phrase.");
      renderQueue();
    }
    function read() {
      const last = history.findLast((h) => h.changes.length);
      if (!last) return showFeedback("There are no readings to repeat.");
      const description = last.changes
        .map(
          (r) =>
            `Tooth ${r.tooth}, ${[...r.site].join(" ")}, ${C.title(r.key)}, ${r.after == null ? "clear" : M.name(r.after)}`,
        )
        .join(". ");
      mic.read(description);
      showFeedback(description);
    }
    function enter(text) {
      if (!current()) return mic.dispose();
      try {
        const r = C.input(frame, text);
        if (r.action === "pause") {
          mic.stop();
          return;
        }
        if (r.action === "undo") return undo();
        if (r.action === "read") return read();
        if (history.length >= 400)
          throw Error("Review and apply this batch before adding more commands.");
        history.push({ before: frame, text, changes: r.changes });
        frame = r.next;
        showFeedback(
          `“${text}” · ${r.changes.length ? r.changes.map((r) => `#${r.tooth} ${r.site} ${C.title(r.key)} ${r.after === null ? "cleared" : M.name(r.after)}`).join(" · ") : "Cursor updated"}`,
        );
        renderQueue();
        const recent = r.changes.at(-1);
        if (recent) {
          const index = changes.findIndex(
            (r) => r.tooth === recent.tooth && r.site === recent.site && r.key === recent.key,
          );
          const row = output.querySelectorAll("tbody tr")[index];
          if (row)
            output.scrollTop = Math.max(0, row.offsetTop + row.offsetHeight - output.clientHeight);
        }
      } catch (e) {
        mic.stop();
        verified.checked = false;
        showFeedback(`Rejected “${text.slice(0, 180)}”. ${e.message}`, true);
      }
    }
    function submitText() {
      const value = input.value.trim();
      if (!value) return;
      input.value = "";
      enter(value);
      input.focus({ preventScroll: true });
    }
    mic = V.bind(root, {
      current,
      phrase: enter,
      change: (on) => {
        if (on) verified.checked = false;
        available();
      },
      close: (changed) => {
        if (changed && window.enamelStaff)
          notify("The chart changed. Unsaved commands were discarded. Reopen the current exam.");
        if (root.isConnected) {
          submit.disabled = false;
          root.remove();
          if ($("#dialog").open) $("#dialog").close();
        }
      },
    });
    input.addEventListener("input", () => {
      verified.checked = false;
      available();
    });
    input.addEventListener("keydown", (event) => {
      if (!event.isComposing && event.key === "Enter") {
        event.preventDefault();
        submitText();
      }
    });
    control("run").addEventListener("click", submitText);
    control("undo").addEventListener("click", undo);
    control("read").addEventListener("click", read);
    control("ack").addEventListener("click", () =>
      showFeedback("Rejected phrase discarded. Check the current site."),
    );
    verified.addEventListener("change", available);
    showFeedback(message);
    renderQueue();
    input.focus({ preventScroll: true });
  }
  function currentPatientLabel(id) {
    const p = patient(id);
    return `${p.name} · #${id} · DOB ${p.dob || "unrecorded"}`;
  }
  window.enamelPerioVoice = { open };
})();
