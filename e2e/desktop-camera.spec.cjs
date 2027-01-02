"use strict";
const { test, expect } = require("./practice.cjs");
async function setup(page, p, style) {
  await page.evaluate((style) => {
    const make = (width, height, color, type) => {
      const canvas = document.createElement("canvas");
      canvas.width = width;
      canvas.height = height;
      const ctx = canvas.getContext("2d");
      ctx.fillStyle = color;
      ctx.fillRect(0, 0, width, height);
      return canvas.toDataURL(type).split(",")[1];
    };
    const preview = make(160, 96, "#18754d", "image/jpeg"),
      still = make(320, 192, "#18754d", "image/png");
    Object.defineProperty(navigator, "platform", { value: "MacIntel", configurable: true });
    window.cameraLog = [];
    window.__TAURI__ = {
      core: {
        async invoke(method, { request, sessionToken }) {
          if (method !== "local_camera") throw Error("Unexpected command");
          const { operation, nonce, patientId } = request;
          window.cameraLog.push({
            operation,
            portrait: request.portrait,
            identity: request.identity,
            nonce,
            patientId,
            serial: request.serial,
            authenticated: !!sessionToken,
          });
          if (operation === "cancel") return { state: "closed" };
          if (style === "denied") return { state: "denied" };
          if (operation === "reserve") return { state: "ready" };
          if (operation === "start") return { state: "waiting" };
          if (operation === "heartbeat") return { state: "live" };
          if (operation === "poll") {
            if (window.disconnectCamera) return { state: "closed" };
            return {
              state: "live",
              serial: 42,
              devices: [{ label: "Synthetic USB", id: "demo" }],
              device: "demo",
              jpeg: preview,
            };
          }
          if (operation === "freeze") {
            const data = {
              serial: request.serial,
              state: "still",
              width: 320,
              height: 192,
              png: still,
            };
            if (style === "pending")
              return new Promise((resolve) => {
                window.completeFreeze = () => resolve(data);
              });
            return data;
          }
          throw Error("Unknown operation");
        },
      },
    };
    navigator.mediaDevices.getUserMedia = async () => {
      window.wrongSource = true;
      throw Error("Wrong camera");
    };
  }, style);
  if (style === "portrait") return;
  await p.click("Imaging");
  await p.click("Camera");
  await p.click("Open camera workspace");
  const room = page.locator("#cam-room");
  expect(await page.evaluate(() => window.cameraLog)).toEqual([]);
  await p.click("Start camera");
  return room;
}
test("Mac camera uses only the authenticated bridge, freezes the displayed frame and files its full resolution", async ({
  page,
  practice: p,
}) => {
  const room = await setup(page, p, "live");
  await expect(p.button("Freeze frame", room)).toBeEnabled();
  await expect(room.locator(".cam-live canvas")).toHaveAttribute("width", "160");
  await expect(room.locator("[name=device]")).toContainText("Synthetic USB");
  await p.click("Freeze frame");
  await expect(p.button("Keep photo", room)).toBeVisible();
  await expect(room.locator(".cam-live canvas")).toHaveAttribute("width", "320");
  await p.click("Keep photo");
  await room.locator("[name=provider]").fill("Dr. Morgan");
  await room.getByLabel("I have permission").check();
  await room.getByLabel("I reviewed the patient").check();
  await p.click("File photos");
  await expect(room).toHaveCount(0);
  const log = await page.evaluate(() => window.cameraLog);
  expect(log.find((x) => x.operation === "freeze").serial).toBe(42);
  expect(log.every((row) => row.nonce === log[0].nonce)).toBeTruthy();
  expect(log.at(-1)).toMatchObject({ operation: "cancel", authenticated: false });
  expect(log.slice(0, -1).every((row) => row.authenticated && row.patientId === 1)).toBeTruthy();
  expect(await page.evaluate(() => window.wrongSource)).toBeFalsy();
  expect((await p.api("state")).camera_acquisitions[0].views[0]).toMatchObject({
    width: 320,
    height: 192,
  });
});
test("Mac camera ignores a late freeze after closing the workspace", async ({
  page,
  practice: p,
}) => {
  const room = await setup(page, p, "pending");
  await p.click("Freeze frame");
  await expect.poll(() => page.evaluate(() => !!window.completeFreeze)).toBe(true);
  await p.button("Close", room).click();
  await expect(room).toHaveCount(0);
  await page.evaluate(() => window.completeFreeze());
  await p.click("Open camera workspace");
  await expect(room.locator(".cam-progress")).toContainText("0 / 1");
  expect((await p.api("state")).documents).toEqual([]);
  expect((await page.evaluate(() => window.cameraLog)).at(-1).operation).toBe("cancel");
});
test("Mac permission denial and a closed camera keep the local photo path available", async ({
  page,
  practice: p,
}) => {
  const room = await setup(page, p, "denied");
  await expect(room.getByRole("alert")).toContainText("Camera stopped");
  await expect(p.button("Use photo file", room)).toBeEnabled();
  await p.button("Close", room).click();
  await p.click("Schedule");
  await setup(page, p, "live");
  await expect(p.button("Freeze frame", room)).toBeEnabled();
  await page.evaluate(() => {
    window.disconnectCamera = true;
  });
  await expect(room.getByRole("alert")).toContainText("Camera stopped");
  await expect(room.locator(".cam-live canvas")).toBeHidden();
});
test("Mac staff picture keeps only a reviewed square crop in identification history", async ({
  page,
  practice: p,
}) => {
  await setup(page, p, "portrait");
  await p.click("Patients");
  await p.click("Overview");
  await p.click("Add picture");
  await p.click("Start camera");
  await expect(p.modal.locator("canvas")).toBeVisible();
  await p.click("Take picture");
  await expect(p.button("Start camera", p.modal)).toBeEnabled();
  const commands = await page.evaluate(() => window.cameraLog);
  expect(commands[0]).toMatchObject({
    operation: "reserve",
    portrait: true,
    identity: { status: "active", name: "Alex Rivera" },
  });
  expect(commands.at(-1).operation).toBe("cancel");
  await p.click("Rotate 90°");
  await p.modal.getByLabel("I have permission", { exact: false }).check();
  await p.modal.getByLabel("I verified the selected patient and crop.").check();
  await p.save("Save picture");
  await expect(page.locator("#portrait-slot img")).toBeVisible();
  const data = await p.api("state");
  expect(data.photo_directory["1"].visible).toBe(true);
  expect(data.documents).toHaveLength(0);
  expect(data.camera_acquisitions).toHaveLength(0);
});
