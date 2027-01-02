"use strict";
const { test, expect } = require("./practice.cjs");
test.use({
  launchOptions: { args: ["--use-fake-device-for-media-stream", "--use-fake-ui-for-media-stream"] },
});
async function open(page, p, layout = 0) {
  await p.click("Imaging");
  await p.click("Camera");
  await page.getByRole("combobox", { name: "Photo sequence" }).selectOption(String(layout));
  await p.click("Open camera workspace");
  const room = page.locator("#cam-room");
  await expect(room).toBeVisible();
  await expect(room).toContainText("Alex Rivera");
  return room;
}
async function sample(page, color = "#a54b54") {
  const rgb = await page.evaluate((color) => {
    const canvas = document.createElement("canvas");
    canvas.width = 320;
    canvas.height = 200;
    const ctx = canvas.getContext("2d");
    ctx.fillStyle = color;
    ctx.fillRect(0, 0, 320, 200);
    ctx.fillStyle = "#e8e0c3";
    ctx.fillRect(0, 0, 100, 130);
    return canvas.toDataURL().split(",")[1];
  }, color);
  return { name: "example.png", mimeType: "image/png", buffer: Buffer.from(rgb, "base64") };
}
async function choose(room, img) {
  await room.locator("#cam-file").setInputFiles(img);
  await expect(room.locator(".cam-state")).toContainText("Review frame");
}
async function consent(room) {
  await room.getByLabel("I have permission").check();
  await room.getByLabel("I reviewed the patient").check();
}
test("a guided session uses video only after permission, freezes with Space, preserves a retake and files unchanged originals with orientation", async ({
  page,
  practice: p,
}) => {
  test.setTimeout(24000);
  const before = await p.api("state");
  const room = await open(page, p, 1);
  const trackInfo = () => page.evaluate(() => window.captures.map((t) => [t.kind, t.readyState]));
  await page.evaluate(() => {
    const api = navigator.mediaDevices,
      call = api.getUserMedia.bind(api);
    window.captures = [];
    api.getUserMedia = async (data) => {
      const media = await call(data);
      window.captures.push(...media.getTracks());
      return media;
    };
  });
  await expect(room.locator("video")).toBeHidden();
  expect(await trackInfo()).toEqual([]);
  await p.click("Start camera");
  await expect(p.button("Freeze frame", room)).toBeEnabled();
  expect(await trackInfo()).toEqual([["video", "live"]]);
  await room.locator(".cam-live").press("Space");
  await expect(room.locator(".cam-state")).toContainText("Review frame");
  await room.getByLabel("Tooth (Universal)").fill("8");
  await room.getByLabel("Image note").fill("Fictional view");
  await p.click("Rotate 90°");
  await p.click("Mirror");
  await p.shot("cam-freeze");
  const preview = room.locator(".cam-live canvas");
  const final = await preview.evaluate((c) => c.toDataURL());
  await p.click("Keep photo");
  await expect(room.locator(".cam-count")).toContainText("Front bite");
  await p.click("Stop camera");
  expect(await trackInfo()).toEqual([["video", "ended"]]);
  await room.locator("[data-slot='0']").click();
  await p.click("Retake");
  await choose(room, await sample(page));
  await p.click("Discard frame");
  expect((await preview.evaluate((c) => c.toDataURL())) === final).toBeTruthy();
  await room.locator("[data-slot='3']").click();
  await choose(room, await sample(page));
  await p.click("Keep photo");
  await room.getByRole("combobox", { name: "Today’s appointment" }).selectOption({ index: 1 });
  await consent(room);
  await expect(p.button("File photos", room)).toBeEnabled();
  await room.locator("[data-slot='3']").click();
  await room.getByLabel("Image note").fill("Fictional upper view");
  await expect(p.button("File photos", room)).toBeDisabled();
  await consent(room);
  await p.shot("cam-series");
  await p.click("File photos");
  await expect(room).toHaveCount(0);
  await expect(p.button("Review series")).toBeVisible();
  const state = await p.api("state");
  expect(state.documents).toHaveLength(2);
  const series = state.image_series[0],
    one = series.slots[0];
  expect(series.slots.map((o) => !!o.document_id)).toEqual([true, false, false, true, false]);
  expect(one).toMatchObject({ label: "Right bite", rotation: 90, flip_x: true, tooth: "8" });
  expect(series.appointment_id).toBe(2);
  expect(state.camera_acquisitions[0].series_id).toBe(series.id);
  const original = state.documents.find((d) => d.id === one.document_id);
  expect(original.note).toBe("Fictional view");
  const check = await page.evaluate(
    async ({ d, final }) => {
      const im = new Image();
      im.src = await window.enamelImages.source(d);
      await im.decode();
      const out = document.createElement("canvas");
      out.width = im.naturalHeight;
      out.height = im.naturalWidth;
      const ctx = out.getContext("2d");
      ctx.translate(out.width / 2, out.height / 2);
      ctx.rotate(Math.PI / 2);
      ctx.scale(-1, 1);
      ctx.drawImage(im, -out.height / 2, -out.width / 2);
      return out.toDataURL() === final;
    },
    { d: original, final },
  );
  expect(check).toBeTruthy();
  for (const k of ["patients", "procedures", "appointments", "ledger"])
    expect(state[k]).toEqual(before[k]);
  await p.click("Camera");
  await p.click("View details");
  await expect(page.locator("#work-paper")).toContainText("Upper occlusal");
  await p.click("Close preview");
  await p.click("Open series");
  await p.click("Review series");
  await expect(p.modal).toContainText("Right bite");
});
test("a denied camera still supports a local photo on a phone, and cancelling discards that session", async ({
  page,
  practice: p,
}) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await p.click("Menu");
  const room = await open(page, p);
  await page.evaluate(() => {
    navigator.mediaDevices.getUserMedia = async () => {
      throw new DOMException("Denied", "NotAllowedError");
    };
  });
  await p.click("Start camera");
  await expect(room.getByRole("alert")).toContainText("Unable to start");
  await choose(room, await sample(page));
  await p.click("Keep photo");
  await room.getByLabel("Provider", { exact: true }).fill("Dr. Morgan");
  await consent(room);
  await p.shot("cam-phone");
  expect(await room.evaluate((el) => el.scrollWidth <= el.clientWidth + 1)).toBeTruthy();
  await p.button("Close", room).click();
  await expect(room).toContainText("Discard all unsaved");
  await p.click("Stay");
  await expect(room.locator(".cam-state")).toContainText("Retained");
  await page.keyboard.press("Escape");
  await p.click("Discard photos");
  await expect(room).toHaveCount(0);
  expect((await p.api("state")).documents).toEqual([]);
});
test("a device arriving after sign-out is stopped and unsaved image bytes are never posted", async ({
  page,
  practice: p,
}) => {
  const room = await open(page, p);
  const requests = [];
  page.on("request", (r) => {
    if (r.url().includes("/api/capture/")) requests.push(r.url());
  });
  await page.evaluate(() => {
    navigator.mediaDevices.getUserMedia = () =>
      new Promise((resolve) => {
        window.latePhoto = document.createElement("canvas").captureStream(1);
        window.photoReady = () => resolve(window.latePhoto);
      });
  });
  await p.click("Start camera");
  await expect(room.locator(".cam-state")).toContainText("Starting");
  await page.evaluate(() => window.enamelLogout());
  await expect(room).toHaveCount(0);
  await page.evaluate(() => window.photoReady());
  await expect
    .poll(() => page.evaluate(() => window.latePhoto.getVideoTracks()[0].readyState))
    .toBe("ended");
  expect(requests).toEqual([]);
});
test("switching charts discards retained views and stops a live camera before a new chart can display them", async ({
  page,
  practice: p,
}) => {
  const room = await open(page, p, 1);
  await choose(room, await sample(page));
  await p.click("Keep photo");
  await p.click("Start camera");
  await expect(p.button("Freeze frame", room)).toBeEnabled();
  await page.evaluate(() => {
    window.lastCamera = document.querySelector("#cam-room video").srcObject.getVideoTracks()[0];
    workspace.go("Imaging", "Documents", 4);
  });
  await expect(room).toHaveCount(0);
  expect(await page.evaluate(() => window.lastCamera.readyState)).toBe("ended");
  await p.click("Take photos");
  await p.click("Open camera workspace");
  await expect(room).toContainText("Jamie Chen");
  await expect(room.locator(".cam-state")).toHaveText("Camera off");
  await expect(room.locator(".cam-progress")).toContainText("0 / 1");
  expect((await p.api("state")).camera_acquisitions).toEqual([]);
});
test("a duplicate blocks the entire photo series and can be reviewed before approving a separate copy", async ({
  page,
  practice: p,
}) => {
  const room = await open(page, p, 1),
    image = await sample(page);
  for (const n of [0, 1]) {
    await choose(room, image);
    await p.click("Keep photo");
    await expect(room.locator(".cam-progress")).toContainText(`${n + 1} / 5`);
  }
  await room.getByLabel("Provider", { exact: true }).fill("Dr. Morgan");
  await consent(room);
  await p.click("File photos");
  await expect(room.getByRole("alert")).toContainText("matches another original");
  const failed = await p.api("state");
  expect(failed.documents).toEqual([]);
  expect(failed.image_series).toEqual([]);
  await expect(p.button("File photos", room)).toBeDisabled();
  await room.getByLabel("Allow a separate copy").check();
  await consent(room);
  await p.click("File photos");
  await expect(room).toHaveCount(0);
  const result = await p.api("state");
  expect(result.documents).toHaveLength(2);
  expect(result.camera_acquisitions[0].allow_duplicates).toBe(true);
});
