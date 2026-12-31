import { defineConfig } from '@playwright/test';

export default defineConfig({
  testDir: './tests/webui',
  timeout: 45_000,
  expect: { timeout: 8_000 },
  fullyParallel: true,
  workers: process.env.CI ? 2 : 4,
  retries: 0,
  reporter: [['list']],
  use: {
    browserName: 'chromium',
    baseURL: 'http://127.0.0.1:4173',
    trace: 'retain-on-failure',
  },
  webServer: {
    command: 'npm run preview -- --host 127.0.0.1 --port 4173 --strictPort',
    url: 'http://127.0.0.1:4173',
    reuseExistingServer: !process.env.CI,
    timeout: 60_000,
  },
  projects: [
    {
      name: 'mobile-chromium',
      use: { viewport: { width: 390, height: 844 } },
    },
    {
      name: 'desktop-chromium',
      use: { viewport: { width: 1280, height: 800 } },
    },
  ],
});
