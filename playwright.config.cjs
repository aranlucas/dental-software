'use strict';
const { mkdtempSync, rmSync } = require('node:fs');
const { tmpdir } = require('node:os');
const { join } = require('node:path');
const { defineConfig, devices } = require('@playwright/test');

// Workers load this file too. Only the main process starts the server and owns its database.
let directory = '';
if (!process.env.TEST_WORKER_INDEX) {
  directory = mkdtempSync(join(tmpdir(), 'enamel-e2e-'));
  process.on('exit', () => rmSync(directory, { recursive: true, force: true }));
}

module.exports = defineConfig({
  testDir: 'e2e',
  workers: 1,
  forbidOnly: !!process.env.CI,
  reporter: 'list',
  use: {
    ...devices['Desktop Chrome'],
    // The server picks a free port and Playwright reads it from the startup line below.
    baseURL: `http://127.0.0.1:${process.env.ENAMEL_E2E_PORT}`,
    trace: 'retain-on-failure',
  },
  webServer: {
    command: 'cargo run --locked -- --demo',
    env: { ENAMEL_DB: join(directory, 'enamel.sqlite3'), ENAMEL_PORT: '0' },
    wait: { stdout: /Enamel development app: http:\/\/127\.0\.0\.1:(?<enamel_e2e_port>\d+)/ },
    timeout: 300_000,
  },
});
