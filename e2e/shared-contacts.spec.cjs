"use strict";
const { test, expect } = require("./practice.cjs");
async function setup(page, p) {
  await p.api(
    "patients/1",
    {
      address: "30 Demo Street",
      phone: "202-555-0143",
      mobile_phone: "",
      email: "alex@fictional.example",
      consent_text: "yes",
    },
    "PUT",
  );
  await p.api(
    "patients/4",
    {
      guarantor_id: 1,
      phone: "2025550199",
      address: "5 Prior Road",
      address2: "Unit C",
      email: "jamie@fictional.example",
      consent_text: "no",
    },
    "PUT",
  );
  await page.evaluate(() => load());
  await p.click("Patients");
  await p.click("Households");
  await p.click("Update household contacts");
}
const set = (p, name, group) =>
  p.modal.getByRole("group", { name }).getByLabel(group, { exact: true }).check();
const approve = async (p) => {
  await p.fill("Reason for update", "Mail returned, details checked with both members");
  await p.modal.getByLabel(/I verified these changes/).check();
};
test("review only chosen details, keep a personal address and opt-out, clear texting consent for the changed number", async ({
  page,
  practice: p,
}) => {
  await setup(page, p);
  await p.modal.getByRole("textbox", { name: "Primary phone", exact: true }).fill("2025550112");
  await p.modal
    .getByRole("textbox", { name: "Email", exact: true })
    .fill("shared@fictional.example");
  await set(p, /Alex Rivera/, "Primary phone");
  await set(p, /Jamie Chen/, "Primary phone");
  await set(p, /Jamie Chen/, "Email");
  await p.click("Review contact changes");
  await expect(p.modal.getByLabel("Reason for update")).toBeVisible();
  await expect(p.modal).toContainText("Text consent");
  await expect(p.modal).toContainText("unknown");
  await expect(p.modal).not.toContainText("alex@fictional.example");
  await p.shot("contact-diff");
  await approve(p);
  await p.save("Update contacts");
  const roster = (await p.api("state")).patients;
  expect(roster.find((p) => p.id === 1)).toMatchObject({
    consent_text: "unknown",
    phone: "2025550112",
    email: "alex@fictional.example",
  });
  expect(roster.find((p) => p.id === 4)).toMatchObject({
    consent_text: "no",
    phone: "2025550112",
    address: "5 Prior Road",
    email: "shared@fictional.example",
  });
  await p.click("Shared contact history");
  await expect(page.locator("#work-paper")).toContainText("2025550112");
  await expect(page.locator("#work-paper")).not.toContainText("jamie@fictional.example");
});
test("copy a guarantor's mailing address with explicit removal of a unit number on a phone", async ({
  page,
  practice: p,
}) => {
  await setup(page, p);
  await page.setViewportSize({ width: 375, height: 718 });
  await p.modal.getByLabel("Source of shared details").selectOption("1");
  await expect(p.modal.getByLabel("Street address")).toHaveValue("30 Demo Street");
  await expect(p.modal.getByLabel("Street address")).toBeDisabled();
  await set(p, /Jamie Chen/, "Mailing address");
  await p.click("Review contact changes");
  await expect(p.modal.getByLabel("Reason for update")).toBeVisible();
  await expect(p.modal).toContainText("Unit C");
  await expect(p.modal).toContainText("30 Demo Street");
  expect(await p.modal.evaluate((d) => d.scrollWidth - d.clientWidth)).toBeLessThanOrEqual(1);
  await p.shot("contact-diff-phone");
  await approve(p);
  await p.click("Update contacts");
  await expect(p.modal).toBeVisible();
  await p.modal.getByLabel(/Remove 1 saved value/).check();
  await p.save("Update contacts");
  const after = (await p.api("state")).patients.find((p) => p.id === 4);
  expect(after).toMatchObject({
    address: "30 Demo Street",
    address2: "",
    phone: "2025550199",
    consent_text: "no",
  });
});
test("household source changes block the pending copy and preserve the existing contact", async ({
  page,
  practice: p,
}) => {
  await setup(page, p);
  await p.modal.getByLabel("Source of shared details").selectOption("1");
  await set(p, /Jamie Chen/, "Email");
  await p.click("Review contact changes");
  await approve(p);
  await p.api("patients/1", { email: "recent@fictional.example" }, "PUT");
  await p.click("Update contacts");
  await expect(page.locator("#form-error")).toContainText("Contact details or household changed");
  expect((await p.api("state")).patients.find((x) => x.id === 4).email).toBe(
    "jamie@fictional.example",
  );
});
