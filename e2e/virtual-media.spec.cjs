"use strict";
const { test, expect } = require("./practice.cjs");
const { openVisit } = require("./virtual-room.cjs");
test.use({
  launchOptions: { args: ["--use-fake-device-for-media-stream", "--use-fake-ui-for-media-stream"] },
});
const connect = async (p, guest, host, visitor) => {
  await p.button("Connect call", host).click();
  await expect(p.button("Join call", visitor)).toBeVisible();
  await expect(p.button("Turn microphone on", host)).toBeHidden();
  await p.button("Join call", guest).click();
  await expect(host.locator(".vv-av-info")).toContainText("Connected", { timeout: 12000 });
  await expect(visitor.locator(".vv-av-info")).toContainText("Connected", { timeout: 12000 });
};
async function instruments(page) {
  await page.evaluate(() => {
    window.visitTracks = [];
    const device = navigator.mediaDevices;
    const original = device.getUserMedia.bind(device);
    device.getUserMedia = async (data) => {
      const stream = await original(data);
      window.visitTracks.push(...stream.getTracks());
      return stream;
    };
  });
}
const tracks = (page) => page.evaluate(() => window.visitTracks.map((t) => [t.kind, t.readyState]));
test("a local peer call uses no device until enabled, passes simulated audio and video and closes the devices on both sides", async ({
  page,
  practice: p,
  practiceURL,
}) => {
  test.setTimeout(50000);
  const { host, guest, visitor, issues, admit } = await openVisit(page, p, practiceURL, true);
  await instruments(page);
  await instruments(guest);
  await expect(p.button("Connect call", host)).toHaveCount(0);
  await admit();
  await connect(p, guest, host, visitor);
  expect(await tracks(page)).toEqual([]);
  expect(await tracks(guest)).toEqual([]);
  await p.button("Turn camera on", host).click();
  await expect(p.button("Turn camera off", host)).toBeVisible();
  await expect(visitor.locator(".vv-remote")).toBeVisible({ timeout: 8000 });
  expect(
    await visitor.locator(".vv-remote").evaluate((v) => v.videoWidth > 0 && v.videoHeight > 0),
  ).toBeTruthy();
  await p.button("Turn microphone on", visitor).click();
  await expect(p.button("Turn microphone off", visitor)).toBeVisible();
  await expect(host.locator(".vv-av-info")).toContainText("Other microphone on");
  await p.button("Listen", host).click();
  await expect(p.button("Mute sound", host)).toBeVisible();
  await expect
    .poll(() =>
      host
        .locator("audio")
        .evaluate(
          (a) => !a.muted && !a.paused && a.srcObject?.getAudioTracks()[0]?.muted === false,
        ),
    )
    .toBe(true);
  await p.button("Turn camera on", visitor).click();
  await expect(host.locator(".vv-remote")).toBeVisible();
  await p.shot("vv-media");
  if (process.env.ENAMEL_EVIDENCE)
    await guest.screenshot({
      path: process.env.ENAMEL_EVIDENCE + "/vv-peer.png",
      animations: "disabled",
    });
  await p.button("Turn camera off", host).click();
  await expect(visitor.locator(".vv-remote")).toBeHidden();
  expect(await tracks(page)).toEqual([["video", "ended"]]);
  await p.button("Disconnect call", host).click();
  await expect(p.button("Connect call", visitor)).toBeVisible();
  expect(await tracks(guest)).toEqual([
    ["audio", "ended"],
    ["video", "ended"],
  ]);
  await expect(visitor.getByRole("log")).toBeVisible();
  await connect(p, guest, host, visitor);
  await p.button("Turn camera on", visitor).click();
  await expect(host.locator(".vv-remote")).toBeVisible();
  await page.evaluate(() => window.enamelLogout());
  await expect(host).toBeEmpty();
  await expect(visitor).toBeEmpty();
  expect((await tracks(guest)).every((row) => row[1] === "ended")).toBeTruthy();
  expect(issues).toEqual([]);
  await guest.close();
});
test("denied camera permission keeps chat available, and a late media result cannot re-open a closed call", async ({
  page,
  practice: p,
  practiceURL,
}) => {
  test.setTimeout(35000);
  const { host, guest, visitor, issues, admit } = await openVisit(page, p, practiceURL);
  await admit();
  await connect(p, guest, host, visitor);
  await guest.evaluate(() => {
    navigator.mediaDevices.getUserMedia = async () => {
      throw new DOMException("Permission denied", "NotAllowedError");
    };
  });
  await p.button("Turn camera on", guest).click();
  await expect(visitor.locator(".vv-error")).toContainText("Unable to use the camera");
  await visitor.getByLabel("Message", { exact: true }).fill("Still here");
  await p.button("Send", guest).click();
  await expect(host.getByRole("log")).toContainText("Still here");
  await page.evaluate(() => {
    navigator.mediaDevices.getUserMedia = () =>
      new Promise((resolve) => {
        const late = document.createElement("canvas").captureStream(1);
        window.late = late;
        window.finishMedia = () => resolve(late);
      });
  });
  await p.button("Turn camera on", host).click();
  await expect(p.button("Turn camera on", host)).toBeDisabled();
  await p.click("End visit");
  await page.evaluate(() => window.finishMedia());
  await expect.poll(() => page.evaluate(() => window.late.getTracks()[0].readyState)).toBe("ended");
  await expect(visitor).toBeEmpty();
  expect(issues).toEqual([]);
  await guest.close();
});
