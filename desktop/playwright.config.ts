import { defineConfig } from '@playwright/test';

// The phone app's screens (src/phone) in the browser preview, at the plan's four
// viewports: phone portrait and landscape, tablet portrait and landscape. The
// preview runs on an in-memory notes folder (`?seed=demo` or `?seed=empty`).
const port = 4174;

export default defineConfig({
  testDir: 'e2e',
  outputDir: '../out/playwright-results',
  fullyParallel: true,
  retries: 0,
  reporter: [['list'], ['json', { outputFile: '../out/playwright.json' }]],
  use: {
    baseURL: `http://localhost:${port}`,
    locale: 'en-US',
    trace: 'off',
    screenshot: 'off',
    hasTouch: true,
  },
  projects: [
    { name: 'phone-portrait', use: { viewport: { width: 412, height: 915 } } },
    { name: 'phone-landscape', use: { viewport: { width: 915, height: 412 } } },
    { name: 'tablet-portrait', use: { viewport: { width: 800, height: 1280 } } },
    { name: 'tablet-landscape', use: { viewport: { width: 1280, height: 800 } } },
  ],
  webServer: {
    command: `npx vite --port ${port} --strictPort`,
    port,
    reuseExistingServer: !process.env.CI,
    timeout: 60_000,
  },
});
