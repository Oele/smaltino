import { defineConfig, devices } from "@playwright/test";

// End-to-end tests drive the real app in a browser against a lab homeserver
// (`scripts/lab.sh start`). Build the WebAssembly first: `scripts/build-web.sh`.
//
//   SMALTINO_LAB_URL       the homeserver (see e2e/lab.ts)
//   SMALTINO_WEB_URL       where the app is served; without it the tests start `pnpm dev`
//   SMALTINO_E2E_WORKERS   how many tests run side by side (default 4)
//   SMALTINO_E2E_BROWSER   chromium (default), firefox, webkit (Safari's engine; on a Mac,
//                          scripts/web-tests-mac.sh) or chrome (Google's own Chrome where it is
//                          installed, as on the Mac: with the codecs Chromium leaves out)
const served = process.env.SMALTINO_WEB_URL;

// Each with a microphone that needs no permission and has a tone on it, for recording a
// voice message.
//
// Chromium also plays and records through stand-ins rather than this machine's sound devices
// ("--disable-audio-*"): with those it waited on whatever the desktop's own sound was doing.
// From 2026-11-22 the default output of the test user's PipeWire was a USB DAC that the
// desktop's session held, and every opening of it failed as busy; Chromium's audio then
// stood still for up to half a minute at a time, so that a video or a sound got no further
// than its description (readyState 1) and asking for the microphone did not answer. (A test
// that starts a browser of its own takes these from the `launchOptions` fixture.)
const browsers = {
  chromium: {
    ...devices["Desktop Chrome"],
    launchOptions: {
      args: ["--use-fake-ui-for-media-stream", "--use-fake-device-for-media-stream", "--disable-audio-output", "--disable-audio-input"],
    },
  },
  // Google's Chrome as people have it, with the same stand-ins as Chromium.
  chrome: {
    ...devices["Desktop Chrome"],
    channel: "chrome",
    launchOptions: {
      args: ["--use-fake-ui-for-media-stream", "--use-fake-device-for-media-stream", "--disable-audio-output", "--disable-audio-input"],
    },
  },
  firefox: {
    ...devices["Desktop Firefox"],
    launchOptions: {
      firefoxUserPrefs: { "media.navigator.streams.fake": true, "media.navigator.permission.disabled": true },
    },
  },
  // Playwright's WebKit has a stand-in microphone of its own, behind the permission that
  // Safari asks the user for: given to every page.
  webkit: {
    ...devices["Desktop Safari"],
    permissions: ["microphone"],
  },
};
const asked = process.env.SMALTINO_E2E_BROWSER;
const browser = asked === "firefox" || asked === "webkit" || asked === "chrome" ? asked : "chromium";

export default defineConfig({
  testDir: "e2e",
  // Every test registers users of its own, so tests need not wait for one another.
  fullyParallel: true,
  workers: Number(process.env.SMALTINO_E2E_WORKERS ?? 4),
  // A test takes three to ten seconds, a few times that on a busy machine. One that
  // hangs should say so soon rather than hold up everything behind it.
  // Twice what a test took at most when the browser tests had the machine to themselves:
  // they run beside the Android and iOS suites now, and a test of many steps (the shields,
  // 9 seconds alone) then ran out of 45 seconds without anything being wrong.
  timeout: 90_000,
  expect: { timeout: 20_000 },
  reporter: [["list"]],
  use: {
    baseURL: served ?? "http://localhost:5173",
    // The tests read the app in English, whatever this machine speaks.
    locale: "en-US",
    trace: "retain-on-failure",
    screenshot: "only-on-failure",
  },
  projects: [{ name: browser, use: browsers[browser] }],
  webServer: served
    ? undefined
    : {
        command: "pnpm dev",
        // Map tiles from this server itself: tests never ask OpenStreetMap.
        env: { VITE_SMALTINO_MAP_TILES: "/apple-touch-icon.png?z={z}&x={x}&y={y}" },
        url: "http://localhost:5173",
        reuseExistingServer: true,
        timeout: 60_000,
      },
});
