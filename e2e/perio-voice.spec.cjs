"use strict";
const { test, expect } = require("./practice.cjs"),
  { fakeSpeech, speak } = require("./speech.cjs");
async function exam({ click, fill, modal, save }) {
  await click("Chart");
  await click("Periodontal");
  await click("New exam");
  await fill("Provider", "Dr. Example");
  await modal.getByLabel(/enter gingival margins/).check();
  await save("Start chart");
}
async function command(p, text) {
  const field = p.modal.getByLabel("Chart command");
  await field.fill(text);
  await field.press("Enter");
}
test("apply reviewed commands as one undo and keep transcription out of the saved exam", async ({
  practice: p,
  page,
}) => {
  const { click, button, modal, shot, api } = p;
  await exam(p);
  const site = button("Tooth 1 DB Depth");
  await site.click();
  await page.keyboard.press("2");
  await site.click();
  await click("Voice & commands");
  await expect(modal).toContainText("Alex Rivera");
  const draft = button("Apply readings to draft", modal),
    status = modal.locator(".vc-feedback"),
    next = modal.locator(".vc-position");
  await expect(draft).toBeDisabled();
  await command(p, "Depth 4 three two");
  await expect(next).toContainText("Tooth 2");
  await expect(modal.locator(".vc-replace")).toContainText("DB");
  await command(p, "margin -2 0 -1");
  await command(p, "mark bleeding");
  await command(p, "mobility 3");
  await click("Undo command");
  await expect(modal.locator(".vc-queue")).not.toContainText("Mobility");
  await command(p, "depth 4 99 3");
  await expect(status).toContainText("Rejected");
  await expect(next).toContainText("Tooth 3");
  await expect(modal.locator(".vc-queue tbody tr")).toHaveCount(7);
  await click("Dismiss rejected phrase");
  await modal.locator("#vc-root").evaluate((el) => el.scrollIntoView({ block: "start" }));
  await shot("voice-review");
  await modal.getByLabel(/checked every proposed/).check();
  await draft.click();
  await expect(modal).toBeHidden();
  await expect(site).toHaveText("4");
  await expect(button("Tooth 2 DB Margin")).toHaveText("-2");
  await expect(button("Tooth 3 DB Bleeding")).toHaveText("Y");
  await click("Undo");
  await expect(site).toHaveText("2");
  await expect(button("Tooth 2 DB Margin")).toHaveText("·");
  await click("Redo");
  await expect(site).toHaveText("4");
  expect((await api("state")).perio_exams[0].teeth).toHaveLength(0);
  await click("Save draft");
  await expect(page.locator("#notice")).toContainText("Draft saved");
  const result = (await api("state")).perio_exams[0];
  expect(result.status).toBe("draft");
  expect(result.teeth).toHaveLength(3);
  expect(JSON.stringify(result)).not.toContain("Depth 4 three");
});
test("accept only final local speech, stop on an unknown phrase and ignore duplicate or late results", async ({
  practice: p,
  page,
}) => {
  await exam(p);
  await fakeSpeech(page);
  await p.click("Voice & commands");
  await p.click("Start listening");
  const active = p.modal.locator("[data-mic-status]"),
    measure = p.modal.locator(".vc-queue tbody tr");
  await expect(active).toContainText("Listening on this device");
  expect(await page.evaluate(() => window.simulatedSpeech.settings)).toEqual({
    lang: "en-US",
    local: true,
    quality: "command",
    continuous: true,
    interim: false,
  });
  await page.evaluate(() => simulatedSpeech.last.phrase("3 2 1", false));
  await expect(measure).toHaveCount(0);
  await speak(page, "tooth six", "depth three three four");
  await expect(measure).toHaveCount(3);
  await page.evaluate(() => {
    const r = simulatedSpeech.last;
    r.send({ resultIndex: 0, results: r.results });
  });
  await expect(measure).toHaveCount(3);
  await speak(page, "no calculus", "stop listening", "depth four");
  await expect(active).toContainText("Microphone off");
  await expect(measure).toHaveCount(4);
  await p.click("Start listening");
  await speak(page, "depth 3 1 4", "3.5", "3");
  await expect(p.modal.locator(".vc-feedback")).toContainText("Rejected");
  await expect(measure).toHaveCount(7);
  await expect(active).toContainText("Microphone off");
  expect(await page.evaluate(() => simulatedSpeech.stopped)).toBe(2);
  await p.click("Cancel");
  await expect(p.modal.locator("#vc-root")).toHaveCount(0);
  await expect(p.button("Tooth 6 DB Depth")).toHaveText("·");
  await p.click("Voice & commands");
  await expect(measure).toHaveCount(0);
});
test("work without a cloud recognizer and require separate installation, activation and foreground access on a phone", async ({
  page,
  practice: p,
}) => {
  await exam(p);
  await fakeSpeech(page, "no-local-flag");
  await p.click("Voice & commands");
  await p.click("Start listening");
  const status = p.modal.locator("[data-mic-status]");
  await expect(status).toContainText("unavailable");
  expect(await page.evaluate(() => simulatedSpeech.started)).toBe(0);
  await page.evaluate(() => {
    simulatedSpeech.mode = "downloadable";
  });
  await p.click("Start listening");
  await expect(status).toContainText("requires a download");
  await p.click("Install English speech pack");
  await expect(status).toContainText("ready");
  expect(await page.evaluate(() => simulatedSpeech.started)).toBe(0);
  await page.setViewportSize({ width: 390, height: 844 });
  await command(p, "depth 3 2 3");
  await p.click("Start listening");
  await expect(status).toContainText("Listening on");
  await page.evaluate(() => window.dispatchEvent(new Event("blur")));
  await expect(status).toContainText("background");
  await speak(page, "3 2 3");
  await expect(p.modal.locator(".vc-queue tbody tr")).toHaveCount(3);
  expect(await p.modal.evaluate((x) => x.scrollWidth <= x.clientWidth + 1)).toBe(true);
  await p.shot("voice-phone");
  await p.click("Cancel");
});
test("late permission and recognizer callbacks cannot write into another patient or a fresh login", async ({
  page,
  practice: p,
}) => {
  await exam(p);
  await fakeSpeech(page, "later");
  await p.click("Voice & commands");
  await p.click("Start listening");
  await expect(p.modal.locator("[data-mic-status]")).toContainText("Checking");
  await p.click("Cancel");
  await page.evaluate(() => simulatedSpeech.grant("available"));
  await expect(p.modal).toBeHidden();
  expect(await page.evaluate(() => simulatedSpeech.started)).toEqual(0);
  await page.evaluate(() => {
    simulatedSpeech.mode = "available";
  });
  await p.click("Voice & commands");
  await p.click("Start listening");
  await speak(page, "depth 1 2");
  await page.evaluate(() => workspace.go("Patients", "Overview", 4));
  await expect(p.modal).toBeHidden();
  expect(await page.evaluate(() => simulatedSpeech.stopped)).toBe(1);
  await speak(page, "2 2");
  await expect(page.locator("body")).not.toContainText("depth 1 2");
  await p.click("Sign out");
  await expect(page.locator("#vc-root")).toHaveCount(0);
});
test("expire a listening period, reject delayed events, and invalidate a pending batch on a changed exam", async ({
  page,
  practice: p,
}) => {
  await exam(p);
  await page.clock.install();
  await fakeSpeech(page);
  await p.click("Voice & commands");
  await p.click("Start listening");
  await speak(page, "depth two three two");
  await page.clock.fastForward(90010);
  await expect(p.modal.locator("[data-mic-status]")).toContainText("90-second limit");
  await speak(page, "1 2 3");
  await expect(p.modal.locator(".vc-queue tbody tr")).toHaveCount(3);
  await p.click("Start listening");
  const { patient_id, revision, provider, exam_date, teeth, id } = (await p.api("state"))
    .perio_exams[0];
  await p.api(
    `perio-exams/${id}`,
    { patient_id, revision, provider, exam_date, teeth, notes: "Reviewed on another desk" },
    "PUT",
  );
  await page.evaluate(() => load());
  await expect(p.modal).toBeHidden();
  await expect(page.locator("#notice")).toContainText("The chart changed");
  await speak(page, "3 3 3");
  expect(await page.evaluate(() => simulatedSpeech.stopped)).toBe(2);
  const examAfter = (await p.api("state")).perio_exams[0];
  expect(examAfter).toMatchObject({ notes: "Reviewed on another desk", teeth: [] });
});
test("read back only through a local voice while listening is stopped", async ({
  page,
  practice: p,
}) => {
  await exam(p);
  await fakeSpeech(page);
  await page.evaluate(() => {
    const speaker = {
      getVoices: () => [{ lang: "en-US", localService: false, name: "External" }],
      speak: (l) => (simulatedSpeech.spoken = { text: l.text, local: l.voice?.localService }),
      cancel: () => (simulatedSpeech.cancelled = true),
    };
    Object.defineProperty(window, "speechSynthesis", { value: speaker, configurable: true });
    Object.defineProperty(window, "SpeechSynthesisUtterance", {
      value: class {
        constructor(text) {
          this.text = text;
        }
      },
      configurable: true,
    });
  });
  await p.click("Voice & commands");
  await command(p, "depth four two three");
  await p.click("Read last entry");
  await expect(p.modal).toContainText("No local English voice");
  expect(await page.evaluate(() => simulatedSpeech.spoken)).toBeUndefined();
  await page.evaluate(() => {
    speechSynthesis.getVoices = () => [{ lang: "en-GB", localService: true, name: "Device" }];
  });
  await p.click("Start listening");
  await speak(page, "read back");
  const { spoken, stopped } = await page.evaluate(() => ({
    spoken: simulatedSpeech.spoken,
    stopped: simulatedSpeech.stopped,
  }));
  expect(spoken.local).toBe(true);
  expect(spoken.text).toContain("Tooth 1, D B, Depth, 4");
  expect(spoken.text).not.toContain("Rivera");
  expect(stopped).toBe(1);
  await p.click("Cancel");
  await expect(p.modal).not.toBeVisible();
  await expect.poll(() => page.evaluate(() => simulatedSpeech.cancelled)).toBe(true);
});
