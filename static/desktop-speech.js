"use strict";
(() => {
  // The controller exposes only final, per-utterance results. Native audio
  // never enters this webview or a practice API request.
  class DesktopSpeech {
    static supported() {
      return !!window.__TAURI__?.core?.invoke && /^Mac/.test(navigator.platform);
    }
    static async available({ langs, processLocally }) {
      return processLocally &&
        langs.length === 1 &&
        langs[0] === "en-US" &&
        DesktopSpeech.supported()
        ? "available"
        : "unavailable";
    }
    constructor() {
      this.lang = "en-US";
      this.quality = "command";
      this.processLocally = true;
      this.nonce = workspace.requestId();
      this.token = window.enamelSessionToken;
      this.epoch = window.enamelSessionEpoch;
      this.owner = patientId;
      this.listening = false;
      this.stopped = false;
      this.pending = false;
    }
    valid() {
      return (
        !this.stopped &&
        this.epoch === window.enamelSessionEpoch &&
        this.owner === patientId &&
        this.token === window.enamelSessionToken &&
        !document.hidden
      );
    }
    async invoke(operation) {
      return window.__TAURI__.core.invoke("local_speech", {
        operation,
        nonce: this.nonce,
        command: this.quality === "command",
        sessionToken: operation === "cancel" ? null : this.token,
      });
    }
    abort() {
      this.stopped = true;
      this.listening = false;
      clearTimeout(this.timer);
      // Cancellation also works during logout, without retaining credentials.
      this.token = null;
      void this.invoke("cancel").catch(() => {});
    }
    start() {
      if (!this.valid() || !this.token || !this.processLocally || this.lang !== "en-US") {
        this.onerror?.({ error: "service-not-allowed" });
        return;
      }
      void this.step("reserve");
    }
    finish() {
      if (!this.listening || this.stopped) return false;
      this.listening = false;
      this.requestFinish = true;
      clearTimeout(this.timer);
      if (!this.pending) void this.step("finish");
      return true;
    }
    async step(operation) {
      if (!this.valid()) {
        this.abort();
        return;
      }
      this.pending = true;
      try {
        const result = await this.invoke(operation);
        this.pending = false;
        if (!this.valid()) {
          // A reserve may have completed after cancel. Release the new identity
          // without ever sending a start for this stale window.
          this.abort();
          return;
        }
        if (operation === "reserve" && result.state === "ready") return void this.step("start");
        if (result.state === "failed" || result.state === "closed") {
          this.onerror?.({ error: result.error || "closed" });
          return;
        }
        if (result.state === "final") {
          if (typeof result.text === "string" && result.text.trim()) {
            const phrase = [{ transcript: result.text }];
            phrase.isFinal = true;
            this.onresult?.({ resultIndex: 0, results: [phrase] });
          }
          if (this.valid()) this.onend?.();
          return;
        }
        if (!["permission", "listening", "finishing"].includes(result.state)) {
          this.onerror?.({ error: "service-not-allowed" });
          return;
        }
        if (this.requestFinish && operation !== "finish" && result.state === "listening")
          return void this.step("finish");
        if (result.state === "listening" && !this.listening && !this.requestFinish) {
          this.listening = true;
          this.onstart?.();
        }
        if (this.valid()) this.timer = setTimeout(() => this.step("poll"), 300);
      } catch {
        this.pending = false;
        if (this.valid()) this.onerror?.({ error: "service-not-allowed" });
        this.abort();
      }
    }
  }
  window.enamelDesktopSpeech = DesktopSpeech;
})();
