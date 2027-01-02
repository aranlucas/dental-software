"use strict";
const { test, expect } = require("./practice.cjs");
async function prepare(page, mode = "normal") {
  await page.evaluate((mode) => {
    Object.defineProperty(navigator, "platform", { configurable: true, value: "MacIntel" });
    const info = (window.nativeTest = { mode, calls: [], paused: false });
    window.SpeechRecognition = class {
      constructor() {
        info.browser = true;
        throw Error("Do not select a browser engine");
      }
    };
    window.__TAURI__ = {
      core: {
        invoke: async (name, { operation, nonce, command, sessionToken }) => {
          if (name !== "local_speech") throw Error("Unknown operation");
          info.calls.push({
            operation,
            nonce,
            command,
            valid: sessionToken === (operation === "cancel" ? null : window.enamelSessionToken),
          });
          if (operation === "cancel") return { state: "closed" };
          if (info.mode === "deny") return { state: "failed", error: "not-allowed" };
          if (info.mode === operation) {
            await new Promise((resolve) => {
              info.paused = true;
              info.resume = resolve;
            });
            info.paused = false;
          }
          if (operation === "reserve") return { state: "ready" };
          if (operation === "start") return { state: "listening" };
          if (operation === "finish") {
            info.finishing = true;
            return { state: "finishing" };
          }
          if (info.mode === "revoke") throw Error("Session expired");
          if (info.finishing || info.mode === "poll")
            return {
              state: "final",
              text: command ? "depth 4 three two" : "Fictional speech <em>with markup</em>.",
            };
          return { state: "listening" };
        },
      },
    };
  }, mode);
}
async function progressNote(p) {
  await p.click("Chart");
  await p.click("Progress notes");
  await p.click("New progress note");
  await p.fill("Note title", "On-device entry");
  await p.click("Dictate or paste text");
}
const status = (page) => page.locator("[data-mic-status]");
const calls = (page) => page.evaluate(() => nativeTest.calls);
test("a macOS final transcript stays in review until the clinician approves it", async ({
  page,
  practice: p,
}) => {
  await prepare(page);
  await progressNote(p);
  const dialog = page.locator("#dictation"),
    add = dialog.getByLabel("Text to add");
  expect(await calls(page)).toHaveLength(0);
  await p.click("Start listening");
  await expect(status(page)).toContainText("Listening on this Mac");
  await expect(add).toHaveValue("");
  await p.shot("native-phrase");
  await p.click("Stop listening");
  await expect(add).toHaveValue("Fictional speech <em>with markup</em>.");
  await expect(dialog.locator("em")).toHaveCount(0);
  const history = await calls(page),
    ops = history.map((c) => c.operation);
  expect(ops.slice(0, 2)).toEqual(["reserve", "start"]);
  expect(ops).toContain("finish");
  expect(ops.at(-1)).toBe("cancel");
  expect(history.every((c) => c.valid && !c.command)).toBe(true);
  expect(new Set(history.map((c) => c.nonce)).size).toBe(1);
  await expect(p.button("Insert reviewed text")).toBeDisabled();
  await dialog.getByLabel(/I checked each/).check();
  await p.click("Insert reviewed text");
  await expect(p.modal.getByLabel("Note text")).toHaveValue(
    "Fictional speech <em>with markup</em>.",
  );
  expect((await p.api("state")).note_drafts).toHaveLength(0);
  expect(await page.evaluate(() => !!nativeTest.browser)).toBe(false);
});
test("permission denial and revocation stop native listening and leave typing available", async ({
  page,
  practice: p,
}) => {
  await prepare(page, "deny");
  await progressNote(p);
  const add = page.locator("#dictation").getByLabel("Text to add");
  await add.fill("Keep my text");
  await p.click("Start listening");
  await expect(status(page)).toContainText("denied");
  await page.evaluate(() => {
    nativeTest.mode = "revoke";
  });
  await p.click("Start listening");
  await expect(status(page)).toContainText("unavailable");
  await expect(add).toBeEditable();
  await expect(add).toHaveValue("Keep my text");
  const history = await calls(page);
  expect(history.some((c) => c.operation === "cancel")).toBe(true);
  expect(new Set(history.map((c) => c.nonce)).size).toBe(2);
  expect(await page.evaluate(() => !!nativeTest.browser)).toBe(false);
});
test("backgrounding during native reservation prevents a late start and discards delayed results", async ({
  page,
  practice: p,
}) => {
  await prepare(page, "reserve");
  await progressNote(p);
  await p.click("Start listening");
  await page.waitForFunction(() => nativeTest.paused);
  await page.evaluate(() => {
    window.dispatchEvent(new Event("blur"));
    nativeTest.resume();
  });
  await expect
    .poll(async () => (await calls(page)).filter((c) => c.operation === "cancel").length)
    .toBeGreaterThan(1);
  expect((await calls(page)).some((c) => c.operation === "start")).toBe(false);
  await page.evaluate(() => {
    nativeTest.mode = "poll";
  });
  await p.click("Start listening");
  await page.waitForFunction(() => nativeTest.paused);
  await page.evaluate(() => {
    window.dispatchEvent(new Event("blur"));
    nativeTest.resume();
  });
  await expect(status(page)).toContainText("background");
  await expect(page.locator("#dictation").getByLabel("Text to add")).toHaveValue("");
  await expect(page.locator("body")).not.toContainText("Fictional speech");
});
test("macOS periodontal speech queues measurements for review without persisting them", async ({
  page,
  practice: p,
}) => {
  await prepare(page);
  await p.click("Chart");
  await p.click("Periodontal");
  await p.click("New exam");
  await p.fill("Provider", "Dr. Example");
  await p.modal.getByLabel(/enter gingival margins/).check();
  await p.save("Start chart");
  await p.click("Voice & commands");
  await p.click("Start listening");
  await expect(status(page)).toContainText("Listening on this Mac");
  await p.click("Stop listening");
  await expect(p.modal.locator(".vc-queue tbody tr")).toHaveCount(3);
  expect((await calls(page)).every((c) => c.command && c.valid)).toBe(true);
  expect((await p.api("state")).perio_exams[0].revision).toBe(1);
});
