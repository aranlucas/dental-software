"use strict";
const { test, expect } = require("./practice.cjs");
test("only requested patient images load, a mount holds positions and the original survives report signing", async ({
  page,
  practice,
}) => {
  const { modal, button, api, save, click, fill, shot } = practice;
  const originals = await page.evaluate(() =>
    ["#598e83", "#b79961", "#0c2e28"].map((color, i) => {
      const c = document.createElement("canvas");
      c.width = 340;
      c.height = 260;
      const ctx = c.getContext("2d");
      ctx.fillStyle = "#e5efe9";
      ctx.fillRect(0, 0, 340, 260);
      ctx.fillStyle = color;
      ctx.fillRect(35, 32, 145, 178);
      ctx.beginPath();
      ctx.arc(232, 110, 76, 0, Math.PI * 2);
      ctx.fill();
      ctx.fillStyle = "#f5f6ee";
      ctx.font = "bold 24px sans-serif";
      ctx.fillText("DEMO " + (i + 1), 60, 128);
      return c.toDataURL().split(",")[1];
    }),
  );
  const other = await api("documents", {
    patient_id: 4,
    name: "Other patient",
    media_type: "image/png",
    content_base64: originals[2],
  });
  const requested = [];
  page.on("request", (r) => {
    if (r.url().endsWith("/file")) requested.push(r.url().split("/").at(-2));
  });
  await page.evaluate(() => load());
  await click("Imaging");
  await click("Documents");
  await click("Import documents");
  await modal
    .locator("#im-files")
    .setInputFiles(
      originals
        .slice(0, 2)
        .map((data, i) => ({
          name: `View ${i + 1}.png`,
          mimeType: "image/png",
          buffer: Buffer.from(data, "base64"),
        })),
    );
  await modal.getByLabel("Tooth", { exact: true }).first().fill("3");
  await modal.getByLabel(/I reviewed each/).check();
  await save("Import batch");
  await expect(page.locator(".im-thumb")).toHaveCount(2);
  await expect.poll(() => requested.length).toBe(2);
  await page.evaluate(() => load());
  await click("Gallery");
  await expect(page.locator(".document img").first()).toHaveJSProperty("naturalWidth", 340);
  await expect(requested).toHaveLength(2);
  await click("Mounts");
  await click("New mount");
  await fill("Mount name", "Demo pair");
  await modal.getByLabel("Position labels").fill("First position\nSecond position");
  await modal.getByRole("checkbox").check();
  await save("Publish mount");
  await button(
    "Start series",
    page.getByRole("row").filter({ hasText: "Demo pair" }).first(),
  ).click();
  const s = modal.locator(".im-slot");
  await s.first().locator("select").selectOption({ index: 1 });
  await s.last().locator("select").selectOption({ index: 2 });
  await button("Rotate", s.first()).click();
  await button("Mirror", s.first()).click();
  await button("Swap back", s.last()).click();
  await expect(s.last()).toContainText("90° · Mirrored");
  await fill("Provider", "Dr. Example");
  await save("Save draft");
  await click("Inbox");
  await click("Imaging review");
  await click("Open series");
  await click("Review series");
  await fill("Findings and report", "Example report for a fictional series.");
  await modal.getByRole("checkbox").check();
  await save("Sign and lock");
  await click("Print series");
  const paper = page.locator("#work-paper");
  await expect(paper).toContainText("Signed by Practice Admin");
  await expect(paper.locator("img").first()).toHaveJSProperty("naturalWidth", 340);
  await shot("image-series");
  await click("Close preview");
  await button("View image", page.locator("#content > .panel").first()).first().click();
  await expect(page.locator("#image-canvas")).toHaveAttribute("width", "340");
  await click("Back to imaging");
  await click("Gallery");
  const state = await api("state");
  expect(state.image_series[1].slots[1].flip_x).toBe(true);
  expect(state.documents[1].name).toBe("View 1.png");
  expect(requested).not.toContain(String(other.id));
  await page.locator("#patient-select").selectOption("4");
  await expect(page.locator(".document img").first()).toHaveJSProperty("naturalWidth", 340);
  expect(requested).toContain(String(other.id));
  await expect(page.locator("#content")).not.toContainText("Demo pair");
});
