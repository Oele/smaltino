import { readFileSync } from "node:fs";
import react from "@vitejs/plugin-react";
import { defineConfig } from "vite";

// The published site's Content-Security-Policy, so that tests against a production build run
// under it. One difference: the lab's homeservers speak plain HTTP on this machine, and the
// way to a lab call's SFU is a plain WebSocket (ws:, which http: does not cover); a test's
// stand-in for the push gateway is on 127.0.0.2, where the lab's homeserver may call it.
const site = readFileSync(new URL("../deploy/chat.cluephone.org.conf", import.meta.url), "utf8");
const policy = /Content-Security-Policy "([^"]+)"/.exec(site)![1]!.replace("https:", "https: http://localhost:* ws://localhost:* http://127.0.0.2:*");
// The development server, which scripts/check.sh tests against, sends the same policy but for
// what it cannot work without: its inline scripts (React's refresh) and styles (put in by its
// client). So what the site would block, a fetch or a picture from where it may not come,
// fails the check too, and not only the nightly soak's run against a build.
const developing = policy
  .replace("script-src 'self'", "script-src 'self' 'unsafe-inline'")
  .replace("style-src 'self'", "style-src 'self' 'unsafe-inline'");
// And the site's Cross-Origin-Opener-Policy, as it is: the sign-in at a server's page goes
// through a window the app opens, which loses its opener under it and must still come back.
const opener = { "Cross-Origin-Opener-Policy": /Cross-Origin-Opener-Policy "([^"]+)"/.exec(site)![1]! };

export default defineConfig({
  plugins: [react()],
  // Warming up: the first page load should not have to wait for the app to be compiled.
  server: {
    port: 5173,
    strictPort: true,
    headers: { "Content-Security-Policy": developing, ...opener },
    warmup: { clientFiles: ["./src/main.tsx", "./src/core/worker.ts"] },
  },
  preview: { port: 5173, strictPort: true, headers: { "Content-Security-Policy": policy, ...opener } },
  build: { target: "es2022" },
  // The core runs in a module worker and loads its WebAssembly relative to itself.
  worker: { format: "es" },
});
