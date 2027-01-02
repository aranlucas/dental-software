"use strict";
(() => {
  const lang = "en-US";
  const activeRole = () =>
    workspace.role("admin", "clinician") &&
    !state.my_permissions?.blocked?.some((x) => x.key === "clinical");
  const markup = () => `<section class="dict-controls wide" aria-label="On-device dictation">
  <div class="dict-mic"><button type="button" class="secondary" data-mic-start>Start listening</button>
  <button type="button" class="secondary" data-mic-stop hidden>Stop listening</button>
  <button type="button" class="secondary" data-mic-install hidden>Install English speech pack</button><strong role="status" data-mic-status>Microphone off</strong></div>
  <small>Use fictional data only. Get everyone’s permission before starting. Requires on-device US English recognition. The app keeps no audio. Listening stops after 90 seconds or when you leave this window.</small>
 </section>`;
  const unavailable = "On-device recognition is unavailable here. Use typed entry.";
  const errors = {
    "too-long": "Phrase too long. Start again with a shorter passage.",
    busy: "Another listening session is closing. Try again in a few seconds.",
    recognition: "On-device recognition stopped. Review the draft and try a shorter phrase.",
    closed: "The microphone is off. Return to this window and start listening again.",
    "not-allowed": "Microphone access was denied. Check your permissions or type instead.",
    "service-not-allowed": unavailable,
    "audio-capture": "No microphone available. Check the input device.",
    "no-speech": "No speech detected. Check the microphone and try again.",
    "language-not-supported": "Install the on-device English speech pack or use typed entry.",
    network: unavailable,
  };
  let owner = null;
  function bind(
    root,
    { quality = "command", current, phrase, change = () => {}, close = () => {} },
  ) {
    owner?.dispose();
    const epoch = window.enamelSessionEpoch,
      id = patientId,
      modal = root.closest("dialog"),
      start = root.querySelector("[data-mic-start]"),
      stop = root.querySelector("[data-mic-stop]"),
      install = root.querySelector("[data-mic-install]"),
      status = root.querySelector("[data-mic-status]");
    if (!modal || !modal.open || !activeRole())
      throw Error("Open an editable clinical draft to dictate.");
    const until = new AbortController(),
      opts = { signal: until.signal };
    const desktop = window.enamelDesktopSpeech?.supported();
    const Engine = desktop
      ? window.enamelDesktopSpeech
      : window.SpeechRecognition || window.webkitSpeechRecognition;
    const settings = () => ({ langs: [lang], processLocally: true, quality });
    let sequence = 0,
      mic = null,
      active = false,
      spoken = null,
      timer = null;
    const valid = () =>
      !until.signal.aborted &&
      modal.open &&
      root.isConnected &&
      activeRole() &&
      epoch === window.enamelSessionEpoch &&
      id === patientId &&
      current();
    function display(message, recording = false) {
      status.textContent = message;
      status.classList.toggle("mic-active", recording);
      start.hidden = recording;
      stop.hidden = !recording;
      if (recording) install.hidden = true;
      if (active !== recording) {
        active = recording;
        change(recording);
      }
    }
    function quiet() {
      if (spoken) {
        window.speechSynthesis?.cancel();
        spoken = null;
      }
    }
    function end(message = "Microphone off") {
      sequence++;
      clearTimeout(timer);
      timer = null;
      const old = mic;
      mic = null;
      if (old) {
        old.onstart = old.onend = old.onerror = old.onresult = null;
        try {
          old.abort();
        } catch {}
      }
      display(message);
    }
    function dispose(reason) {
      if (until.signal.aborted) return;
      until.abort();
      observer.disconnect();
      end();
      quiet();
      if (owner === control) owner = null;
      close(reason === "context");
    }
    const audit = () => {
      if (!valid()) dispose(modal.open && root.isConnected ? "context" : "closed");
    };
    const observer = new MutationObserver(audit);
    const usable = (token) =>
      token === sequence && valid() && document.visibilityState !== "hidden";
    async function begin(installPack) {
      if (!valid() || active || document.visibilityState === "hidden") return;
      quiet();
      const token = ++sequence;
      let engine;
      try {
        if (
          (!desktop && !window.isSecureContext) ||
          !Engine ||
          typeof Engine.available !== "function"
        )
          return end(unavailable);
        engine = new Engine();
        if (!("processLocally" in engine)) return end(unavailable);
        engine.processLocally = true;
        engine.lang = lang;
        if ("quality" in engine) engine.quality = quality;
        if (engine.processLocally !== true) return end(unavailable);
        if (installPack) {
          display("Installing the browser’s speech pack. The microphone is off.", true);
          const ready = await Engine.install(settings());
          if (usable(token))
            end(
              ready
                ? "English speech pack ready. Start listening when ready."
                : "The speech pack could not be installed.",
            );
          return;
        }
        display("Checking local recognition…", true);
        const state = await Engine.available(settings());
        if (!usable(token)) return;
        if (state !== "available") {
          if (state === "downloadable" && typeof Engine.install === "function") {
            end("Install the browser’s English speech pack to continue. This requires a download.");
            install.hidden = false;
          } else
            end(
              state === "downloading"
                ? "The speech pack is downloading. Try again once installed."
                : unavailable,
            );
          return;
        }
        engine.continuous = true;
        engine.interimResults = false;
        engine.maxAlternatives = 1;
        mic = engine;
        const completed = new Set();
        engine.onstart = () => {
          if (usable(token))
            display(
              desktop
                ? "Listening on this Mac. Stop to review the phrase."
                : "Listening on this device",
              true,
            );
        };
        engine.onerror = (e) => {
          if (usable(token)) end(errors[e.error] || "Listening stopped. Check the current entry.");
        };
        engine.onend = () => {
          if (usable(token)) end("Listening ended. Review your draft.");
        };
        engine.onresult = (e) => {
          if (!usable(token)) return;
          for (let i = e.resultIndex; i < e.results.length; i++) {
            const match = e.results[i];
            if (!match.isFinal || completed.has(i)) continue;
            completed.add(i);
            const text = match[0]?.transcript?.trim();
            if (!text) continue;
            try {
              phrase(text);
            } catch {
              end("Stopped. Review the last phrase.");
            }
            if (!usable(token)) break;
          }
        };
        if (engine.processLocally !== true) return end(unavailable);
        display(
          desktop
            ? "Checking speech and microphone permissions on this Mac…"
            : "Starting local microphone…",
          true,
        );
        timer = setTimeout(() => end("90-second limit reached. Review your draft."), 90000);
        engine.start();
      } catch {
        if (usable(token)) end(unavailable);
      }
    }
    function read(text) {
      if (!valid()) return;
      end();
      quiet();
      const synth = window.speechSynthesis;
      const voice = synth
        ?.getVoices()
        .find((v) => v.localService === true && /^en[-_]/i.test(v.lang));
      if (!voice || !window.SpeechSynthesisUtterance)
        return display("No local English voice found. Review the readings on screen.");
      const line = new SpeechSynthesisUtterance(text);
      line.voice = voice;
      line.lang = voice.lang;
      spoken = line;
      line.onend = line.onerror = () => {
        if (spoken === line) spoken = null;
      };
      synth.speak(line);
    }
    const control = { dispose, stop: end, read, active: () => active };
    owner = control;
    start.addEventListener("click", () => begin(false), opts);
    stop.addEventListener(
      "click",
      () => {
        if (desktop && mic?.finish())
          display("Finishing on this Mac… Stop again to discard.", true);
        else end();
      },
      opts,
    );
    install.addEventListener("click", () => begin(true), opts);
    window.addEventListener("pagehide", dispose, opts);
    window.addEventListener("enamel-logout", dispose, opts);
    modal.addEventListener("close", dispose, opts);
    modal.addEventListener("cancel", dispose, opts);
    const leave = () => {
      if (active) end("Microphone off while this window is in the background.");
      quiet();
    };
    window.addEventListener("blur", leave, opts);
    document.addEventListener(
      "visibilitychange",
      () => {
        if (document.hidden) leave();
      },
      opts,
    );
    observer.observe(document.body, { childList: true, subtree: true });
    if ((!desktop && !window.isSecureContext) || !Engine || typeof Engine.available !== "function")
      display(unavailable);
    return control;
  }
  window.enamelSpeech = Object.freeze({ markup, bind, activeRole });
})();
