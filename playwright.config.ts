import { defineConfig } from '@playwright/test'
const port = Number(process.env.AFTERIMAGE_PORT || 4376)
const baseURL = 'http://127.0.0.1:' + port + '/afterimage/'
export default defineConfig({
  testDir: './tests',
  timeout: 30000,
  expect: { timeout: 6000 },
  fullyParallel: true,
  workers: 3,
  reporter: 'list',
  use: {
    baseURL,
    viewport: { width: 1440, height: 900 },
    screenshot: 'only-on-failure',
    trace: 'retain-on-failure',
    reducedMotion: 'reduce',
  },
  projects: [
    { name: 'chromium', use: { browserName: 'chromium' } },
    ...(process.env.ALL_BROWSERS
      ? [
          { name: 'webkit', use: { browserName: 'webkit' as const } },
          { name: 'firefox', use: { browserName: 'firefox' as const } },
        ]
      : []),
  ],
  webServer: {
    command:
      'npx --no-install vite preview web --host 127.0.0.1 --strictPort --port ' +
      port +
      ' --base /afterimage/',
    url: baseURL,
    reuseExistingServer: false,
    timeout: 30000,
  },
})
