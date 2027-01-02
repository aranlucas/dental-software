"use strict";
const { test, expect } = require("./practice.cjs");

test("clearing either schedule date keeps the selected visits and week navigation", async ({
  page,
  practice,
}) => {
  const visit = (id, day) => ({
    id,
    patient_id: 1,
    start: day + "T09:00",
    end: day + "T09:30",
    status: "scheduled",
    provider: "Dr A",
    secondary_provider: "Dr B",
    operatory: "Room A",
    is_mirrored: true,
    reason: "Visit " + id,
  });
  // Keep the signed-in session valid for background checks while supplying
  // a fixed leap-day calendar independent of the machine's current date.
  await practice.api("staff", {
    username: "front-desk",
    password: "Fictional-only-passphrase",
    display_name: "Demo staff",
    role: "receptionist",
  });
  await practice.click("Sign out");
  await page.route("**/api/state", (route) =>
    route.fulfill({
      json: {
        patients: [{ id: 1, name: "Demo Patient" }],
        operatories: [
          { name: "Room A", provider: "Dr A" },
          { name: "Room B", provider: "Dr B" },
        ],
        appointments: [visit(1, "2028-02-29"), visit(2, "2028-03-07")],
      },
    }),
  );
  await page.route("**/api/scheduling/calendar?*", (route) =>
    route.fulfill({ json: { entries: [] } }),
  );
  await page.getByLabel("Username").fill("front-desk");
  await page.getByLabel("Password").fill("Fictional-only-passphrase");
  await page.getByRole("button", { name: "Sign in" }).click();

  const anchor = page.getByLabel("Schedule anchor date");
  const daily = page.getByLabel("Schedule date", { exact: true });
  await daily.fill("2028-03-07");
  await expect(anchor).toHaveValue("2028-03-07");
  await anchor.fill("2028-02-29");
  await expect(daily).toHaveValue("2028-02-29");
  for (const input of [daily, anchor]) {
    await input.clear();
    await expect(input).toHaveValue("2028-02-29");
    await expect(page.locator('[data-appointment="1"]')).toBeVisible();
    await expect(page.getByText("Original #1")).toBeVisible();
    await expect(page.getByText("Original #2")).toHaveCount(0);
  }

  await page.getByLabel("Schedule view").selectOption("week");
  await anchor.clear();
  await expect(anchor).toHaveValue("2028-02-29");
  await page.getByRole("button", { name: "Next →" }).click();
  await expect(anchor).toHaveValue("2028-03-07");
  await expect(page.getByText("Original #2")).toBeVisible();
});
