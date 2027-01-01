"use strict";
const { availableParallelism } = require("node:os");
const { defineConfig, devices } = require("@playwright/test");

module.exports = defineConfig({
  testDir: "e2e",
  // Build one executable. The per-test fixtures start isolated databases on
  // ports assigned by the OS, including for the login and calendar checks.
  globalSetup: require.resolve("./e2e/build.cjs"),
  workers: Math.min(availableParallelism(), 2),
  forbidOnly: !!process.env.CI,
  reporter: "list",
  use: {
    ...devices["Desktop Chrome"],
    trace: "retain-on-failure",
  },
});
