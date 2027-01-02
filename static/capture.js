"use strict";
(() => {
  const {
    role,
    byId: get,
    section,
    button: b,
    action,
    go,
    notice,
    select,
    check,
    requestId,
    actions,
  } = workspace;
  const visible = () => role("admin", "clinician", "read_only");
  const able = () =>
    role("admin", "clinician") &&
    !state.my_permissions?.blocked?.some((x) => ["clinical", "documents"].includes(x.key));
  const clinical = ["Right bite", "Front bite", "Left bite", "Upper occlusal", "Lower occlusal"];
  const facial = ["Profile", "Face at rest", "Smile"];
  const layouts = () => [
    { title: "Single photo", columns: 1, labels: ["Detail"] },
    { title: "Intraoral · five views", columns: 3, labels: clinical },
    { title: "Extraoral · three views", columns: 3, labels: facial, facial: true },
    {
      title: "Orthodontic · eight views",
      columns: 3,
      labels: [...facial, ...clinical],
      mixed: true,
    },
    {
      title: "Quadrants",
      columns: 2,
      labels: ["Upper right", "Upper left", "Lower right", "Lower left"],
    },
    ...(window.enamelMounts?.list().filter((d) => d.id) || []),
  ];
  const gate = () => current() && current().status === "active" && able();
  const onMac = () => window.enamelDesktopCamera?.available() === true;
  const cameraReady = () =>
    onMac() || !!(navigator.mediaDevices?.getUserMedia && !window.__TAURI__);
  const stamp = (d) => `${d.name} · #${d.id} · ${d.dob}`;
  function landing() {
    const p = current();
    if (!p) return notice("Choose a chart to see the camera history.");
    const items = related("camera_acquisitions").toReversed();
    const options = layouts();
    const header = toolbar(
      "Clinical photos",
      `${esc(stamp(p))} · Fictional data only`,
      actions(b("View image series", "cam-series"), b("Manage mounts", "cam-layouts")),
    );
    const launch = gate()
      ? `<div class="cam-setup"><div class="cam-mark"><svg width="51" height="44" viewBox="0 0 64 54" fill="none" stroke="currentColor" stroke-width="3" aria-hidden="true"><path d="M4 16a5 5 0 0 1 5-5h10l5-7h16l5 7h10a5 5 0 0 1 5 5v28a5 5 0 0 1-5 5H9a5 5 0 0 1-5-5Z"/><circle cx="32" cy="29" r="13"/><path d="M48 18h6"/></svg></div>
 <div><h3>Capture clinical views</h3><p>Choose a sequence, then check each frame before filing. Photos are saved to Documents and placed in a draft series for review.</p><small>${cameraReady() ? "A live camera needs a separate permission. You can also use local image files." : "Use local photos on this device. Live capture requires a compatible browser."}</small></div>
 <div class="cam-start">${select(
   "camera_layout",
   "Photo sequence",
   options.map((d, i) => [i, `${d.id ? "Mount · " : ""}${d.title}`]),
 )}${b("Open camera workspace", "cam-open", "")}</div></div>`
      : notice(
          p.status !== "active"
            ? "Select an active chart to capture a series."
            : "Filing requires clinical and document permissions.",
        );
    return (
      header +
      launch +
      panel(
        "Photo history",
        items.length
          ? table(
              ["Date", "Series", "Provider", "Photos", "Filed by", "Actions"],
              items.map((item) =>
                row([
                  esc(item.service_date),
                  esc(item.title),
                  esc(item.provider),
                  String(item.views.length),
                  esc(item.recorded_by?.name),
                  actions(
                    b("View details", `cam-details:${item.id}`),
                    b("Open series", `cam-series:${item.series_id}`),
                  ),
                ]),
              ),
            )
          : notice("No camera sessions have been filed for this patient."),
      )
    );
  }
  section("Imaging", "Gallery", "Camera", landing, visible);
  action("cam-layouts", () => go("Imaging", "Mounts"));
  action("cam-series", (id) => {
    go("Imaging", "Image series");
    if (!id) return;
    let version = Number(id);
    const follows = new Map(related("image_series").map((e) => [e.previous_id, e.id]));
    const seen = new Set();
    while (follows.has(version) && !seen.has(version)) {
      seen.add(version);
      version = follows.get(version);
    }
    document
      .querySelector(`[data-work="im-paper:${version}"]`)
      ?.closest(".panel")
      ?.scrollIntoView({ block: "start" });
  });
  action("cam-details", (id) => {
    const item = get("camera_acquisitions", id);
    if (!visible() || !item || item.patient_id !== patientId) return;
    workspace.paper(
      "Filed photo session",
      `<article><h2>${esc(item.title)}</h2><p>${esc(stamp(current()))}</p>
 ${workspace.facts({ Date: item.service_date, Provider: item.provider, "Original series": `#${item.series_id}`, "Filed by": item.recorded_by?.name, Permission: "Confirmed", Duplicates: item.allow_duplicates ? "Allowed by staff" : "Checked" })}
 ${table(
   ["View", "Category", "Tooth", "Dimensions", "Original"],
   item.views.map((v) =>
     row([
       esc(v.label),
       esc(v.kind),
       esc(v.tooth || "—"),
       `${v.width} × ${v.height}`,
       `#${v.document_id}`,
     ]),
   ),
 )}
 <p>Details at capture. Open Image series to review reports and later changes.</p></article>`,
    );
  });
  let stop = null;
  window.addEventListener("enamel-logout", () => stop?.());
  window.addEventListener("pagehide", () => stop?.());
  window.addEventListener("enamel-image-context", () => {
    if (stop && stop.pid !== patientId) stop();
  });
  const btn = (id, label, cls = "secondary") =>
    `<button type="button" class="${cls}" data-cam="${id}">${label}</button>`;

  function panelMarkup(p, layout, visits) {
    return `<div class="cam-page">
 <header><div><small>CLINICAL PHOTOS</small><h2 id="cam-title">${esc(layout.title)}</h2><div>${esc(stamp(p))}</div></div>
 ${btn("close", "Close")}</header>
 <div class="cam-warn" role="alert"></div>
 <div class="cam-main">
 <section class="cam-capture">
 <div class="cam-live" tabindex="0" aria-label="Camera preview. Press Space to freeze or keep a frame.">
  <video hidden muted playsinline autoplay></video><canvas hidden></canvas><div class="cam-help"><strong>Ready for a fictional photo</strong><p>${cameraReady() ? "Start the camera or select an image on this device." : "Use a local photo on this device."}</p></div>
  <span class="cam-count"></span><span class="cam-state" role="status"></span>
 </div>
 <div class="cam-commands">${cameraReady() ? btn("live", "Start camera", "") + btn("stop", "Stop camera") + btn("freeze", "Freeze frame", "") : ""}
  ${btn("keep", "Keep photo", "")}${btn("cancel", "Discard frame")}${btn("retake", "Retake")}
  ${btn("local", "Use photo file")}<input id="cam-file" type="file" hidden accept="image/png,image/jpeg"/>
  ${btn("rotate", "Rotate 90°")}${btn("mirror", "Mirror")}${btn("remove", "Remove")}
 </div>
 ${
   cameraReady()
     ? `<div class="cam-devices">${select("device", "Camera source", [["", "Default camera"]])}${select(
         "quality",
         "Preferred resolution",
         [
           ["720", "HD · 1280 × 720"],
           ["480", "Standard · 640 × 480"],
           ["1080", "High · up to 1.6 MP"],
         ],
       )}</div>`
     : ""
 }
 <p class="cam-caption">Still images only. No audio or video recording. Press Space in the preview to freeze or keep a photo. Rotation and mirroring apply to the series view. The filed PNG keeps the captured orientation.</p>
 </section>
 <section class="cam-side"><div class="cam-progress"></div>
 <div class="cam-strip" aria-label="Photo sequence"></div>
 <div class="cam-fields"><h3></h3>
 <div>${select("kind", "Photo type", [
   ["intraoral", "Intraoral"],
   ["extraoral", "Extraoral"],
 ])}${field("tooth", "Tooth (Universal)", "text", "", 'maxlength="2" placeholder="Optional"')}</div>
 ${field("note", "Image note", "textarea", "", 'maxlength="800"')}</div></section>
 </div>
 <section class="cam-filing"><h3>File this session</h3>
 <div class="cam-form">${field("service_date", "Photo date", "date", localDate(), `max="${localDate()}" required`)}
 ${field("provider", "Provider", "text", p.provider || "", 'required maxlength="120"')}
 ${select("appointment", "Today’s appointment", [["", "No linked appointment"], ...visits.map((a) => [a.id, `${a.start.slice(11, 16)} · ${a.provider}`])])}</div>
 ${check("permission", "I have permission to file these fictional photographs.")}
 ${check("allow", "Allow a separate copy of a matching original.")}
 ${check("confirm", "I reviewed the patient, view positions, orientation and every retained photo.")}
 <div class="cam-submit"><span role="status"></span>${btn("file", "File photos", "")}</div>
 </section></div>`;
  }
  function still(src, w, h) {
    if (w < 64 || h < 64) throw Error("Use a photo of at least 64 pixels on each side.");
    const scale = Math.min(1, 2560 / Math.max(w, h), Math.sqrt(1600000 / (w * h)));
    const canvas = document.createElement("canvas");
    canvas.width = Math.floor(w * scale);
    canvas.height = Math.floor(h * scale);
    if (canvas.width < 64 || canvas.height < 64) throw Error("Choose a less extreme aspect ratio.");
    const ctx = canvas.getContext("2d", { alpha: false, willReadFrequently: true });
    ctx.fillStyle = "white";
    ctx.fillRect(0, 0, canvas.width, canvas.height);
    ctx.imageSmoothingQuality = "high";
    ctx.drawImage(src, 0, 0, canvas.width, canvas.height);
    return { canvas, reduced: scale < 1, rotation: 0, flip_x: false };
  }
  function renderPhoto(dest, photo, max = 2560) {
    const { canvas, rotation, flip_x } = photo,
      sideways = rotation % 180 !== 0,
      ratio = Math.min(1, max / Math.max(canvas.width, canvas.height));
    dest.width = Math.max(1, Math.round((sideways ? canvas.height : canvas.width) * ratio));
    dest.height = Math.max(1, Math.round((sideways ? canvas.width : canvas.height) * ratio));
    const ctx = dest.getContext("2d");
    ctx.translate(dest.width / 2, dest.height / 2);
    ctx.rotate((rotation * Math.PI) / 180);
    ctx.scale(flip_x ? -1 : 1, 1);
    ctx.drawImage(
      canvas,
      (-canvas.width * ratio) / 2,
      (-canvas.height * ratio) / 2,
      canvas.width * ratio,
      canvas.height * ratio,
    );
  }
  const erase = (photo) => {
    if (photo?.canvas) photo.canvas.width = photo.canvas.height = 1;
  };
  async function pixels(canvas) {
    const { width, height } = canvas,
      source = canvas.getContext("2d").getImageData(0, 0, width, height).data,
      bytes = new Uint8Array(width * height * 3);
    for (let i = 0, k = 0; i < source.length; i += 4) {
      bytes[k++] = source[i];
      bytes[k++] = source[i + 1];
      bytes[k++] = source[i + 2];
    }
    const digest = Array.from(new Uint8Array(await crypto.subtle.digest("SHA-256", bytes)), (b) =>
      b.toString(16).padStart(2, "0"),
    ).join("");
    let binary = "";
    for (let k = 0; k < bytes.length; k += 24576)
      binary += String.fromCharCode(...bytes.subarray(k, k + 24576));
    return { width, height, pixels: btoa(binary), digest };
  }
  function open(p, layout) {
    if (stop || !gate()) return;
    const epoch = window.enamelSessionEpoch,
      pid = p.id;
    const views = layout.labels.map((label, i) => ({
      label,
      kind: layout.facial || (layout.mixed && i < 3) ? "extraoral" : "intraoral",
      note: "",
      tooth: "",
      photo: null,
    }));
    const root = document.createElement("dialog");
    root.id = "cam-room";
    root.setAttribute("aria-labelledby", "cam-title");
    const visits = related("appointments").filter(
      (a) => a.start.slice(0, 10) === localDate() && !["cancelled", "broken"].includes(a.status),
    );
    root.innerHTML = panelMarkup(p, layout, visits);
    document.body.append(root);
    const el = (s) => root.querySelector(s),
      field = (k) => el(`[name="${k}"]`),
      button = (k) => el(`[data-cam="${k}"]`);
    const stage = el(".cam-live"),
      video = el("video"),
      canvas = el("canvas"),
      strip = el(".cam-strip"),
      confirm = field("confirm");
    let index = 0,
      stream = null,
      desktop = null,
      desktopPreview = null,
      pending = null,
      retake = false,
      acquiring = false,
      generation = 0,
      saving = false,
      disposed = false,
      timeout,
      posting = false;
    const request = requestId();
    const approved = () =>
      !disposed &&
      root.open &&
      epoch === window.enamelSessionEpoch &&
      pid === patientId &&
      gate() &&
      p.name === current().name &&
      p.dob === current().dob;
    const count = () => views.filter((o) => o.photo).length;
    const view = () => views[index];
    const message = (s = "") => {
      el(".cam-warn").textContent = s;
    };
    const reset = () => {
      confirm.checked = false;
      message();
    };
    const running = () => !!(desktop || stream);
    const live = () => running() && !pending && (!view().photo || retake);
    const nativeFreeze = async () => {
      if (!desktop?.serial || acquiring) return;
      const mark = generation;
      acquiring = true;
      draw();
      try {
        const selected = await desktop.freeze();
        if (!selected || !approved() || generation !== mark) return;
        const image = selected.image;
        pending = still(image, image.naturalWidth, image.naturalHeight);
        pending.reduced ||= selected.reduced;
        reset();
      } catch {
        if (approved() && generation === mark)
          message("Unable to freeze this frame. Wait for the next preview and try again.");
      } finally {
        if (approved() && generation === mark) {
          acquiring = false;
          draw();
        }
      }
    };
    const freeze = () => {
      if (!live() || acquiring) return;
      if (desktop) {
        void nativeFreeze();
        return;
      }
      if (video.readyState < 2) return;
      pending = still(video, video.videoWidth, video.videoHeight);
      reset();
      draw();
    };
    function stopStream() {
      generation++;
      acquiring = false;
      clearTimeout(timeout);
      if (stream) stream.getTracks().forEach((t) => t.stop());
      stream = null;
      desktop?.stop();
      desktop = null;
      desktopPreview = null;
      video.pause();
      video.srcObject = null;
    }
    function startTimeout() {
      clearTimeout(timeout);
      timeout = setTimeout(() => {
        if (!approved()) return;
        stopStream();
        draw();
        message("Camera stopped after inactivity. Kept photos are still available.");
      }, 120000);
    }
    function destroy() {
      if (disposed) return;
      disposed = true;
      stopStream();
      erase(pending);
      views.forEach((v) => erase(v.photo));
      canvas.width = canvas.height = 1;
      stop = null;
      if (posting && epoch === window.enamelSessionEpoch)
        void api("capture/discard", { request_id: request }).catch(() => {});
      observer.disconnect();
      clearInterval(safety);
      document.removeEventListener("visibilitychange", visibility);
      if (root.open) root.close();
      root.replaceChildren();
      root.remove();
    }
    const visibility = () => {
      if (document.hidden && (running() || acquiring)) {
        stopStream();
        draw();
        message("Camera stopped when this window became hidden.");
      }
    };
    const observer = new MutationObserver(() => {
      if (!approved()) destroy();
    });
    const safety = setInterval(() => {
      if (!approved()) destroy();
    }, 1000);
    observer.observe(document.querySelector("#content"), { childList: true });
    document.addEventListener("visibilitychange", visibility);
    stop = destroy;
    stop.pid = pid;
    root.oncancel = (e) => {
      e.preventDefault();
      if (!saving) closeRequest();
    };
    root.onclose = destroy;
    function closeRequest() {
      if (!pending && !count()) {
        destroy();
        return;
      }
      stopStream();
      draw();
      const d = el(".cam-warn");
      d.textContent = "Discard all unsaved photos and leave this workspace? ";
      d.insertAdjacentHTML(
        "beforeend",
        btn("discard", "Discard photos", "danger") + btn("stay", "Stay"),
      );
      button("stay").focus();
    }
    function show(k, when, enabled = true) {
      const b = button(k);
      if (b) {
        b.hidden = !when;
        b.disabled = !enabled || saving;
      }
    }
    function refresh() {
      show("live", !running() && !acquiring && !pending && (!view().photo || retake));
      show("stop", running() || acquiring);
      show("freeze", live(), !acquiring && (desktop ? !!desktopPreview : video.readyState >= 2));
      show("keep", !!pending);
      show("cancel", !!pending || retake);
      const frame = pending || (!retake && view().photo);
      show("retake", !!view().photo && !pending && !retake);
      show("rotate", !!frame);
      show("mirror", !!frame);
      show("remove", !!view().photo && !pending && !retake);
      show("local", !pending && !acquiring && (!view().photo || retake));
      show(
        "file",
        true,
        !!count() &&
          confirm.checked &&
          field("permission").checked &&
          !pending &&
          !acquiring &&
          !retake,
      );
      button("close").disabled = saving;
      el(".cam-submit span").textContent =
        `${count()} of ${views.length} ${views.length === 1 ? "view" : "views"} retained`;
      if (field("device"))
        for (const item of [field("device"), field("quality")])
          item.disabled = acquiring || running() || saving;
    }
    function draw() {
      const slot = view(),
        detail = pending || (!retake && slot.photo),
        ready = !!detail;
      const macPreview = live() && desktopPreview;
      canvas.hidden = !ready && !macPreview;
      video.hidden = !live() || !!desktop;
      el(".cam-help").hidden = ready || live();
      if (ready) renderPhoto(canvas, detail);
      else if (macPreview) paintNative(macPreview);
      else canvas.width = canvas.height = 1;
      el(".cam-count").textContent = `${index + 1} / ${views.length} · ${slot.label}`;
      el(".cam-state").textContent = acquiring
        ? "Starting…"
        : pending
          ? "Review frame"
          : detail
            ? "Retained"
            : live()
              ? "Live"
              : "Camera off";
      if (detail)
        el(".cam-state").textContent +=
          ` · ${detail.canvas.width} × ${detail.canvas.height}${detail.reduced ? " · Reduced" : ""}`;
      el(".cam-state").classList.toggle("is-live", live());
      el(".cam-progress").textContent = `Sequence · ${count()} / ${views.length}`;
      strip.replaceChildren(
        ...views.map((v, i) => {
          const b = document.createElement("button");
          b.type = "button";
          b.className = "secondary";
          b.dataset.slot = i;
          b.setAttribute("aria-label", `${i + 1}. ${v.label}${v.photo ? ", retained" : ""}`);
          b.setAttribute("aria-pressed", String(i === index));
          b.disabled = !!pending || saving || acquiring;
          const picture = document.createElement("canvas");
          if (v.photo) renderPhoto(picture, v.photo, 160);
          else picture.hidden = true;
          const n = document.createElement("span");
          n.textContent = v.photo ? "✓" : i + 1;
          const caption = document.createElement("small");
          caption.textContent = v.label;
          b.append(picture, n, caption);
          return b;
        }),
      );
      el(".cam-fields h3").textContent = slot.label;
      for (const key of ["kind", "tooth", "note"]) field(key).value = slot[key];
      field("tooth").disabled = slot.kind === "extraoral";
      refresh();
    }
    function keep() {
      if (!pending) return;
      erase(view().photo);
      view().photo = pending;
      pending = null;
      retake = false;
      reset();
      const next = views.findIndex((v, i) => !v.photo && i > index);
      const target = next >= 0 ? next : views.findIndex((v) => !v.photo);
      if (target === -1) stopStream();
      else index = target;
      draw();
      stage.focus({ preventScroll: true });
    }
    function paintNative(image) {
      canvas.width = image.naturalWidth;
      canvas.height = image.naturalHeight;
      canvas.getContext("2d").drawImage(image, 0, 0);
      canvas.hidden = false;
    }
    function startNative(mark, device, height) {
      desktop = new window.enamelDesktopCamera.Camera({
        patient: p,
        device,
        height,
        valid: () => mark === generation && approved(),
        preview: live,
        onFrame: (image, info) => {
          if (!approved() || mark !== generation) return;
          desktopPreview = image;
          if (acquiring) {
            acquiring = false;
            startTimeout();
            field("device").replaceChildren(
              new Option("Default camera", ""),
              ...info.devices.map((d) => new Option(d.label, d.id)),
            );
            field("device").value = info.device;
            draw();
            stage.focus({ preventScroll: true });
          } else if (live()) paintNative(image);
        },
        onError: () => {
          if (!approved() || mark !== generation) return;
          stopStream();
          draw();
          message(
            "Camera stopped. Check the active window, permission and camera source. Choose Start camera to retry.",
          );
        },
      });
      desktop.start();
    }
    async function start() {
      if (running() || acquiring || pending || !approved()) return;
      const choice = field("device").value,
        h = Number(field("quality").value);
      const mark = ++generation;
      acquiring = true;
      message();
      draw();
      if (onMac()) {
        startNative(mark, choice, h);
        return;
      }
      try {
        const media = await navigator.mediaDevices.getUserMedia({
          audio: false,
          video: {
            ...(choice ? { deviceId: { exact: choice } } : {}),
            height: { ideal: h },
            width: { ideal: h === 480 ? 640 : h === 720 ? 1280 : 1920 },
          },
        });
        if (!approved() || mark !== generation || document.hidden) {
          for (const t of media.getTracks()) t.stop();
          return;
        }
        stream = media;
        const t = stream.getVideoTracks()[0];
        t.onended = () => {
          if (approved() && mark === generation) {
            stopStream();
            draw();
            message("The camera disconnected. Choose another source or a file.");
          }
        };
        video.srcObject = stream;
        video.muted = true;
        await video.play();
        if (!approved() || mark !== generation) return;
        startTimeout();
        stage.focus({ preventScroll: true });
        try {
          const cameras = (await navigator.mediaDevices.enumerateDevices()).filter(
            (d) => d.kind === "videoinput" && d.deviceId,
          );
          if (mark !== generation || !approved()) return;
          field("device").replaceChildren(
            new Option("Default camera", ""),
            ...cameras.map((d, i) => new Option(d.label || `Camera ${i + 1}`, d.deviceId)),
          );
          field("device").value = t.getSettings().deviceId || "";
        } catch {}
      } catch {
        if (approved() && mark === generation) {
          stopStream();
          message("Unable to start this camera. Check browser permission or use a photo file.");
          draw();
        }
      } finally {
        if (approved() && mark === generation) {
          acquiring = false;
          draw();
        }
      }
    }
    async function local(file) {
      if (!file || pending || saving || !approved()) return;
      stopStream();
      const mark = generation;
      acquiring = true;
      draw();
      try {
        if (!["image/jpeg", "image/png"].includes(file.type) || file.size > 10 * 1024 * 1024)
          throw Error("Choose a JPEG or PNG under 10 MiB.");
        const bitmap = await createImageBitmap(file).catch(() => null);
        if (!bitmap) throw Error("Choose a readable JPEG or PNG.");
        try {
          if (!approved() || mark !== generation) return;
          if (bitmap.width * bitmap.height > 24000000)
            throw Error("Choose an image up to 24 megapixels.");
          pending = still(bitmap, bitmap.width, bitmap.height);
          reset();
        } finally {
          bitmap.close();
        }
      } catch (e) {
        if (approved() && mark === generation) message(e.message);
      } finally {
        if (approved() && mark === generation) {
          acquiring = false;
          draw();
        }
      }
    }
    async function save() {
      if (
        saving ||
        !approved() ||
        !count() ||
        pending ||
        retake ||
        !confirm.checked ||
        !field("permission").checked
      )
        return;
      for (const key of ["service_date", "provider"]) if (!field(key).reportValidity()) return;
      const date = field("service_date").value,
        provider = field("provider").value.trim();
      if (!provider) {
        message("Enter the provider.");
        field("provider").focus();
        return;
      }
      const a = visits.find((o) => o.id === Number(field("appointment").value));
      if (a && (a.start.slice(0, 10) !== date || a.provider !== provider)) {
        message("Use the appointment date and provider or clear the appointment.");
        field("appointment").focus();
        return;
      }
      const base = { patient_id: pid, request_id: request, identity: { name: p.name, dob: p.dob } };
      const record = {
        ...base,
        service_date: date,
        provider,
        appointment: a
          ? { id: a.id, start: a.start, status: a.status, provider: a.provider }
          : null,
        title: layout.title,
        columns: layout.columns,
        mount_id: layout.id || null,
        permission: true,
        confirm: true,
        allow_duplicates: field("allow").checked,
        views: [],
      };
      message();
      stopStream();
      saving = posting = true;
      const busy = el(".cam-submit span");
      draw();
      for (const control of root.querySelectorAll("button,input,select,textarea"))
        control.disabled = true;
      try {
        let filed = 0;
        for (const [slot, v] of views.entries()) {
          let data = null;
          if (v.photo) {
            const { canvas, rotation, flip_x } = v.photo;
            busy.textContent = `Preparing photo ${++filed} of ${count()}…`;
            const rgb = await pixels(canvas);
            if (!approved()) return;
            const receipt = await api("capture/frame", { ...base, slot, ...rgb });
            if (!approved()) return;
            if (receipt.digest !== rgb.digest || receipt.slot !== slot)
              throw Error("The image does not match the reviewed frame.");
            data = {
              width: rgb.width,
              height: rgb.height,
              digest: rgb.digest,
              kind: v.kind,
              tooth: v.tooth.trim().toUpperCase(),
              note: v.note,
              rotation,
              flip_x,
            };
          }
          record.views.push({ label: v.label, frame: data });
        }
        busy.textContent = "Filing the reviewed photos…";
        const saved = await api("capture/file", record);
        if (!approved()) return;
        posting = false;
        destroy();
        await load();
        if (epoch === window.enamelSessionEpoch && pid === patientId) {
          go("Imaging", "Image series");
          notify(
            `${saved.views.length} photo${saved.views.length === 1 ? "" : "s"} filed. Review the draft series before signing a report.`,
          );
        }
      } catch (e) {
        if (!approved()) return;
        await api("capture/discard", { request_id: request }).catch(() => {});
        if (!approved()) return;
        saving = posting = false;
        for (const control of root.querySelectorAll("button,input,select,textarea"))
          control.disabled = false;
        reset();
        draw();
        message(e.message || "Unable to file. Check the photos and try again.");
        el(".cam-warn").scrollIntoView({ block: "nearest" });
      }
    }
    root.addEventListener("input", (e) => {
      if (saving || !approved()) return;
      const k = e.target.name;
      if (k !== "confirm" && k !== "permission") reset();
      if (["note", "tooth", "kind"].includes(k)) {
        view()[k] = e.target.value;
        if (k === "kind") {
          if (view().kind === "extraoral") view().tooth = "";
          draw();
        }
      }
      if (k === "appointment") {
        const a = visits.find((o) => o.id === Number(e.target.value));
        if (a) {
          field("provider").value = a.provider;
          field("service_date").value = a.start.slice(0, 10);
        }
      }
      refresh();
    });
    video.onloadeddata = () => {
      if (approved() && !saving) refresh();
    };
    el("#cam-file").onchange = (e) => {
      const file = e.target.files[0];
      e.target.value = "";
      void local(file);
    };
    root.addEventListener("click", (e) => {
      if (!approved() || saving) return;
      if (running()) startTimeout();
      const slot = e.target.closest("[data-slot]");
      const key = e.target.closest("[data-cam]")?.dataset.cam;
      if (slot && !pending && !acquiring) {
        index = Number(slot.dataset.slot);
        retake = false;
        message();
        draw();
        return;
      }
      if (!key) return;
      const photo = pending || view().photo;
      try {
        switch (key) {
          case "close":
            closeRequest();
            return;
          case "stay":
            message();
            return;
          case "discard":
            destroy();
            return;
          case "live":
            void start();
            return;
          case "stop":
            stopStream();
            draw();
            return;
          case "freeze":
            freeze();
            return;
          case "keep":
            keep();
            return;
          case "cancel":
            erase(pending);
            pending = null;
            retake = false;
            break;
          case "local":
            el("#cam-file").click();
            return;
          case "retake":
            retake = true;
            break;
          case "remove":
            erase(view().photo);
            view().photo = null;
            break;
          case "rotate":
            photo.rotation = (photo.rotation + 90) % 360;
            break;
          case "mirror":
            photo.flip_x = !photo.flip_x;
            break;
          case "file":
            void save();
            return;
          default:
            return;
        }
        reset();
        draw();
      } catch (e) {
        message(e.message);
      }
    });
    stage.addEventListener("keydown", (e) => {
      if (e.code !== "Space" || saving || !approved()) return;
      e.preventDefault();
      if (e.repeat) return;
      try {
        if (running()) startTimeout();
        if (pending) keep();
        else if (live()) freeze();
      } catch (e) {
        message(e.message);
      }
    });
    root.showModal();
    draw();
  }
  window.enamelCamera = { button: () => (gate() ? b("Take photos", "cam-section") : "") };
  action("cam-section", () => go("Imaging", "Camera"));
  action("cam-open", () => {
    if (!gate()) return;
    const layout = layouts()[Number(document.querySelector('[name="camera_layout"]').value)];
    if (layout) open(current(), layout);
  });
})();
