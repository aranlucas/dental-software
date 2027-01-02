"use strict";
(() => {
  const {
    role,
    section,
    action,
    go,
    button: b,
    actions,
    dialog,
    confirm,
    check,
    select,
    facts,
    notice,
    note,
    requestId,
    remote,
  } = workspace;
  const title = "Insurance cards";
  const allowed = () =>
    role("admin", "billing") && !state.my_permissions?.blocked?.some((x) => x.key === "insurance");
  const manager = () => role("admin");
  const names = {
    active: "Released",
    unreleased: "Not released",
    withdrawn: "Withdrawn",
    expired: "Expired",
    changed: "Review changes",
  };
  const reasons = {
    replaced: "Replaced card",
    incorrect: "Incorrect file",
    consent: "Access withdrawn",
    closed: "Review complete",
  };
  const target = (t) => `${t.scope === "submission" ? "Submission" : "Enrollment"} #${t.id}`;
  const masked = (t) => (String(t.member || "").length > 4 ? "••••" + t.member.slice(-4) : "••••");
  const shown = (t) => `${t.carrier}${t.plan ? " · " + t.plan : ""}`;
  const dates = (t) =>
    t.scope === "submission"
      ? "While this submission is pending"
      : `Coverage from ${t.effective_date}${t.end_date ? " to " + t.end_date : ""}`;
  const ref = (t) => ({
    scope: t.scope,
    target_id: t.id,
    patient_id: patientId,
    target_stamp: t.stamp,
    previous_id: t.latest_id,
  });
  const request = (t, side) => ({
    scope: t.scope,
    target_id: t.id,
    patient_id: patientId,
    release_id: t.latest_id,
    side,
  });
  const source = (d, id) => d.documents.find((f) => f.id === Number(id));
  let board = null,
    view = null,
    fileUrl = null,
    sequence = 0;
  function list(d) {
    if (!allowed() || d.patient.patient_id !== patientId) return "";
    board = d;
    const body = d.targets.length
      ? d.targets
          .map((t, i) => {
            const active = t.status === "active";
            const files = t.files
              .map((f) =>
                f.media_type === "application/pdf"
                  ? f.side === "front"
                    ? "Front or complete PDF"
                    : "Back PDF"
                  : f.side === "front"
                    ? "Front image"
                    : "Back image",
              )
              .join(" · ");
            const actionsFor = actions(
              active ? b("View card", "ic-view:" + i, "") : "",
              manager() && t.ready
                ? b(
                    t.latest_id && t.status !== "withdrawn" ? "Replace release" : "Release card",
                    "ic-release:" + i,
                  )
                : "",
              manager() && t.latest_id && t.status !== "withdrawn"
                ? b("Withdraw access", "ic-stop:" + i)
                : "",
              t.scope === "submission" ? b("Coverage intake", "ic-intake") : "",
            );
            return `<article class="ic-item"><div class="ic-info"><div class="ic-kicker">${esc(target(t))} · Priority ${t.priority}</div><h3>${esc(shown(t))}</h3><p>${esc(t.subscriber)} · ${esc(masked(t))} · ${esc(dates(t))}</p><p class="ic-state ${active ? "is-active" : ""}">${esc(names[t.status])}${active ? " through " + esc(t.through) + " · " + esc(files) : ""}</p>${t.ready ? "" : notice("Review the chart and file the submitted card sides under Insurance first.")}</div>${actionsFor}</article>`;
          })
          .join("")
      : notice("This patient has no enrollment or pending submission with card files.");
    const history = d.history?.length
      ? panel(
          "Release history",
          table(
            ["Date", "For", "Decision", "Files", "Administrator"],
            [...d.history]
              .reverse()
              .map((r) =>
                row([
                  esc(new Date(r.created_at).toLocaleString()),
                  `${r.scope === "submission" ? "Submission" : "Enrollment"} #${r.target_id}`,
                  r.action === "withdraw"
                    ? "Withdrawn · " + esc(reasons[r.reason])
                    : "Released through " + esc(r.through),
                  esc((r.files || []).map((f) => `${f.side} #${f.document_id}`).join(" · ") || "—"),
                  esc(r.recorded_by.name),
                ]),
              ),
          ),
        )
      : "";
    return `<div class="ic-grid">${body}</div>${history}`;
  }
  function draw() {
    board = null;
    return `<div id="ic-work">${toolbar(title, current() ? esc(current().name) + " · #" + patientId : "Choose a patient", actions(b("Coverage intake", "ic-intake"), manager() ? b("Chart documents", "ic-docs") : "", b("Refresh", "refresh")))}
    ${notice(manager() ? "Release only reviewed Insurance documents to billing. A release for a pending submission ends when staff resolve it. Select an enrollment for ongoing access." : "Only approved cards for this patient are available. Contact an administrator to request or renew access.")}
    ${current() ? remote("insurance-cards/board", list, { patient_id: patientId }) : ""}</div>`;
  }
  function selected(i) {
    if (
      !allowed() ||
      !board ||
      !$("#ic-work") ||
      board.patient.patient_id !== patientId ||
      !board.targets[i]
    )
      throw Error("Refresh the insurance card list.");
    return board.targets[i];
  }
  function description(t) {
    return `<div class="wide">${facts({ Patient: `${current().name} · #${patientId}`, Coverage: target(t), Plan: shown(t), Subscriber: t.subscriber, "Member ID": t.member, Period: dates(t) })}</div>`;
  }
  action("ic-intake", () => go("Schedule", "Coverage intake"));
  action("ic-docs", () => go("Imaging", "Documents"));
  action("ic-go", (id) => go("Account", title, Number(id) || patientId));
  function link(doc) {
    return `<a href="/api/documents/${doc.id}/file" data-document="${doc.id}" data-filename="insurance-${doc.id}.${doc.media_type === "application/pdf" ? "pdf" : doc.media_type === "image/png" ? "png" : "jpg"}" download>Save original #${doc.id}</a>`;
  }
  action("ic-release", (i) => {
    if (!manager()) return;
    const t = selected(i),
      sourceBoard = board,
      request_id = requestId(),
      body = ref(t);
    const choose = (side, title) => {
      const docs = sourceBoard.documents.filter(
        (doc) => t.scope === "enrollment" || t.suggested[side] === doc.id,
      );
      const options = [
        ["", side === "front" ? "Choose a document" : "No separate back"],
        ...docs.map((doc) => [doc.id, `#${doc.id} · ${doc.name} · v${doc.revision}`]),
      ];
      return `<div>${select(side, title, options, t.suggested[side], side === "front" ? "required" : "")}<div id="ic-source-${side}" class="ic-source"></div></div>`;
    };
    if (
      !sourceBoard.documents.length ||
      (t.scope === "submission" && !source(sourceBoard, t.suggested.front))
    ) {
      return dialog(
        "No matching card documents",
        description(t) +
          note(
            "File a PNG, JPEG or PDF up to 5 MiB in the Insurance category. For a submission, file its specific card images through File intake.",
          ),
        () => ({ skipReload: true }),
        "Done",
      );
    }
    const label =
      t.scope === "submission"
        ? "This access ends when staff resolve the submission or the date passes. Approve any ongoing use separately."
        : "This replaces any earlier release for the enrollment. Changes to the patient’s identity, enrollment or card files require a new review.";
    dialog(
      "Release insurance card",
      description(t) +
        note(
          "Review the complete originals for this patient. Billing staff with access can open both approved sides, including any embedded information. Avoid unrelated material. " +
            label,
        ) +
        `<div class="wide" id="ic-source">${choose("front", "Front or complete file")}${choose("back", "Back file")}${field("through", "Release through", "date", dayOffset(sourceBoard.today, t.scope === "submission" ? 7 : 30), `required min="${sourceBoard.today}" max="${dayOffset(sourceBoard.today, 366)}"`)}</div>` +
        `<div class="wide">${check("reviewed", "I reviewed the original files and confirmed these are the right insurance card sides.", "required")}</div>` +
        confirm("Authorize this limited release to billing."),
      (data) => {
        const chosen = (side) => {
          if (!data[side]) return null;
          const file = source(sourceBoard, data[side]);
          if (!file) throw Error("Reopen the current list of card files.");
          return { document_id: file.id, revision: file.revision };
        };
        if (data.front === data.back) throw Error("Choose a separate file for the back.");
        return api("insurance-cards/sign", {
          ...body,
          action: "release",
          front: chosen("front"),
          back: chosen("back"),
          through: data.through,
          reviewed: !!data.reviewed,
          confirm: !!data.confirm,
          request_id,
        });
      },
      "Authorize billing access",
      true,
    );
    const inputs = $("#form").elements;
    const update = () => {
      inputs.reviewed.checked = inputs.confirm.checked = false;
      for (const side of ["front", "back"]) {
        const file = source(sourceBoard, inputs[side].value);
        $("#ic-source-" + side).innerHTML = file ? link(file) : "";
      }
    };
    $("#ic-source").addEventListener("input", update);
    update();
  });
  action("ic-stop", (i) => {
    if (!manager()) return;
    const t = selected(i),
      request_id = requestId(),
      input = ref(t);
    dialog(
      "Withdraw billing access",
      description(t) +
        note(
          "This stops new opens of this release. Copies already saved outside Enamel are unaffected. The originals remain in the chart.",
        ) +
        `<div class="wide">${select("reason", "Reason for withdrawal", Object.entries(reasons))}</div>` +
        confirm("Withdraw this card release now."),
      (d) =>
        api("insurance-cards/sign", {
          ...input,
          request_id,
          action: "withdraw",
          confirm: !!d.confirm,
          reason: d.reason,
        }),
      "Withdraw release",
    );
  });
  function clearImage() {
    sequence++;
    if (fileUrl) URL.revokeObjectURL(fileUrl);
    fileUrl = null;
    if (view?.isConnected) view.replaceChildren();
  }
  function end() {
    clearImage();
    view = null;
  }
  function logout() {
    end();
    board = null;
  }
  window.addEventListener("enamel-logout", logout);
  window.addEventListener("pagehide", logout);
  $("#dialog").addEventListener("close", () => {
    if (!$("#dialog").open) end();
  });
  document.addEventListener("visibilitychange", () => {
    if (document.hidden && view) clearImage();
  });
  function mountImage(image, side) {
    const root = view;
    const area = document.createElement("div");
    area.className = "ic-scroll";
    const buttons = document.createElement("div");
    buttons.className = "ic-controls";
    let scale = 1,
      turn = 0;
    function layout() {
      const rotated = turn % 2;
      const w = image.naturalWidth,
        h = image.naturalHeight;
      const unit =
        scale *
        Math.min(
          (area.clientWidth - 16) / (rotated ? h : w),
          Math.min(window.innerHeight * 0.38, 390) / (rotated ? w : h),
        );
      const width = unit * w,
        height = unit * h;
      image.style.width = width + "px";
      image.style.height = height + "px";
      image.style.transform = `translate(-50%,-50%) rotate(${turn * 90}deg)`;
      frame.style.width = (rotated ? height : width) + "px";
      frame.style.height = (rotated ? width : height) + "px";
      status.textContent = Math.round(scale * 100) + "%";
    }
    const status = document.createElement("span"),
      frame = document.createElement("div");
    frame.className = "ic-frame";
    for (const [title, fn] of [
      [
        "Zoom out",
        () => {
          scale = Math.max(1, scale - 0.5);
        },
      ],
      [
        "Zoom in",
        () => {
          scale = Math.min(4, scale + 0.5);
        },
      ],
      [
        "Rotate",
        () => {
          turn = (turn + 1) % 4;
        },
      ],
      [
        "Fit",
        () => {
          scale = 1;
          turn = 0;
        },
      ],
    ]) {
      const button = document.createElement("button");
      button.type = "button";
      button.className = "secondary";
      button.textContent = title;
      button.onclick = () => {
        fn();
        layout();
      };
      buttons.append(button);
    }
    buttons.append(status);
    image.alt = side === "front" ? "Front or complete card" : "Back of card";
    frame.append(image);
    area.append(frame);
    const caption = document.createElement("span");
    caption.className = "ic-caption";
    caption.textContent = (side === "front" ? "Front" : "Back") + " · " + current().name;
    buttons.prepend(caption);
    root.replaceChildren(buttons, area);
    layout();
    root.scrollIntoView({ block: "nearest" });
  }
  action("ic-view", (i) => {
    const t = selected(i);
    if (t.status !== "active") throw Error("Refresh this card before opening.");
    end();
    const choices = t.files.map((f) =>
      b(
        `${f.media_type === "application/pdf" ? "Save" : "Open"} ${f.side === "front" ? "front" : "back"} ${f.media_type === "application/pdf" ? "PDF" : "image"}`,
        `ic-open:${i}:${f.side}`,
      ),
    );
    dialog(
      "Approved insurance card",
      `<div class="wide ic-context"><strong>${esc(current().name)} · #${patientId}</strong><span>${esc(shown(t))} · ${esc(masked(t))}</span><small>${esc(target(t))} · Released through ${esc(t.through)}${t.files.some((x) => x.media_type === "application/pdf") ? " · Save PDFs only to a protected location." : ""}</small></div>` +
        `<div class="wide">${actions(...choices, b("Clear image", "ic-hide"))}</div><div class="wide" id="ic-viewer" role="status"></div>`,
      () => ({ skipReload: true }),
      "Done",
      true,
    );
    view = $("#ic-viewer");
    view.dataset.icRelease = String(t.latest_id);
  });
  action("ic-hide", clearImage);
  action("ic-open", async (i, side) => {
    const t = selected(i),
      file = t.files.find((x) => x.side === side);
    if (!file || !view?.isConnected || view.dataset.icRelease !== String(t.latest_id))
      throw Error("Refresh the card and try again.");
    clearImage();
    const key = sequence,
      epoch = window.enamelSessionEpoch,
      root = view,
      pid = patientId;
    const live = () =>
      epoch === window.enamelSessionEpoch &&
      key === sequence &&
      view === root &&
      root.isConnected &&
      $("#dialog").open &&
      patientId === pid;
    const pdf = file.media_type === "application/pdf",
      body = request(t, side);
    root.textContent = "Checking the current release…";
    try {
      if (pdf && window.__TAURI__?.core?.invoke) {
        const path = await window.__TAURI__.core.invoke("save_insurance_card", {
          body,
          sessionToken: window.enamelSessionToken || null,
        });
        if (live()) root.textContent = path ? "Card PDF saved." : "Save cancelled.";
        return;
      }
      const res = await fetch("/api/insurance-cards/open", {
        method: "POST",
        cache: "no-store",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(body),
      });
      if (!res.ok) throw await responseError(res);
      const blob = await res.blob();
      if (!live()) return;
      if (blob.type !== file.media_type || blob.size !== file.byte_count)
        throw Error("The file changed. Review the current card.");
      if (pdf) {
        const link = document.createElement("a");
        link.href = URL.createObjectURL(blob);
        link.download = `enamel-insurance-${side}.pdf`;
        try {
          link.click();
        } finally {
          setTimeout(() => URL.revokeObjectURL(link.href), 2000);
        }
        root.textContent = "PDF download prepared.";
      } else {
        const image = new Image();
        image.src = fileUrl = URL.createObjectURL(blob);
        await image.decode();
        if (live()) mountImage(image, side);
      }
    } catch (e) {
      if (live()) {
        clearImage();
        root.textContent =
          typeof e === "string" ? e : e.message || "Unable to read the released card.";
      }
    }
  });
  section("Account", "Ledger & insurance", title, draw, allowed);
})();
