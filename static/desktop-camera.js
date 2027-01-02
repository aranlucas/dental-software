"use strict";
(() => {
  const available = () => !!window.__TAURI__?.core?.invoke && /^Mac/.test(navigator.platform);
  const loadImage = async (type, data) => {
    if (!data) throw Error("The camera returned an empty frame.");
    const im = new Image();
    im.src = `data:image/${type};base64,` + data;
    await im.decode();
    return im;
  };
  class Camera {
    constructor({ patient, portrait = false, device, height, valid, preview, onFrame, onError }) {
      this.request = {
        nonce: workspace.requestId(),
        patientId: patient.id,
        portrait,
        identity: {
          name: patient.name,
          dob: patient.dob,
          ...(portrait ? { status: patient.status } : {}),
        },
        device,
        height,
      };
      this.token = window.enamelSessionToken;
      this.active = () =>
        !this.done &&
        this.token &&
        this.token === window.enamelSessionToken &&
        !document.hidden &&
        valid();
      this.preview = preview;
      this.onFrame = onFrame;
      this.onError = onError;
      this.serial = 0;
      this.done = false;
      this.freezing = false;
    }
    async issue(operation, extra = {}) {
      const cancel = operation === "cancel",
        nonce = this.request.nonce;
      if (!cancel && !this.active()) throw Error("Camera session closed.");
      return window.__TAURI__.core.invoke("local_camera", {
        request: cancel ? { operation, nonce } : { ...this.request, operation, ...extra },
        sessionToken: cancel ? null : this.token,
      });
    }
    stop() {
      if (this.done) return;
      this.done = true;
      clearTimeout(this.timer);
      this.serial = 0;
      this.token = null;
      this.request = { nonce: this.request.nonce };
      void this.issue("cancel").catch(() => {});
    }
    start() {
      void this.step("reserve");
    }
    async step(operation) {
      if (!this.active()) {
        this.stop();
        return;
      }
      try {
        const value = await this.issue(operation);
        if (!this.active()) {
          if (operation === "reserve" || operation === "start")
            void this.issue("cancel").catch(() => {});
          return;
        }
        if (value.error || value.state === "closed" || value.state === "denied")
          throw Error("Check camera permission and the active window.");
        if (value.state === "ready") {
          void this.step("start");
          return;
        }
        if (value.jpeg && this.preview() && !this.freezing) {
          const image = await loadImage("jpeg", value.jpeg);
          if (!this.active()) return;
          if (!this.freezing && this.preview()) {
            this.serial = value.serial;
            this.onFrame(image, value);
          }
        }
        if (!this.active()) return;
        const wait = this.preview() && !this.freezing;
        this.timer = setTimeout(
          () => void this.step(wait ? "poll" : "heartbeat"),
          wait ? 155 : 450,
        );
      } catch {
        if (!this.done) {
          this.stop();
          this.onError();
        }
      }
    }
    async freeze() {
      if (!this.active() || this.freezing || !this.serial) return null;
      this.freezing = true;
      try {
        const serial = this.serial;
        const still = await this.issue("freeze", { serial });
        if (!this.active()) return null;
        if (still.state !== "still" || serial !== still.serial)
          throw Error("The preview frame changed. Freeze the current frame again.");
        const image = await loadImage("png", still.png);
        if (!this.active()) return null;
        return {
          image,
          reduced: still.width !== image.naturalWidth || still.height !== image.naturalHeight,
        };
      } finally {
        this.freezing = false;
      }
    }
  }
  window.enamelDesktopCamera = { available, Camera };
})();
