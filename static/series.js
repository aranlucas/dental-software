"use strict";
(() => {
  const {
    role,
    records: rows,
    byId: get,
    section,
    button: b,
    action,
    go,
    dialog,
    select,
    paper,
    actions,
    confirm,
    check,
    note,
    notice,
    requestId,
    summary,
  } = workspace;
  const canSee = () => role("admin", "clinician", "read_only"),
    canWrite = () => role("admin", "clinician");
  const imageDoc = (d) => ["image/png", "image/jpeg"].includes(d?.media_type);
  const documentDay = (d) => {
    if (d.service_date) return d.service_date;
    const local = new Date(d.created_at);
    return [
      local.getFullYear(),
      String(local.getMonth() + 1).padStart(2, "0"),
      String(local.getDate()).padStart(2, "0"),
    ].join("-");
  };
  const images = () => related("documents").filter(imageDoc);
  const documentFor = (id) => related("documents").find((d) => d.id === +id);
  // Fetch protected originals only while they are in view. URLs belong to
  // one patient and session and never enter a report or serialized state.
  const cache = new Map();
  let owner = null,
    version = 0;
  function selectPatient(pid) {
    if (pid === owner) return;
    window.dispatchEvent(new Event("enamel-image-context"));
    for (const entry of cache.values()) {
      entry.controller.abort();
      if (entry.url) URL.revokeObjectURL(entry.url);
    }
    cache.clear();
    owner = pid;
    version++;
  }
  function trim() {
    if (cache.size <= 24) return;
    const active = new Set(
      [...document.querySelectorAll("img[data-enamel-image]")].map((n) =>
        Number(n.dataset.enamelImage),
      ),
    );
    for (const [id, item] of cache) {
      if (cache.size <= 24) return;
      if (item.url && !active.has(id)) {
        URL.revokeObjectURL(item.url);
        cache.delete(id);
      }
    }
  }
  async function source(d) {
    if (
      !window.enamelStaff ||
      !d ||
      d.patient_id !== patientId ||
      !imageDoc(d) ||
      !documentFor(d.id)
    )
      throw Error("Select an image for this patient.");
    selectPatient(patientId);
    const key = d.id,
      prior = cache.get(key),
      generation = version;
    if (prior) {
      cache.delete(key);
      cache.set(key, prior);
      return prior.pending;
    }
    trim();
    const entry = { controller: new AbortController() };
    entry.pending = (async () => {
      try {
        const response = await fetch(`/api/documents/${key}/file`, {
          signal: entry.controller.signal,
        });
        if (!response.ok) throw Error("Unable to open the original file.");
        const blob = await response.blob();
        if (generation !== version || patientId !== d.patient_id)
          throw Error("Patient selection changed.");
        entry.url = URL.createObjectURL(blob);
        return entry.url;
      } catch (error) {
        if (cache.get(key) === entry) cache.delete(key);
        throw error;
      }
    })();
    cache.set(key, entry);
    return entry.pending;
  }
  async function preview(node) {
    if (!node.isConnected) return;
    const id = Number(node.dataset.enamelImage),
      d = documentFor(id);
    try {
      const url = await source(d);
      if (
        node.isConnected &&
        patientId === d.patient_id &&
        Number(node.dataset.enamelImage) === id
      ) {
        node.src = url;
        await node.decode();
      }
    } catch {
      if (node.isConnected) {
        node.classList.add("im-unavailable");
        node.alt = "Preview unavailable · " + node.alt;
      }
    }
  }
  const seen = new IntersectionObserver(
    (entries) => {
      entries.forEach((entry) => {
        if (entry.isIntersecting) {
          seen.unobserve(entry.target);
          preview(entry.target);
        }
      });
    },
    { rootMargin: "200px" },
  );
  function watch(node, adding) {
    if (node.nodeType !== 1) return;
    const apply = (el) => {
      if (!adding) seen.unobserve(el);
      else if (el.closest("#work-paper")) void preview(el);
      else seen.observe(el);
    };
    if (node.matches("img[data-enamel-image]")) apply(node);
    node.querySelectorAll("img[data-enamel-image]").forEach(apply);
  }
  new MutationObserver((changes) =>
    changes.forEach((m) => {
      m.removedNodes.forEach((node) => watch(node, false));
      m.addedNodes.forEach((node) => watch(node, true));
    }),
  ).observe(document.body, { subtree: true, childList: true });
  window.enamelImages = { source, selectPatient };
  window.addEventListener("enamel-logout", () => selectPatient(null));
  const readFile = (f) =>
    new Promise((resolve, reject) => {
      const r = new FileReader();
      r.onload = () => resolve(r.result.split(",")[1]);
      r.onerror = r.onabort = () => reject(Error("Unable to read " + f.name));
      r.readAsDataURL(f);
    });
  function upload() {
    const key = requestId(),
      epoch = window.enamelSessionEpoch,
      pid = patientId;
    dialog(
      "Import documents",
      note(
        `${current().name} · Up to 24 PNG, JPEG or PDF files, 5 MB combined. Original files remain unchanged.`,
      ) +
        `<label class="wide">Choose files<input id="im-files" type="file" multiple required accept="image/png,image/jpeg,application/pdf"></label>` +
        field(
          "service_date",
          "Document date",
          "date",
          localDate(),
          `required max="${localDate()}"`,
        ) +
        field("category", "Default category", "text", "Images", 'maxlength="80" required') +
        '<div id="im-list" class="wide"></div>' +
        check("allow", "Keep separate copies of duplicate files.") +
        confirm("I reviewed each file and its assignment to this fictional patient."),
      async (data) => {
        const files = [...$("#im-files").files];
        if (
          !files.length ||
          files.length > 24 ||
          files.reduce((n, f) => n + f.size, 0) > 5 * 1024 * 1024
        )
          throw Error("Select 1–24 files totaling up to 5 MB.");
        const documents = await Promise.all(
          files.map(async (f, i) => ({
            name: data["title_" + i],
            category: data["type_" + i].trim() || data.category,
            tooth: data["tooth_" + i],
            note: data["note_" + i],
            media_type: f.type,
            content_base64: await readFile(f),
          })),
        );
        if (epoch !== window.enamelSessionEpoch || pid !== patientId)
          throw Error("Reopen import for the current patient.");
        return api("care/images/import", {
          request_id: key,
          patient_id: pid,
          service_date: data.service_date,
          allow_duplicates: !!data.allow,
          files: documents,
        });
      },
      "Import batch",
      true,
    );
    const picker = $("#im-files");
    picker.addEventListener("change", () => {
      const files = [...picker.files],
        size = files.reduce((sum, f) => sum + f.size, 0);
      $("#im-list").innerHTML =
        files.length > 24 || size > 5 * 1024 * 1024
          ? notice("Reduce this batch to 24 files or fewer and 5 MB total.")
          : notice(`${files.length} files · ${(size / 1024).toFixed(1)} KB`) +
            files
              .map(
                (f, i) =>
                  `<div class="im-file">${field("title_" + i, "Document " + (i + 1), "text", f.name, 'required maxlength="256"')}${field("type_" + i, "Category", "text", "", 'placeholder="Use default" maxlength="80"')}${field("tooth_" + i, "Tooth", "text", "", 'maxlength="2"')}${field("note_" + i, "Note", "text")}</div>`,
              )
              .join("");
    });
  }
  action("im-files", upload);
  const thumb = (d, cls = "") =>
    d ? `<img class="${cls}" data-enamel-image="${d.id}" alt="${esc(d.name)}">` : "";
  let search = "",
    kind = "",
    tooth = "",
    since = "",
    until = "",
    docPatient = null;
  function documents() {
    if (!current()) return notice("Choose a patient to open documents.");
    if (patientId !== docPatient) {
      search = kind = tooth = since = until = "";
      docPatient = patientId;
    }
    const all = related("documents").toReversed(),
      batch = related("image_imports");
    const matched = all.filter((d) => {
      const day = documentDay(d);
      return (
        (!since || day >= since) &&
        (!until || day <= until) &&
        (!kind || d.media_type === kind) &&
        (!tooth || d.tooth === tooth) &&
        [d.name, d.category, d.note].join(" ").toLowerCase().includes(search.toLowerCase())
      );
    });
    const list = matched.map((d) =>
      row([
        imageDoc(d)
          ? thumb(d, "im-thumb")
          : badge(d.media_type === "application/dicom" ? "DICOM" : "PDF"),
        `<b>${esc(d.name)}</b><small>${esc(d.category)} · #${d.id} · Rev ${d.revision || 1}</small><small>${esc(d.note)}</small>`,
        esc(d.tooth || "—"),
        esc(documentDay(d)),
        actions(
          imageDoc(d) ? btn("View image", `image-view:${d.id}`, "secondary") : "",
          imageDoc(d) ? b("Measure", "ov-open:" + d.id) : "",
          canWrite() ? btn("Metadata", `document-meta:${d.id}`, "secondary") : "",
          `<a data-document="${d.id}" href="/api/documents/${d.id}/file" data-filename="${esc(d.name)}">Original</a>`,
        ),
      ]),
    );
    return (
      toolbar(
        "Document register",
        `${esc(current().name)} · ${matched.length} of ${all.length} files`,
        actions(
          window.enamelCamera?.button(),
          canWrite() ? b("Import documents", "im-files", "") : "",
        ),
      ) +
      `<div class="rcm-filters">${field("im_query", "Search names, categories and notes", "search", search)}${select(
        "im_type",
        "File type",
        [
          ["", "All files"],
          ["image/png", "PNG"],
          ["image/jpeg", "JPEG"],
          ["application/pdf", "PDF"],
          ["application/dicom", "DICOM"],
        ],
        kind,
      )}${field("im_tooth", "Tooth", "text", tooth)}${field("im_since", "From", "date", since)}${field("im_until", "Through", "date", until)}${b("Find files", "im-search")}${b("Clear", "im-clear")}</div>` +
      panel(
        "Original files",
        table(["Preview", "Name / notes", "Tooth", "Document date", ""], list),
      ) +
      (batch.length
        ? panel(
            "Import history",
            table(
              ["When", "Staff", "Files", "Size", ""],
              batch
                .toReversed()
                .map((x) =>
                  row([
                    esc(date(x.created_at)),
                    esc(x.recorded_by?.name),
                    String(x.document_ids.length),
                    `${(x.byte_count / 1024).toFixed(0)} KB`,
                    canWrite() && x.document_ids.some((id) => imageDoc(documentFor(id)))
                      ? b("Make series", `im-batch:${x.id}`)
                      : "",
                  ]),
                ),
            ),
          )
        : "")
    );
  }
  section("Imaging", "Gallery", "Documents", documents, canSee);
  action("im-search", () => {
    const value = (k) => $("#content [name=im_" + k + "]").value.trim();
    if (value("since") && value("until") && value("since") > value("until"))
      throw Error("Choose dates in chronological order.");
    search = value("query");
    since = value("since");
    until = value("until");
    kind = value("type");
    tooth = value("tooth").toUpperCase();
    render();
  });
  action("im-clear", () => {
    docPatient = null;
    render();
  });
  const latest = (items) => {
    const replaced = new Set(items.map((t) => t.previous_id));
    return items.filter((t) => !replaced.has(t.id)).toReversed();
  };
  const presets = [
    {
      title: "Four bitewings",
      columns: 4,
      labels: ["Right posterior", "Right anterior", "Left anterior", "Left posterior"],
    },
    { title: "Two views", columns: 2, labels: ["Right", "Left"] },
    {
      title: "Full series · 18 views",
      columns: 6,
      labels: Array.from({ length: 18 }, (_, i) => "View " + (i + 1)),
    },
    { title: "Single image", columns: 1, labels: ["Image"] },
  ];
  const mounts = () => latest(rows("image_mounts")).filter((t) => t.active);
  function library() {
    const choices = mounts();
    return (
      toolbar(
        "Image mounts",
        "Define a reusable image layout with a name for each position. Use generic labels without patient information.",
        actions(canWrite() ? b("New mount", "im-layout", "") : ""),
      ) +
      panel(
        "Practice mounts",
        table(
          ["Mount", "Columns", "Labels", ""],
          choices.map((t) =>
            row([
              `${esc(t.title)}<small>Version ${t.version}</small>`,
              String(t.columns),
              esc(t.labels.join(" · ")),
              actions(
                canWrite() && current() ? b("Start series", `im-use:${t.id}`) : "",
                canWrite() ? b("Revise", `im-layout:${t.id}`) : "",
                canWrite() ? b("Retire", `im-retire:${t.id}`) : "",
              ),
            ]),
          ),
        ),
      ) +
      panel(
        "Included layouts",
        table(
          ["Layout", "Slots", ""],
          presets.map((t, i) =>
            row([
              esc(t.title),
              String(t.labels.length),
              actions(
                canWrite() ? b("Customize", `im-custom:${i}`) : "",
                canWrite() && current() ? b("Start series", `im-built:${i}`) : "",
              ),
            ]),
          ),
        ),
      ) +
      (rows("image_mounts").length
        ? panel(
            "Version history",
            table(
              ["Mount", "Version", "Action", "By", "Reason"],
              rows("image_mounts")
                .toReversed()
                .map((t) =>
                  row([
                    esc(t.title),
                    t.version,
                    t.active ? "Published" : "Retired",
                    esc(t.recorded_by?.name),
                    esc(t.reason),
                  ]),
                ),
            ),
          )
        : "")
    );
  }
  section("Imaging", "Gallery", "Mounts", library, canSee);
  function editLayout(t, retire = false) {
    const previous = t?.id || null;
    dialog(
      retire ? "Retire mount" : previous ? "Revise image mount" : "New image mount",
      (retire
        ? note(`Retire ${t.title}? Existing series keep their labels.`)
        : field("title", "Mount name", "text", t?.title, 'required maxlength="160"') +
          field("columns", "Columns", "number", t?.columns || 2, 'min="1" max="8" required') +
          field(
            "labels",
            "Position labels, one per line",
            "textarea",
            t?.labels.join("\n"),
            'required rows="8"',
          ) +
          note("Use 1–24 distinct positions. Columns control how many images appear per row.")) +
        (previous ? field("reason", "Reason", "textarea", "", "required") : "") +
        confirm("Apply this change to the practice library."),
      (data) =>
        api("care/images/mounts", {
          title: retire ? t.title : data.title,
          columns: retire ? t.columns : +data.columns,
          active: !retire,
          previous_id: previous,
          reason: data.reason || "",
          slots: (retire
            ? t.labels
            : data.labels
                .split(/\r?\n/)
                .map((s) => s.trim())
                .filter(Boolean)
          ).map((label) => ({ label })),
        }),
      retire ? "Retire mount" : "Publish mount",
    );
  }
  action("im-layout", (id) => editLayout(get("image_mounts", id)));
  action("im-retire", (id) => editLayout(get("image_mounts", id), true));
  action("im-custom", (id) => editLayout(presets[+id]));
  const orientation = (slot) => `${slot.rotation || 0}°${slot.flip_x ? " · Mirrored" : ""}`;
  function frame(slot, url) {
    const d = documentFor(slot.document_id);
    const alt = slot.name || d?.name || "Unassigned";
    return `<div class="im-frame">${d ? `<img style="transform:rotate(${slot.rotation || 0}deg) scaleX(${slot.flip_x ? -1 : 1})" ${url ? `src="${esc(url)}"` : `data-enamel-image="${d.id}"`} alt="${esc(alt)}">` : "<span>Unassigned</span>"}</div>`;
  }
  const viewLabel = (d) =>
    `${d.name} · ${documentDay(d)}${d.tooth ? " · Tooth " + d.tooth : ""} · #${d.id}`;
  const visitLabel = (a) => `${a.start.replace("T", " ")} · ${a.provider} · ${a.reason}`;
  function seriesForm(layout, prior = null, ids = [], day = "") {
    const correction = prior?.status === "final";
    const slots = prior
      ? structuredClone(prior.slots)
      : layout.labels.map((label, i) => ({
          label,
          document_id: ids[i] || null,
          rotation: 0,
          flip_x: false,
        }));
    const key = requestId();
    const options = [
      ["", "Unassigned"],
      ...images()
        .toReversed()
        .map((d) => [d.id, viewLabel(d)]),
    ];
    const visits = related("appointments")
      .filter(
        (a) => !["cancelled", "broken"].includes(a.status) && a.start.slice(0, 10) <= localDate(),
      )
      .toReversed();
    let picked = null,
      dragIndex = null;
    const card = (s, i) =>
      `<div class="im-slot" data-im-index="${i}">${select("file_" + i, s.label, options, s.document_id, `data-im-file="${i}"`)}<div class="im-scene" data-can-move="${!!s.document_id}">${frame(s)}</div><div class="im-tools"><small>${orientation(s)}</small>${b("Rotate", "im-rotate:" + i)}${b("Mirror", "im-flip:" + i)}${i ? b("Swap back", "im-swap:" + i) : ""}${slots.length > 1 ? b("Pick up", "im-place:" + i, "secondary", `data-im-place="${i}"`) : ""}</div></div>`;
    dialog(
      correction ? "Correct imaging report" : prior ? "Review series" : "New image series",
      note(
        `${current().name} · ${slots.length} positions. Use Rotate or Mirror to change how an image is presented in this series. Originals stay unchanged.`,
      ) +
        field(
          "title",
          "Series title",
          "text",
          prior?.title || layout.title,
          'maxlength="160" required',
        ) +
        catalogField("providers", "provider", "Provider", prior?.provider) +
        field(
          "when",
          "Service date",
          "date",
          prior?.service_date || day || localDate(),
          `required max="${localDate()}" ${correction ? "readonly" : ""}`,
        ) +
        select(
          "appointment_id",
          "Linked visit",
          [["", "No visit"], ...visits.map((a) => [a.id, visitLabel(a)])],
          prior?.appointment_id,
        ) +
        (slots.length > 1
          ? '<div role="status" id="im-swap-status" class="wide im-swap-status"></div>'
          : "") +
        `<div id="im-arrange" class="wide">${slots.map(card).join("")}</div>` +
        field("report", "Findings and report", "textarea", prior?.body) +
        field("missing", "Explanation for unfilled positions", "textarea", prior?.partial_reason) +
        (correction ? field("reason", "Reason for correction", "textarea", "", "required") : "") +
        check(
          "attest",
          `I reviewed the displayed images and orientation. Sign and lock this report as ${window.enamelStaff.display_name}.`,
          correction ? "required" : "",
        ) +
        note(
          correction
            ? "The original signed report stays in clinical history."
            : "Save without a signature to continue later. A signed report requires at least one image and written findings.",
        ),
      (data) => {
        if (picked !== null) throw Error("Choose a position or cancel the move before saving.");
        const entries = slots.map((slot) => {
          const d = documentFor(slot.document_id);
          return {
            label: slot.label,
            document_id: d?.id || null,
            document_revision: d?.revision || null,
            rotation: d ? slot.rotation : 0,
            flip_x: d ? slot.flip_x : false,
          };
        });
        return api("care/images/series", {
          request_id: key,
          patient_id: patientId,
          previous_id: prior?.id || null,
          title: data.title,
          provider: data.provider,
          service_date: data.when,
          body: data.report,
          mount_id: prior ? prior.mount_id : layout.id || null,
          columns: prior?.columns || layout.columns,
          slots: entries,
          appointment_id: +data.appointment_id || null,
          status: data.attest ? "final" : "draft",
          attest: !!data.attest,
          reason: data.reason || "",
          partial_reason: data.missing,
        });
      },
      correction ? "Sign correction" : "Save draft",
      true,
    );
    const root = $("#im-arrange");
    const redraw = (...indexes) =>
      indexes.forEach((i) => {
        const el = root.querySelector(`[data-im-index="${i}"]`);
        el.outerHTML = card(slots[i], i);
      });

    const resetSignature = () => {
      const signed = $("#fields [name=attest]");
      if (!signed.checked) return;
      signed.checked = false;
      signed.dispatchEvent(new Event("change"));
    };
    const sync = () => {
      if (slots.length <= 1) return;
      const status = $("#im-swap-status");
      status.textContent =
        picked === null
          ? "Drag an image or use Pick up to move it to any position."
          : `Moving ${slots[picked].label}. Choose a position to swap, or cancel.`;
      for (const el of root.querySelectorAll("[data-im-place]")) {
        const i = Number(el.dataset.imPlace);
        const label =
          picked === null
            ? "Pick up"
            : picked === i
              ? "Cancel move"
              : slots[i].document_id
                ? "Swap here"
                : "Place here";
        el.disabled = picked === null && !slots[i].document_id;
        el.textContent = label;
        el.setAttribute("aria-label", `${label} · ${slots[i].label}`);
        el.closest(".im-slot").classList.toggle("is-picked", picked === i);
      }
    };
    const swap = (left, right) => {
      if (left !== right) {
        const a = slots[left],
          other = slots[right];
        slots[left] = { ...other, label: a.label };
        slots[right] = { ...a, label: other.label };
        redraw(left, right);
        resetSignature();
      }
      picked = null;
      sync();
    };

    // Pointer capture keeps the originating position available while the modal
    // scrolls. Touch users can scroll normally and use Pick up / Place here.
    let scrollFrame = 0;
    const modal = $("#dialog");
    const above = (x, y) => {
      const hit = document.elementFromPoint(x, y)?.closest("[data-im-index]");
      return hit && root.contains(hit) ? hit : null;
    };
    const stopDrag = () => {
      if (scrollFrame) cancelAnimationFrame(scrollFrame);
      scrollFrame = 0;
      dragIndex = null;
      root.classList.remove("im-dragging");
      for (const slot of root.querySelectorAll(".is-drop")) slot.classList.remove("is-drop");
    };
    const target = (e) => {
      const x = e.clientX,
        y = e.clientY;
      const candidate = above(x, y);
      for (const slot of root.querySelectorAll("[data-im-index]")) {
        slot.classList.toggle(
          "is-drop",
          candidate === slot && +slot.dataset.imIndex !== dragIndex.index,
        );
      }
      const rect = modal.getBoundingClientRect();
      const delta = y < rect.top + 50 ? -10 : y > rect.bottom - 40 ? 10 : 0;
      if (scrollFrame) cancelAnimationFrame(scrollFrame);
      if (delta)
        scrollFrame = requestAnimationFrame(() => {
          if (!dragIndex || !root.isConnected || !modal.open) return;
          const before = modal.scrollTop;
          modal.scrollTop += delta;
          if (modal.scrollTop !== before) target(e);
        });
    };
    root.addEventListener("dragstart", (e) => e.preventDefault());
    root.addEventListener("pointerdown", (e) => {
      if (e.pointerType === "touch" || e.button !== 0 || !e.isPrimary || slots.length < 2) return;
      const el = e.target.closest('.im-scene[data-can-move="true"]');
      if (!el) return;
      e.preventDefault();
      root.setPointerCapture(e.pointerId);
      dragIndex = { id: e.pointerId, index: +el.closest("[data-im-index]").dataset.imIndex };
      root.classList.add("im-dragging");
    });
    root.addEventListener("pointermove", (e) => {
      if (e.pointerId === dragIndex?.id) target(e);
    });
    root.addEventListener("pointerup", (e) => {
      if (e.pointerId !== dragIndex?.id) return;
      const dest = above(e.clientX, e.clientY);
      if (dest) swap(dragIndex.index, +dest.dataset.imIndex);
      stopDrag();
    });
    root.addEventListener("lostpointercapture", stopDrag);
    root.addEventListener("pointercancel", stopDrag);
    modal.addEventListener("close", stopDrag, { once: true });
    sync();
    $("#fields [name=attest]").addEventListener("change", (e) => {
      $("#form button[type=submit]").textContent = e.target.checked
        ? correction
          ? "Sign correction"
          : "Sign and lock"
        : "Save draft";
    });
    root.addEventListener("change", (e) => {
      const el = e.target.closest("[data-im-file]");
      if (!el) return;
      const i = +el.dataset.imFile;
      slots[i] = {
        label: slots[i].label,
        document_id: +el.value || null,
        rotation: 0,
        flip_x: false,
      };
      redraw(i);
      picked = null;
      sync();
      resetSignature();
      root.querySelector(`[data-im-file="${i}"]`).focus({ preventScroll: true });
    });
    root.addEventListener("click", (e) => {
      const btn = e.target.closest("[data-work]");
      if (!btn) return;
      const [code, raw] = btn.dataset.work.split(":"),
        i = Number(raw),
        slot = slots[i];
      if (code === "im-place") {
        if (picked === null) {
          picked = i;
          sync();
        } else swap(picked, i);
        root.querySelector(`[data-im-place="${i}"]`)?.focus({ preventScroll: true });
      } else if (code === "im-swap") {
        swap(i - 1, i);
      } else if (slot.document_id) {
        if (code === "im-rotate") slot.rotation = (slot.rotation + 90) % 360;
        if (code === "im-flip") slot.flip_x = !slot.flip_x;
        redraw(i);
        sync();
        resetSignature();
      }
    });
  }

  window.enamelMounts = {
    list: () => [...mounts(), ...presets],
    arrange(pid, ids, date, layout) {
      if (
        !canWrite() ||
        pid !== patientId ||
        !ids.length ||
        ids.length > 24 ||
        ids.some((id) => !imageDoc(documentFor(id)))
      )
        throw Error("Select display images from this chart.");
      go("Imaging", "Image series");
      seriesForm(
        layout || {
          title: "Study images",
          columns: Math.min(4, ids.length),
          labels: ids.map((_, i) => `View ${i + 1}`),
        },
        null,
        ids,
        date,
      );
    },
  };
  action("im-use", (id) => seriesForm(get("image_mounts", id)));
  action("im-built", (id) => seriesForm(presets[+id]));
  action("im-batch", (id) => {
    const batch = related("image_imports").find((x) => x.id === +id),
      ids = batch.document_ids.filter((i) => imageDoc(documentFor(i)));
    go("Imaging", "Image series");
    seriesForm(
      {
        title: "Imported images",
        columns: Math.min(4, ids.length),
        labels: ids.map((_, i) => `View ${i + 1}`),
      },
      null,
      ids,
      batch.service_date,
    );
  });
  action("im-new", () => {
    const choices = [...mounts(), ...presets];
    dialog(
      "Choose an image mount",
      select(
        "layout",
        "Mount",
        choices.map((x, i) => [i, `${x.title} · ${x.labels.length} positions`]),
      ),
      (d) => {
        const pid = patientId,
          epoch = window.enamelSessionEpoch;
        setTimeout(() => {
          if (pid === patientId && epoch === window.enamelSessionEpoch)
            seriesForm(choices[+d.layout]);
        }, 0);
        return { skipReload: true };
      },
      "Arrange images",
    );
  });
  action("im-edit", (id) =>
    seriesForm(
      null,
      related("image_series").find((t) => t.id === +id),
    ),
  );
  function grid(s, files) {
    return `<div class="im-grid" style="--im-cols:${s.columns}">${s.slots.map((slot, i) => `<figure><figcaption><b>${esc(slot.label)}</b><small>${slot.document_id ? orientation(slot) : ""}</small></figcaption>${frame(slot, files?.[i])}<small>${esc(slot.name || "")}${slot.tooth ? ` · Tooth ${esc(slot.tooth)}` : ""}</small>${!files && slot.document_id ? btn("View image", `image-view:${slot.document_id}`, "secondary") : ""}</figure>`).join("")}</div>`;
  }
  const author = (x) => `${esc(x.recorded_by?.name)} · ${esc(date(x.created_at))}`;
  const report = (s) =>
    `<div class="im-report"><b>${esc(s.provider)} · ${esc(s.service_date)} · ${s.status === "final" ? "Signed by " : ""}${author(s)}</b>${s.appointment_id ? `<small>Visit #${s.appointment_id}</small>` : ""}${s.body ? `<p>${esc(s.body)}</p>` : ""}${s.partial_reason ? `<p>Unfilled positions · ${esc(s.partial_reason)}</p>` : ""}${s.reason ? `<p>Reason · ${esc(s.reason)}</p>` : ""}</div>`;
  const relatedSeries = (id) => related("image_series").find((s) => s.id === +id);
  action("im-paper", async (id) => {
    const s = relatedSeries(id),
      epoch = window.enamelSessionEpoch,
      pid = patientId;
    const files = await Promise.all(
      s.slots.map(async (slot) => {
        if (!slot.document_id) return "";
        const img = new Image();
        img.src = await source(documentFor(slot.document_id));
        await img.decode();
        return img.src;
      }),
    );
    if (epoch !== window.enamelSessionEpoch || pid !== patientId || tab !== "Imaging") return;
    paper(
      s.title,
      `<article class="im-print"><h2>${esc(s.title)}</h2><p>${esc(current().name)} · #${patientId} · DOB ${esc(current().dob || "—")}</p><h3>${esc(s.status)} · Version ${s.version} · Series #${s.id}</h3>${report(s)}${grid(s, files)}</article>`,
    );
  });
  function versions(s) {
    const list = [];
    let cursor = relatedSeries(s.previous_id);
    while (cursor) {
      list.push(cursor);
      cursor = relatedSeries(cursor.previous_id);
    }
    return list.length
      ? `<details class="work-details"><summary>Earlier versions · ${list.length}</summary>${list.map((x) => `<details class="work-details"><summary>Version ${x.version} · ${x.status} · ${author(x)}</summary>${report(x)}${grid(x)}${b("Print earlier version", `im-paper:${x.id}`)}</details>`).join("")}</details>`
      : "";
  }
  function series() {
    if (!current()) return notice("Choose a patient.");
    const list = latest(related("image_series"));
    return (
      toolbar(
        "Image series",
        `${esc(current().name)} · Assign files to a mount and review a report. Rotation and mirror settings apply only to that slot.`,
        actions(
          canWrite() ? b("Import documents", "im-files") : "",
          b("Mount library", "im-library"),
          window.enamelCamera?.button(),
          canWrite() ? b("New series", "im-new", "") : "",
        ),
      ) +
      (list.length
        ? list
            .map((s) =>
              panel(
                `${esc(s.title)} · v${s.version} ${badge(s.status)}`,
                report(s) + grid(s) + versions(s),
                actions(
                  b("Print series", `im-paper:${s.id}`),
                  s.status !== "void" && s.slots.some((slot) => slot.document_id)
                    ? b("Export sheet", `im-sheet:${s.id}`)
                    : "",
                  role("admin") && s.status !== "void" && s.slots.some((slot) => slot.document_id)
                    ? b("Copy image files", `is-files:${s.id}`)
                    : "",
                  canWrite() && s.status === "draft" ? b("Close draft", `im-void:${s.id}`) : "",
                  canWrite() && s.status !== "void"
                    ? b(
                        s.status === "final" ? "Correct report" : "Review series",
                        `im-edit:${s.id}`,
                      )
                    : "",
                ),
              ),
            )
            .join("")
        : notice(
            "Import image files or choose a mount to open a new series. You can reserve positions before the images arrive.",
          ))
    );
  }
  section("Imaging", "Gallery", "Image series", series, canSee);
  action("im-library", () => go("Imaging", "Mounts"));
  action("im-void", (id) => {
    const s = relatedSeries(id),
      request = requestId();
    dialog(
      "Close draft",
      note(`Close ${s.title} without signing? The draft and original files stay on record.`) +
        field("reason", "Reason for closing", "textarea", "", "required") +
        confirm("Remove this draft from the pending list."),
      (d) =>
        api("care/images/series", {
          ...s.request,
          request_id: request,
          previous_id: s.id,
          status: "void",
          attest: false,
          reason: d.reason,
          slots: s.request.slots.map((t) => ({
            ...t,
            document_revision: documentFor(t.document_id)?.revision || null,
          })),
        }),
      "Close draft",
    );
  });
  function pending() {
    const due = latest(rows("image_series")).filter((t) => t.status === "draft");
    const count = due.filter((s) => s.slots.length === s.document_ids.length).length;
    return (
      toolbar(
        "Imaging worklist",
        "Unsigned series across the practice. Open a patient’s series to review the images or complete a report.",
        b("Refresh", "refresh"),
      ) +
      summary([
        ["Open drafts", due.length, "Across patients"],
        ["Awaiting images", due.length - count, "Some positions unfilled"],
        ["All positions filled", count, "Awaiting report"],
        ["Patients", new Set(due.map((s) => s.patient_id)).size, "With open series"],
      ]) +
      panel(
        "Pending reports",
        table(
          ["Patient", "Series", "Date", "Provider", "Images", ""],
          due
            .sort((x, y) => x.service_date.localeCompare(y.service_date))
            .map((t) =>
              row([
                person(patient(t.patient_id)),
                esc(t.title),
                esc(t.service_date),
                esc(t.provider),
                `${t.document_ids.length} / ${t.slots.length}`,
                b("Open series", `jump:Imaging:${t.patient_id}:Image series`),
              ]),
            ),
        ),
      )
    );
  }
  window.enamelWorkday?.source(
    "series",
    "Imaging review",
    "Clinical",
    () =>
      latest(rows("image_series"))
        .filter((r) => r.status === "draft")
        .map((t) => ({
          id: t.id,
          pid: t.patient_id,
          label:
            t.slots.length === t.document_ids.length
              ? "Unsigned imaging report"
              : "Incomplete series",
          detail: `${t.document_ids.length} of ${t.slots.length} positions`,
          action: `jump:Imaging:${t.patient_id}:Image series`,
        })),
    canSee,
  );
  section("Inbox", "Team tasks", "Imaging review", pending, canSee);
  window.addEventListener("enamel-logout", () => {
    docPatient = null;
    search = kind = tooth = since = until = "";
  });
})();
