"use strict";
const { test, expect } = require("./practice.cjs");
async function sample(page, second = false) {
  const encoded = await page.evaluate((other) => {
    const c = document.createElement("canvas");
    c.width = 480;
    c.height = 344;
    const d = c.getContext("2d");
    d.fillStyle = other ? "#b5dcf4" : "#e3f2d5";
    d.fillRect(0, 0, c.width, c.height);
    d.fillStyle = "#006554";
    d.beginPath();
    d.arc(240, 132, 82, 0, 2 * Math.PI);
    d.fill();
    d.fillRect(113, 255, 260, 98);
    d.fillStyle = "#ebfff2";
    d.fillRect(212, 100, 53, 12);
    d.fillRect(233, 80, 12, 53);
    return c.toDataURL("image/png").split(",")[1];
  }, second);
  return { name: "fictional.png", mimeType: "image/png", buffer: Buffer.from(encoded, "base64") };
}
async function overview(p) {
  await p.click("Patients");
  await p.click("Overview");
}
async function add(p, page, other = false) {
  await p.modal.getByLabel("Choose a picture").setInputFiles(await sample(page, other));
  await expect(p.modal.locator("canvas")).toBeVisible();
}
async function confirm(p) {
  await p.modal.getByLabel("I have permission", { exact: false }).check();
  await p.modal.getByLabel("I verified the selected patient and crop.").check();
}
test("save only a reviewed crop, change charts, replace the picture and remove it while retaining change history", async ({
  page,
  practice: p,
}) => {
  await overview(p);
  await p.click("Add picture");
  await add(p, page);
  await p.click("Rotate 90°");
  await p.modal.getByLabel("Zoom").focus();
  await page.keyboard.press("ArrowRight");
  await confirm(p);
  await p.shot("picture-crop");
  await p.save("Save picture");
  await expect(page.locator('#patient-card [data-id-photo="thumb"]')).toBeVisible();
  await expect(page.locator("#portrait-slot img")).toBeVisible();
  await p.shot("picture-chart");
  const state = await p.api("state");
  expect(state.photo_directory["1"].visible).toBe(true);
  expect(JSON.stringify(state)).not.toContain("fictional.png");
  await page.locator("#patient-select").selectOption("4");
  await expect(page.locator("img[data-id-photo]")).toHaveCount(0);
  await page.locator("#patient-select").selectOption("1");
  await p.click("Replace picture");
  await add(p, page, true);
  await confirm(p);
  await p.save("Save picture");
  await p.api(`photos/1/${state.photo_directory["1"].version}/thumb`, undefined, "GET", 409);
  await p.click("Remove picture");
  await p.fill("Reason for removal", "Permission withdrawn");
  await p.modal.getByLabel(/I verified the chart/).check();
  await p.save("Remove picture");
  await expect(page.locator("img[data-id-photo]")).toHaveCount(0);
  await p.click("Picture history");
  await expect(page.locator("#work-paper")).toContainText("Permission withdrawn");
  await expect(page.locator("#work-paper")).toContainText("Replaced");
  await expect(page.locator("#work-paper img")).toHaveCount(0);
});
test("use one frame on a phone, stop the simulated camera on capture and cancel, and clear on logout", async ({
  page,
  practice: p,
}) => {
  await overview(p);
  await page.setViewportSize({ width: 375, height: 742 });
  await page.evaluate(() => {
    const calls = [];
    Object.defineProperty(window, "fictionalCaptures", { value: calls });
    Object.defineProperty(navigator, "mediaDevices", {
      value: {
        getUserMedia: async (options) => {
          const frame = document.createElement("canvas");
          frame.width = 620;
          frame.height = 400;
          const drawing = frame.getContext("2d");
          const stream = frame.captureStream(12);
          const track = stream.getVideoTracks()[0];
          calls.push({ options, track });
          function paint() {
            drawing.fillStyle = "#379877";
            drawing.fillRect(0, 0, 620, 400);
            drawing.fillStyle = "#b3ddcc";
            drawing.fillRect(156, 32, 300, 320);
            if (track.readyState === "live") requestAnimationFrame(paint);
          }
          paint();
          return stream;
        },
      },
    });
  });
  await p.click("Add picture");
  expect(await page.evaluate(() => fictionalCaptures.length)).toBe(0);
  await p.click("Start camera");
  await p.click("Take picture");
  expect(await page.evaluate(() => fictionalCaptures[0].options.audio)).toBe(false);
  expect(await page.evaluate(() => fictionalCaptures[0].track.readyState)).toBe("ended");
  await expect(p.modal.locator("video")).toBeHidden();
  await p.shot("picture-phone");
  expect(await p.modal.evaluate((d) => d.scrollWidth - d.clientWidth)).toBeLessThanOrEqual(1);
  await confirm(p);
  await p.save("Save picture");
  await expect(page.locator("#portrait-slot img")).toBeVisible();
  await p.click("Replace picture");
  await p.click("Start camera");
  await expect(p.button("Take picture")).toBeVisible();
  await p.click("Cancel");
  await expect.poll(() => page.evaluate(() => fictionalCaptures[1].track.readyState)).toBe("ended");
  await p.click("Menu");
  await p.click("Sign out");
  await expect(page.locator("[data-id-photo]")).toHaveCount(0);
  await expect(page.getByLabel("Username")).toBeVisible();
});
test("declined camera permission and bad images recover, and a different operator blocks the stale upload", async ({
  page,
  practice: p,
}) => {
  await overview(p);
  await page.evaluate(() =>
    Object.defineProperty(navigator, "mediaDevices", {
      value: {
        getUserMedia: async () => {
          throw new Error("denied");
        },
      },
    }),
  );
  await p.click("Add picture");
  await p.click("Start camera");
  await expect(p.modal).toContainText("Camera unavailable");
  await p.modal.getByLabel("Choose a picture").setInputFiles({
    name: "empty.jpg",
    mimeType: "image/jpeg",
    buffer: Buffer.from("not a photo"),
  });
  await expect(p.modal).toContainText("could not be opened");
  await add(p, page);
  await confirm(p);
  await p.api("photos/change", {
    action: "add",
    patient_id: 1,
    identity: { name: "Alex Rivera", dob: "1990-04-12", status: "active" },
    pixels: Buffer.alloc(196608, 111).toString("base64"),
    reason: "Reviewed by colleague",
    previous_id: null,
    source: "file",
    permission: true,
    request_id: "pending-portrait-second-user",
    confirm: true,
  });
  await p.click("Save picture");
  await expect(page.locator("#form-error")).toContainText("photo changed");
  await expect(p.modal.locator("canvas")).toBeVisible();
  await p.click("Cancel");
  await page.evaluate(() => load());
  await expect(page.locator("#portrait-slot img")).toBeVisible();
});
test("choose a same-chart identification document without offering unrelated or clinical images", async ({
  page,
  practice: p,
}) => {
  const upload = async (patient_id, name, category) =>
    p.api("documents", {
      patient_id,
      name,
      category,
      media_type: "image/png",
      content_base64: (await sample(page)).buffer.toString("base64"),
    });
  await upload(1, "Current.png", "Patient picture");
  await upload(4, "Other.png", "Patient picture");
  await upload(1, "Study.png", "Imaging");
  await page.evaluate(() => load());
  await overview(p);
  await p.click("Add picture");
  const choices = p.modal.getByLabel("Saved patient picture");
  await expect(choices).toContainText("Current.png");
  await expect(choices).not.toContainText("Other.png");
  await expect(choices).not.toContainText("Study.png");
  await choices.selectOption({ index: 1 });
  await expect(p.modal.locator("canvas")).toBeVisible();
  await confirm(p);
  await p.save("Save picture");
  await expect(page.locator("#portrait-slot img")).toBeVisible();
  expect((await p.api("photos/1/history")).entries[0].source).toBe("document");
});
test("a late camera permission grant after closing cannot enter the next chart or keep the stream active", async ({
  page,
  practice: p,
}) => {
  await overview(p);
  await page.evaluate(() => {
    Object.defineProperty(navigator, "mediaDevices", {
      value: {
        getUserMedia: () =>
          new Promise((resolve) => {
            window.answerCamera = () => {
              const frame = document.createElement("canvas");
              frame.width = 320;
              frame.height = 240;
              const stream = frame.captureStream(5);
              window.lateTrack = stream.getVideoTracks()[0];
              resolve(stream);
            };
          }),
      },
    });
  });
  await p.click("Add picture");
  await p.click("Start camera");
  await expect(p.modal).toContainText("Waiting for camera permission");
  await p.click("Cancel");
  await page.locator("#patient-select").selectOption("4");
  await p.click("Add picture");
  await page.evaluate(() => window.answerCamera());
  await expect.poll(() => page.evaluate(() => window.lateTrack.readyState)).toBe("ended");
  await expect(p.modal.locator("video")).toBeHidden();
  await expect(p.modal.locator("canvas")).toBeHidden();
  await add(p, page);
  await confirm(p);
  await p.click("Rotate 90°");
  await expect(p.modal.getByLabel("I verified the selected patient and crop.")).not.toBeChecked();
  await p.click("Cancel");
  expect((await p.api("state")).photo_directory).toEqual({});
});
