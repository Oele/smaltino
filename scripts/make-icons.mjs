// Renders the other versions of web/public/favicon.svg: favicon.ico, which browsers ask for
// by themselves and which those that take no SVG as a tab icon use, a filled square for the
// home screen of a phone, and the iOS app's icon (one of 1024 pixels, without transparency:
// the App Store takes no other). Run it after changing the SVG, from web/ (it uses the
// browser of the test runner installed there, and ImageMagick for the .ico):
//
//     cd web && node ../scripts/make-icons.mjs
import { execFileSync } from "node:child_process";
import { createRequire } from "node:module";
import { readFileSync, rmSync } from "node:fs";

const require = createRequire(process.cwd() + "/");
const { chromium } = require("@playwright/test");
const svg = "data:image/svg+xml;base64," + readFileSync("public/favicon.svg").toString("base64");

/**
 * One PNG of `size` pixels: the icon at `scale` of the square, on `background` or on nothing.
 * With `tailBelow` it is the four tesserae that stand in the middle (they are 3 of the
 * drawing's 32 above its own middle), and the tail of the bubble hangs below them.
 */
async function render(browser, file, size, scale, background, tailBelow = false) {
  const path = file.includes("/") ? file : `public/${file}`;
  const page = await browser.newPage({ colorScheme: "light", viewport: { width: size, height: size } });
  const inner = Math.round(size * scale);
  await page.setContent(
    `<body style="margin:0;width:${size}px;height:${size}px;display:grid;place-items:center;background:${background ?? "transparent"}">` +
      `<img src="${svg}" width="${inner}" height="${inner}" style="transform:translateY(${tailBelow ? (inner * 3) / 32 : 0}px)"></body>`,
  );
  await page.screenshot({ path, omitBackground: background === undefined });
  await page.close();
}

const browser = await chromium.launch();
// One .ico with the sizes a tab, a bookmark and a shortcut use, scaled from one rendering.
await render(browser, "favicon-256.png", 256, 1);
execFileSync("magick", ["public/favicon-256.png", "-define", "icon:auto-resize=16,32,48", "public/favicon.ico"]);
rmSync("public/favicon-256.png");
// A pale ground that goes with the gold, and room around the bubble: a phone
// rounds the corners of the square itself.
await render(browser, "apple-touch-icon.png", 180, 0.68, "#fbf4e2", true);
const ios = "../ios/Smaltino/Assets.xcassets/AppIcon.appiconset/icon-1024.png";
await render(browser, ios, 1024, 0.68, "#fbf4e2", true);
execFileSync("magick", [ios, "-alpha", "off", ios]);
await browser.close();
