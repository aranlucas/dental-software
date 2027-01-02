"use strict";
(() => {
  const {
    role,
    action,
    button: b,
    actions,
    dialog,
    notice,
    note,
    confirm,
    check,
    select,
    requestId,
    paper,
  } = workspace;
  const side = 256;
  const idFor = (p) => state.photo_directory?.[p.id];
  const allowed = (p) =>
    role("admin", "receptionist", "clinician") &&
    !state.my_permissions?.blocked?.some((r) => r.key === "patient") &&
    !state.duplicate_charts?.[p.id];
  const active = (p) => allowed(p) && !["deceased", "archived"].includes(p.status);
  const title = (p) => `#${p.id} · ${p.name}${p.dob ? " · " + p.dob : ""}`;
  let cache = null,
    editor = null;
  function clear() {
    editor?.dispose();
    if (cache) {
      cache.controller.abort();
      for (const url of cache.urls.values()) URL.revokeObjectURL(url);
      cache = null;
    }
    for (const img of document.querySelectorAll("img[data-id-photo]")) {
      img.removeAttribute("src");
      img.remove();
    }
  }
  window.addEventListener("enamel-logout", clear);
  window.addEventListener("pagehide", clear);
  window.addEventListener("pageshow", (e) => {
    if (e.persisted && window.enamelStaff && current()) hydrate(current(), $("#patient-card"));
  });
  document.addEventListener("visibilitychange", () => {
    if (document.hidden) editor?.stop();
  });
  function overview(p) {
    const stored = idFor(p);
    if (!stored && !active(p)) return "";
    return panel(
      "Patient picture",
      `<div class="body photo-summary">
      <div id="portrait-slot" class="portrait-slot" ${stored?.visible ? "" : "hidden"}><span>Loading picture…</span></div>
      <div><b>${esc(title(p))}</b><p>${stored?.visible ? "For staff identification. Confirm the name and date of birth before working in the chart." : "No picture on file."}</p>
      ${actions(active(p) ? b(stored?.visible ? "Replace picture" : "Add picture", "id-photo-add") : "", stored?.visible && allowed(p) ? b("Remove picture", "id-photo-remove") : "", stored ? b("Picture history", "id-photo-history") : "")}</div>
      </div>`,
    );
  }
  function hydrate(p, card) {
    const selected = p && idFor(p),
      epoch = window.enamelSessionEpoch;
    const key = p && selected?.visible ? `${epoch}:${p.id}:${selected.version}` : "";
    if ((cache && cache.key !== key) || (editor && editor.pid !== p?.id)) clear();
    if (!key) return;
    cache ??= { key, controller: new AbortController(), urls: new Map(), pending: new Map() };
    const context = cache;
    async function image(size) {
      const res = await fetch(`/api/photos/${p.id}/${selected.version}/${size}`, {
        signal: context.controller.signal,
      });
      if (!res.ok || res.headers.get("content-type") !== "image/png")
        throw Error("Picture changed. Reload the chart.");
      const blob = await res.blob();
      if (context !== cache || epoch !== window.enamelSessionEpoch || p.id !== patientId) return;
      const url = URL.createObjectURL(blob);
      context.urls.set(size, url);
      return url;
    }
    async function place(el, size) {
      if (!el) return;
      const live = () =>
        context === cache &&
        epoch === window.enamelSessionEpoch &&
        patientId === p.id &&
        el.isConnected;
      try {
        if (!context.pending.has(size)) context.pending.set(size, image(size));
        const url = await context.pending.get(size);
        if (!live() || !url) return;
        const img = new Image();
        img.dataset.idPhoto = size;
        img.alt = size === "thumb" ? "" : `Identification picture for ${p.name}`;
        img.src = url;
        el.replaceChildren(img);
      } catch {
        if (!live()) return;
        context.pending.delete(size);
        if (size === "full") el.textContent = "Picture unavailable. Reload the chart.";
      }
    }
    void place(card?.querySelector(".avatar"), "thumb");
    void place($("#portrait-slot"), "full");
  }
  const identity = (p) => ({ name: p.name, dob: p.dob || "", status: p.status });
  const prefix = (p) => ({
    patient_id: p.id,
    identity: identity(p),
    previous_id: idFor(p)?.version || null,
    request_id: requestId(),
    confirm: true,
  });
  action("id-photo-remove", () => {
    const p = current(),
      fields = prefix(p);
    if (!allowed(p) || !idFor(p)?.visible) return;
    dialog(
      "Remove patient picture",
      note(
        `${title(p)}. The displayed crop will be removed from this practice. The change history, original chart documents and older backups stay as they are.`,
      ) +
        field("reason", "Reason for removal", "textarea", "", "required maxlength=350") +
        confirm("I verified the chart and want to remove this picture."),
      async (d) => {
        await api("photos/change", { ...fields, action: "remove", reason: d.reason });
        clear();
      },
      "Remove picture",
    );
  });
  action("id-photo-history", async () => {
    const p = current(),
      epoch = window.enamelSessionEpoch;
    const log = await api(`photos/${p.id}/history`, undefined, "GET");
    if (epoch !== window.enamelSessionEpoch || patientId !== p.id) return;
    paper(
      `Picture history · ${title(p)}`,
      log.entries
        .map(
          (e) =>
            `<article><h3>${esc({ add: "Added", replace: "Replaced", remove: "Removed" }[e.action])}${e.source ? ` · ${esc(e.source)}` : ""}</h3><p>${esc(new Date(e.at).toLocaleString())} · ${esc(e.author)}</p><p>${esc(e.reason)}</p></article>`,
        )
        .join("") || notice("No picture changes."),
    );
  });
  function pixels(canvas) {
    const data = canvas.getContext("2d").getImageData(0, 0, side, side).data;
    const rgb = new Uint8Array(side * side * 3);
    for (let i = 0, j = 0; i < data.length; i += 4) {
      rgb[j++] = data[i];
      rgb[j++] = data[i + 1];
      rgb[j++] = data[i + 2];
    }
    let result = "";
    for (let i = 0; i < rgb.length; i += 8192)
      result += String.fromCharCode(...rgb.subarray(i, i + 8192));
    return btoa(result);
  }
  function editorFields(p, docs) {
    const list = docs.length
      ? select("document_id", "Saved patient picture", [
          ["", "Select a chart image"],
          ...docs.map((d) => [d.id, `#${d.id} · ${d.name}`]),
        ])
      : "";
    const camera =
      window.enamelDesktopCamera?.available() ||
      (navigator.mediaDevices?.getUserMedia && !window.__TAURI__);
    return (
      `<div id="photo-edit" class="wide">
     <b>${esc(title(p))}</b>
     <p>Use a fictional person only. The square crop is saved locally for identification.</p>
     <div class="photo-edit-grid">
      <div class="photo-canvas"><canvas width="${side}" height="${side}" aria-label="Picture crop" hidden></canvas><video muted autoplay playsinline hidden></video><span>Picture preview</span></div>
      <div class="photo-tools">
       <label>Choose a picture<input type="file" name="photo" accept="image/jpeg,image/png,image/gif"></label>
       <small>PNG, JPEG or GIF · up to 10 MiB. Animated files use one frame.</small>
       ${list}
       ${camera ? `<div class="actions"><button class="secondary" type="button" id="photo-camera">Start camera</button><button type="button" id="photo-take" hidden>Take picture</button></div>` : ""}
       <p role="status" class="photo-status">Choose a photo to start.</p>
       <div class="photo-adjust" hidden>
        ${[
          ["zoom", "Zoom", 100, 350, 100],
          ["pan", "Horizontal position", -100, 100, 0],
          ["tilt", "Vertical position", -100, 100, 0],
        ]
          .map(
            ([k, title, min, max, value]) =>
              `<label>${title}<input type="range" name="${k}" min="${min}" max="${max}" value="${value}"></label>`,
          )
          .join("")}
        <div class="actions"><button type="button" class="secondary" id="photo-rotate">Rotate 90°</button><button type="button" class="secondary" id="photo-center">Reset crop</button></div>
       </div>
      </div>
     </div></div>` +
      field(
        "reason",
        "Picture note",
        "text",
        idFor(p)?.visible ? "Updated identification picture" : "Identification picture",
        "required maxlength=350",
      ) +
      `<div class="wide">${check("permission", "I have permission to display this picture on the staff chart.", "required")}</div>` +
      confirm("I verified the selected patient and crop.")
    );
  }
  action("id-photo-add", () => {
    const p = current(),
      epoch = window.enamelSessionEpoch;
    if (!active(p)) return;
    const fields = prefix(p);
    const docs = role("admin", "clinician")
      ? related("documents").filter(
          (d) =>
            /^image\/(png|jpeg)$/.test(d.media_type) &&
            /^patient (picture|photo)$/i.test((d.category || "").trim()),
        )
      : [];
    const replacing = idFor(p)?.visible;
    let source = null,
      image = null,
      rotation = 0,
      turn = 0,
      stream = null,
      nativeCamera = null,
      timeout = null,
      drag = null;
    const abort = new AbortController();
    dialog(
      replacing ? "Replace patient picture" : "Add patient picture",
      editorFields(p, docs),
      async (d) => {
        if (!source || !image || stream || nativeCamera || !isOpen())
          throw Error("Choose a picture and check the square crop before saving.");
        await api("photos/change", {
          ...fields,
          ...source,
          action: replacing ? "replace" : "add",
          reason: d.reason,
          permission: !!d.permission,
          pixels: pixels(canvas),
        });
        if (epoch !== window.enamelSessionEpoch) return;
        clear();
      },
      "Save picture",
      true,
    );
    const modal = $("#dialog"),
      box = $("#photo-edit"),
      find = (q) => box.querySelector(q);
    const grants = Array.from(modal.querySelectorAll('[name="confirm"],[name="permission"]'));
    const canvas = find("canvas"),
      video = find("video"),
      label = find(".photo-status"),
      adjust = find(".photo-adjust");
    const camera = find("#photo-camera"),
      take = find("#photo-take"),
      file = find('[name="photo"]'),
      saved = find('[name="document_id"]');
    const ctx = canvas.getContext("2d", { alpha: false, willReadFrequently: true });
    const ranges = Object.fromEntries(
      Array.from(adjust.querySelectorAll("input")).map((i) => [i.name, i]),
    );
    const isOpen = () =>
      !!(
        box.isConnected &&
        modal.open &&
        editor?.box === box &&
        epoch === window.enamelSessionEpoch &&
        patientId === p.id
      );
    const message = (s) => {
      label.textContent = s;
    };
    function endStream() {
      if (stream) for (const track of stream.getTracks()) track.stop();
      stream = null;
      clearTimeout(timeout);
      nativeCamera?.stop();
      nativeCamera = null;
      video.pause();
      video.srcObject = null;
      video.hidden = true;
      if (camera) {
        camera.textContent = "Start camera";
        camera.disabled = false;
        take.hidden = true;
        take.disabled = false;
      }
    }
    function erase() {
      endStream();
      if (image?.close) image.close();
      source = image = drag = null;
      canvas.hidden = adjust.hidden = true;
      find(".photo-canvas span").hidden = false;
      ctx.clearRect(0, 0, side, side);
      rotation = 0;
      for (const el of grants) el.checked = false;
    }
    function dispose() {
      ++turn;
      erase();
      abort.abort();
      file.value = "";
      if (editor?.box === box) editor = null;
    }
    function stop() {
      if (!stream && !nativeCamera && !camera?.disabled) return;
      ++turn;
      erase();
      message("Camera stopped.");
    }
    editor = { box, dispose, stop, pid: p.id };
    modal.addEventListener("close", dispose, { once: true, signal: abort.signal });
    function geometry() {
      const factor = ((side / Math.min(image.width, image.height)) * +ranges.zoom.value) / 100;
      return {
        factor,
        dx: Math.max(0, (rotation % 2 ? image.height : image.width) * factor - side) / 2,
        dy: Math.max(0, (rotation % 2 ? image.width : image.height) * factor - side) / 2,
      };
    }
    function draw() {
      if (!image) return;
      const { factor, dx, dy } = geometry();
      ctx.save();
      ctx.fillStyle = "#f6f7f5";
      ctx.fillRect(0, 0, side, side);
      ctx.translate(
        side / 2 + (dx * +ranges.pan.value) / 100,
        side / 2 + (dy * +ranges.tilt.value) / 100,
      );
      ctx.rotate((rotation * Math.PI) / 2);
      ctx.imageSmoothingEnabled = true;
      ctx.imageSmoothingQuality = "high";
      ctx.drawImage(
        image,
        (-image.width * factor) / 2,
        (-image.height * factor) / 2,
        image.width * factor,
        image.height * factor,
      );
      ctx.restore();
      for (const el of grants) if (el.name === "confirm") el.checked = false;
    }
    function center() {
      rotation = 0;
      ranges.pan.value = ranges.tilt.value = "0";
      ranges.zoom.value = "100";
      draw();
    }
    function use(input, details) {
      image = input;
      source = details;
      find(".photo-canvas span").hidden = true;
      adjust.hidden = canvas.hidden = false;
      message("Drag the crop or use the sliders. Zoom in to move a square picture.");
      center();
    }
    async function decode(read, details) {
      const current = ++turn;
      erase();
      message("Opening picture…");
      try {
        const blob = await read();
        if (current !== turn || !isOpen()) return;
        if (
          !blob ||
          !["image/png", "image/jpeg", "image/gif"].includes(blob.type) ||
          !blob.size ||
          blob.size > 10 * 1024 * 1024
        )
          throw Error("Choose a PNG, JPEG or GIF up to 10 MiB.");
        const pic = await createImageBitmap(blob);
        if (current !== turn || !isOpen()) {
          pic.close();
          return;
        }
        if (
          pic.width * pic.height > 24000000 ||
          Math.min(pic.width, pic.height) < 32 ||
          Math.max(pic.width, pic.height) > 9000
        ) {
          pic.close();
          throw Error(
            "Choose an image between 32 and 9000 pixels per side and up to 24 megapixels.",
          );
        }
        use(pic, details);
      } catch (err) {
        if (current !== turn || !isOpen()) return;
        erase();
        message(
          err.name === "InvalidStateError"
            ? "This file could not be opened as a picture."
            : err.message,
        );
      }
    }
    file.addEventListener("change", () => {
      const selected = file.files[0];
      if (saved) saved.value = "";
      if (!selected) {
        ++turn;
        erase();
        message("Choose a picture.");
        return;
      }
      void decode(() => selected, { source: "file" });
    });
    saved?.addEventListener("change", () => {
      const doc = docs.find((x) => x.id === +saved.value);
      file.value = "";
      if (!doc) {
        ++turn;
        erase();
        message("Choose a picture.");
        return;
      }
      void decode(
        async () => {
          const res = await fetch(`/api/documents/${doc.id}/file`, { signal: abort.signal });
          if (!res.ok) throw Error("The selected picture is unavailable. Recheck the chart.");
          return res.blob();
        },
        { source: "document", document_id: doc.id, document_revision: doc.revision || 1 },
      );
    });
    for (const r of Object.values(ranges)) r.addEventListener("input", draw);
    find("#photo-rotate").onclick = () => {
      rotation = (rotation + 1) % 4;
      draw();
    };
    find("#photo-center").onclick = center;
    canvas.addEventListener("pointerdown", (e) => {
      if (!image) return;
      canvas.setPointerCapture(e.pointerId);
      drag = {
        id: e.pointerId,
        x: e.clientX,
        y: e.clientY,
        startX: +ranges.pan.value,
        startY: +ranges.tilt.value,
        ...geometry(),
      };
    });
    canvas.addEventListener("pointermove", (e) => {
      if (!drag || drag.id !== e.pointerId || !canvas.hasPointerCapture(e.pointerId)) return;
      const scale = side / canvas.getBoundingClientRect().width;
      if (drag.dx > 0)
        ranges.pan.value = drag.startX + ((e.clientX - drag.x) * 100 * scale) / drag.dx;
      if (drag.dy > 0)
        ranges.tilt.value = drag.startY + ((e.clientY - drag.y) * 100 * scale) / drag.dy;
      draw();
    });
    canvas.addEventListener("lostpointercapture", () => {
      drag = null;
    });
    function desktopPortrait(current) {
      const valid = () => current === turn && isOpen();
      nativeCamera = new window.enamelDesktopCamera.Camera({
        patient: p,
        portrait: true,
        device: "",
        height: 720,
        valid,
        preview: () => true,
        onFrame: (frame) => {
          if (!valid()) return;
          const size = Math.min(frame.naturalWidth, frame.naturalHeight);
          ctx.drawImage(
            frame,
            (frame.naturalWidth - size) / 2,
            (frame.naturalHeight - size) / 2,
            size,
            size,
            0,
            0,
            side,
            side,
          );
          if (canvas.hidden) {
            canvas.hidden = false;
            find(".photo-canvas span").hidden = true;
            camera.disabled = false;
            camera.textContent = "Stop camera";
            take.hidden = false;
            message("Check the frame, then take a still picture.");
            timeout = setTimeout(stop, 120000);
          }
        },
        onError: () => {
          if (!valid()) return;
          erase();
          message("Camera stopped. Check the active window, permission and camera source.");
        },
      });
      nativeCamera.start();
    }
    camera?.addEventListener("click", async () => {
      if (stream || nativeCamera) {
        stop();
        return;
      }
      const current = ++turn;
      erase();
      camera.disabled = true;
      message("Waiting for camera permission…");
      file.value = "";
      if (saved) saved.value = "";
      try {
        if (window.enamelDesktopCamera?.available()) {
          desktopPortrait(current);
          return;
        }
        const acquired = await navigator.mediaDevices.getUserMedia({
          audio: false,
          video: { width: { ideal: 1280 }, height: { ideal: 960 }, facingMode: "user" },
        });
        if (current !== turn || !isOpen() || document.hidden) {
          for (const track of acquired.getTracks()) track.stop();
          return;
        }
        stream = acquired;
        video.muted = true;
        video.hidden = false;
        video.srcObject = stream;
        find(".photo-canvas span").hidden = true;
        camera.disabled = false;
        camera.textContent = "Stop camera";
        await video.play();
        if (current !== turn || !isOpen()) return;
        message("Check the frame, then take a still picture.");
        take.hidden = false;
      } catch {
        if (current === turn && isOpen()) {
          erase();
          message("Camera unavailable. Choose an image file or check camera permissions.");
        }
      }
    });
    take?.addEventListener("click", async () => {
      if (nativeCamera) {
        const current = turn;
        take.disabled = true;
        try {
          const snapshot = await nativeCamera.freeze();
          if (!snapshot || current !== turn || !isOpen()) return;
          ++turn;
          endStream();
          use(snapshot.image, { source: "camera" });
        } catch {
          if (current !== turn || !isOpen()) return;
          take.disabled = false;
          message("This frame changed. Check the new picture and try again.");
        }
        return;
      }
      if (!stream || !video.videoWidth || !video.videoHeight) return;
      const still = document.createElement("canvas");
      still.width = video.videoWidth;
      still.height = video.videoHeight;
      still.getContext("2d").drawImage(video, 0, 0);
      ++turn;
      endStream();
      use(still, { source: "camera" });
    });
  });
  window.enamelPhotos = { overview, hydrate };
})();
