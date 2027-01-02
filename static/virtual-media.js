"use strict";
(() => {
  // Both people must connect. Device capture requires another explicit
  // action after negotiation. There is no STUN/TURN service or recording.
  window.enamelVirtualMedia = ({ area, staff, send, current, error }) => {
    const get = (s) => area.querySelector(s);
    const splash = get(".vv-splash"),
      stage = get(".vv-stage"),
      controls = get(".vv-tools");
    if (!window.RTCPeerConnection || !window.MediaStream) {
      get(".vv-splash p").textContent =
        "Audio and video are unavailable in this browser. Use the visit chat.";
      return { update() {}, stop() {} };
    }
    controls.innerHTML = `<div class="vv-av-info" role="status"></div>
         <div class="vv-controls">
          <button type="button" class="vv-connect">Connect call</button>
          <button type="button" class="vv-mic" hidden>Turn microphone on</button>
          <button type="button" class="vv-cam" hidden>Turn camera on</button>
          <button type="button" class="vv-unmute" hidden>Listen</button>
          <button type="button" class="vv-disconnect" hidden>Disconnect call</button>
         </div>`;
    const make = (type, cls) => {
      const node = document.createElement(type);
      node.className = cls;
      node.autoplay = true;
      node.playsInline = true;
      node.muted = true;
      node.hidden = true;
      stage.prepend(node);
      return node;
    };
    const remote = make("video", "vv-remote"),
      self = make("video", "vv-self"),
      sound = make("audio", "vv-sound");
    remote.setAttribute("aria-label", "Other participant’s camera");
    self.setAttribute("aria-label", "Your camera");
    const join = get(".vv-connect"),
      disconnect = get(".vv-disconnect"),
      mic = get(".vv-mic"),
      cam = get(".vv-cam"),
      listen = get(".vv-unmute"),
      info = get(".vv-av-info");
    const live = { video: null, audio: null };
    let latest = null,
      pc = null,
      run = 0,
      waiting = false,
      ending = false,
      negotiating = false,
      stopped = false,
      pending = 0,
      negotiationTimer = 0;
    const ok = (mark, client) => !stopped && current() && mark === run && pc === client;
    function setIdle() {
      if (!latest) return;
      const connected = pc?.connectionState === "connected";
      const joining = latest.local || waiting;
      const visible =
        connected && latest.devices?.camera && remote.srcObject && remote.readyState >= 2;
      stage.classList.toggle("vv-video-on", !!visible);
      remote.hidden = !visible;
      splash.hidden = !!visible;
      self.hidden = !live.video;
      join.hidden = joining;
      disconnect.hidden = !joining;
      disconnect.disabled = ending;
      mic.hidden = cam.hidden = listen.hidden = !connected;
      mic.textContent = live.audio ? "Turn microphone off" : "Turn microphone on";
      cam.textContent = live.video ? "Turn camera off" : "Turn camera on";
      listen.textContent = sound.muted ? "Listen" : "Mute sound";
      join.textContent = latest.peer ? "Join call" : "Connect call";
      for (const [btn, on] of [
        [mic, !!live.audio],
        [cam, !!live.video],
        [listen, !sound.muted],
      ])
        btn.setAttribute("aria-pressed", String(on));
      const subtitle = get(".vv-splash p");
      if (connected) {
        info.textContent =
          "Connected · Other microphone " + (latest.devices?.microphone ? "on" : "off");
        subtitle.textContent = latest.devices?.camera
          ? "Waiting for video…"
          : "The other camera is off.";
      } else if (joining) {
        info.textContent = latest.peer ? "Connecting…" : "Waiting for the other person to connect.";
        subtitle.textContent = "Your camera and microphone are off.";
      } else {
        info.textContent = latest.peer
          ? "The other person is ready to call."
          : "Camera and microphone are off.";
        subtitle.textContent = "Stay in chat or connect for local audio and video.";
      }
    }
    function closePeer() {
      run++;
      pending = 0;
      clearTimeout(negotiationTimer);
      const prior = pc;
      pc = null;
      for (const kind of ["audio", "video"]) {
        const track = live[kind];
        live[kind] = null;
        if (track) {
          track.onended = null;
          track.stop();
        }
      }
      for (const node of [remote, sound, self]) {
        node.srcObject?.getTracks().forEach((t) => t.stop());
        node.srcObject = null;
        node.hidden = true;
        node.muted = true;
      }
      if (prior) {
        prior.onconnectionstatechange = prior.ontrack = null;
        prior.close();
      }
      negotiating = false;
      waiting = false;
      mic.disabled = cam.disabled = false;
    }
    const message = (operation, extra = {}) =>
      send({ action: "media", operation, generation: latest.generation, ...extra });
    async function hangup(reason = "") {
      if (ending || stopped) return;
      ending = true;
      closePeer();
      setIdle();
      const result = await message("disconnect");
      ending = false;
      if (stopped || !current()) return;
      if (reason) error(reason);
      else if (!result)
        error(
          "Your devices stopped. The visit could not confirm disconnection. Leave the room if the connection does not recover.",
        );
      setIdle();
    }
    function gathered(client) {
      if (client.iceGatheringState === "complete") return Promise.resolve();
      return new Promise((resolve, reject) => {
        const timer = setTimeout(() => done(false), 7500);
        function change() {
          if (client.iceGatheringState === "complete") done(true);
        }
        function done(complete) {
          clearTimeout(timer);
          client.removeEventListener("icegatheringstatechange", change);
          if (complete) resolve();
          else reject(Error("Call negotiation timed out."));
        }
        client.addEventListener("icegatheringstatechange", change);
        change();
      });
    }
    function begin(mark) {
      const client = new RTCPeerConnection({ iceServers: [], bundlePolicy: "max-bundle" });
      pc = client;
      client.onconnectionstatechange = () => {
        if (!ok(mark, client)) return;
        if (client.connectionState === "connected") clearTimeout(negotiationTimer);
        if (["disconnected", "failed", "closed"].includes(client.connectionState)) {
          void hangup("The call disconnected. Chat is still available.");
          return;
        }
        setIdle();
      };
      client.ontrack = (e) => {
        if (!ok(mark, client)) {
          e.track.stop();
          return;
        }
        const node = e.track.kind === "audio" ? sound : remote;
        node.srcObject = new MediaStream([e.track]);
        node.onplaying = () => {
          if (ok(mark, client)) setIdle();
        };
        void node.play().catch(() => {});
      };
      negotiationTimer = setTimeout(() => {
        if (ok(mark, client))
          void hangup("No local audio and video connection. You can stay in chat or reconnect.");
      }, 24000);
      return client;
    }
    async function negotiate() {
      if (stopped || negotiating || ending || !latest?.local || !latest.peer || !current()) return;
      if (!staff && !latest.remote) return;
      if (pc && (!staff || pc.remoteDescription || !latest.remote)) return;
      negotiating = true;
      const mark = run;
      try {
        const client = pc || begin(mark);
        if (staff && latest.remote) {
          await client.setRemoteDescription({ type: "answer", sdp: latest.remote });
          return;
        }
        if (staff) {
          for (const kind of ["audio", "video"])
            client.addTransceiver(kind, { direction: "sendrecv" });
        } else {
          await client.setRemoteDescription({ type: "offer", sdp: latest.remote });
          if (!ok(mark, client)) return;
          for (const t of client.getTransceivers()) t.direction = "sendrecv";
        }
        const local = await (staff ? client.createOffer() : client.createAnswer());
        if (!ok(mark, client)) return;
        await client.setLocalDescription(local);
        await gathered(client);
        if (!ok(mark, client)) return;
        const sdp = client.localDescription?.sdp;
        if (!sdp?.includes("a=candidate:")) throw Error("No local network available.");
        const published = await message("publish", { sdp });
        if (!published && ok(mark, client)) throw Error("Could not negotiate the connection.");
      } catch {
        if (run === mark && current() && !stopped)
          void hangup("Unable to connect this browser locally. Visit chat is still open.");
      } finally {
        if (mark === run) negotiating = false;
      }
    }
    const indicators = () => message("devices", { microphone: !!live.audio, camera: !!live.video });
    async function toggle(kind, button) {
      if (!current() || !pc || pc.connectionState !== "connected" || stopped || pending) return;
      const client = pc,
        mark = run;
      const sender = client.getTransceivers().find((t) => t.receiver.track.kind === kind)?.sender;
      if (!sender) return;
      pending++;
      button.disabled = true;
      error("");
      let stream;
      try {
        const old = live[kind];
        if (old) {
          old.onended = null;
          old.stop();
          live[kind] = null;
          if (kind === "video") self.srcObject = null;
          await sender.replaceTrack(null);
        } else {
          stream = await navigator.mediaDevices.getUserMedia({
            audio: kind === "audio",
            video:
              kind === "video"
                ? { width: { ideal: 960 }, height: { ideal: 540 }, facingMode: "user" }
                : false,
          });
          if (!ok(mark, client)) return;
          const track = stream.getTracks().find((t) => t.kind === kind);
          if (!track) throw Error("Device unavailable");
          await sender.replaceTrack(track);
          if (!ok(mark, client)) return;
          live[kind] = track;
          if (kind === "video") {
            self.srcObject = stream;
            void self.play().catch(() => {});
          }
          track.onended = () => {
            if (!ok(mark, client) || live[kind] !== track) return;
            live[kind] = null;
            if (kind === "video") self.srcObject = null;
            setIdle();
            void indicators();
          };
        }
        if (!ok(mark, client)) return;
        setIdle();
        if (!(await indicators()) && ok(mark, client))
          void hangup("Could not confirm device status. Devices were turned off.");
      } catch {
        if (ok(mark, client))
          error(
            `Unable to use the ${kind === "audio" ? "microphone" : "camera"}. Check permission and device availability. You can stay in chat.`,
          );
      } finally {
        stream?.getTracks().forEach((t) => {
          if (live[kind] !== t) t.stop();
        });
        if (ok(mark, client)) {
          pending--;
          button.disabled = false;
          setIdle();
        }
      }
    }
    join.onclick = async () => {
      if (!latest || waiting || stopped || ending) return;
      error("");
      waiting = true;
      setIdle();
      try {
        await message("connect");
      } finally {
        if (!stopped) {
          waiting = false;
          setIdle();
        }
      }
    };
    disconnect.onclick = () => void hangup();
    mic.onclick = () => void toggle("audio", mic);
    cam.onclick = () => void toggle("video", cam);
    listen.onclick = async () => {
      if (!pc || stopped) return;
      sound.muted = !sound.muted;
      if (!sound.muted)
        try {
          await sound.play();
        } catch {
          sound.muted = true;
          error("Playback is unavailable. Check your audio output.");
        }
      if (!stopped) setIdle();
    };
    return {
      update(data) {
        if (!data.media || stopped) return;
        if (latest && latest.generation !== data.media.generation) closePeer();
        latest = data.media;
        setIdle();
        void negotiate();
      },
      stop() {
        stopped = true;
        closePeer();
      },
    };
  };
})();
