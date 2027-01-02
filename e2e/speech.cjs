"use strict";
// Browser API stand-in. No test requests access to the workstation microphone.
async function fakeSpeech(page, scenario = "available") {
  await page.evaluate(function (mode) {
    const data = (window.simulatedSpeech = {
      mode,
      started: 0,
      stopped: 0,
      asked: [],
      installed: 0,
    });
    class Recognition {
      static async available(options) {
        data.asked.push(options);
        if (data.mode === "later")
          return new Promise((r) => {
            data.grant = r;
          });
        return data.mode;
      }
      static async install(options) {
        if (!options.processLocally) throw Error("Installation must be local");
        data.installed++;
        data.mode = "available";
        return true;
      }
      constructor() {
        if (data.mode !== "no-local-flag") this.processLocally = false;
        this.quality = "command";
        this.results = [];
        data.last = this;
      }
      start() {
        if (!this.processLocally) throw Error("Remote fallback attempted");
        data.started++;
        data.settings = {
          lang: this.lang,
          local: this.processLocally,
          quality: this.quality,
          continuous: this.continuous,
          interim: this.interimResults,
        };
        this.send = this.onresult;
        this.onstart();
      }
      abort() {
        data.stopped++;
      }
      phrase(text, done = true) {
        const row = Object.assign([{ transcript: text }], { isFinal: done });
        const index = this.results.length;
        if (done) this.results.push(row);
        this.send({ resultIndex: index, results: done ? this.results : [...this.results, row] });
      }
    }
    Object.defineProperty(window, "SpeechRecognition", { configurable: true, value: Recognition });
  }, scenario);
}
async function speak(page, ...phrases) {
  await page.evaluate((values) => {
    for (const p of values) window.simulatedSpeech.last.phrase(p);
  }, phrases);
}
module.exports = { fakeSpeech, speak };
