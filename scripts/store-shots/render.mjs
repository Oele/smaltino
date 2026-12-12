// Renders what the store screenshots need that is drawn rather than photographed, with the
// browser of the test runner installed in web/ (as scripts/make-icons.mjs does):
//
//   assets   the demo world's pictures (scripts/store-shots/assets/*.svg): people's and rooms'
//            pictures as PNG of 512, the "photos" said in the conversations as JPEG of 1600
//            by 1200, our own mosaic (deploy/smaltino.org/mozaiek.webp) as a JPEG too
//   play     Google Play's feature graphic (1024 by 500) and its icon (512 by 512), from the
//            app's icon (web/public/favicon.svg) in its gold
//
//     cd web && node ../scripts/store-shots/render.mjs assets OUT_DIR
//     cd web && node ../scripts/store-shots/render.mjs play OUT_DIR
//
// ImageMagick takes the alpha channel off what must have none (Google Play's graphic).
import { execFileSync } from "node:child_process";
import { createRequire } from "node:module";
import { mkdirSync, readFileSync, readdirSync } from "node:fs";
import { basename, dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const require = createRequire(process.cwd() + "/");
const { chromium } = require("@playwright/test");
const here = dirname(fileURLToPath(import.meta.url));
const root = resolve(here, "../..");
const [what, outArg] = process.argv.slice(2);
if (!["assets", "play"].includes(what) || !outArg) {
  console.error("usage: node render.mjs assets|play OUT_DIR");
  process.exit(2);
}
const out = resolve(outArg);
mkdirSync(out, { recursive: true });

const dataUrl = (file, type) => `data:${type};base64,${readFileSync(file).toString("base64")}`;

/** One picture of `width` by `height` of the page `html`, as PNG or JPEG. */
async function shoot(browser, html, width, height, path, type = "png") {
  const page = await browser.newPage({ viewport: { width, height }, deviceScaleFactor: 1 });
  await page.setContent(html, { waitUntil: "load" });
  await page.evaluate(() => document.fonts.ready);
  await page.screenshot({ path, type, ...(type === "jpeg" ? { quality: 88 } : {}) });
  await page.close();
}

const browser = await chromium.launch();
try {
  if (what === "assets") {
    const assets = join(here, "assets");
    for (const file of readdirSync(assets).filter((f) => f.endsWith(".svg"))) {
      const name = basename(file, ".svg");
      const photo = name.startsWith("photo-");
      const [w, h] = photo ? [1600, 1200] : [512, 512];
      const img = `<img src="${dataUrl(join(assets, file), "image/svg+xml")}" width="${w}" height="${h}" style="display:block">`;
      await shoot(browser, `<body style="margin:0">${img}</body>`, w, h, join(out, `${name}.${photo ? "jpg" : "png"}`), photo ? "jpeg" : "png");
    }
    // Our own mosaic, as a photo someone took.
    const mosaic = dataUrl(join(root, "deploy/smaltino.org/mozaiek.webp"), "image/webp");
    await shoot(browser, `<body style="margin:0"><img src="${mosaic}" width="960" height="640" style="display:block"></body>`, 960, 640, join(out, "photo-mosaic.jpg"), "jpeg");
  } else {
    // The app's mark, in its light colours (the drawing's own dark ones are for a dark ground).
    const mark = dataUrl(join(root, "web/public/favicon.svg"), "image/svg+xml");
    // Google Play's icon: the mark on the pale ground of the Android and iOS icons, as large
    // in its square as on iOS (scripts/make-icons.mjs), the four tesserae in the middle.
    const inner = Math.round(512 * 0.68);
    await shoot(
      browser,
      `<body style="margin:0;width:512px;height:512px;display:grid;place-items:center;background:#fbf4e2">` +
        `<img src="${mark}" width="${inner}" height="${inner}" style="transform:translateY(${(inner * 3) / 32}px)"></body>`,
      512,
      512,
      join(out, "icon-512.png"),
    );
    // As Google Play asks for it: a PNG of 32 bits (the square opaque all the same).
    execFileSync("magick", [join(out, "icon-512.png"), "-alpha", "on", `PNG32:${join(out, "icon-512.png")}`]);
    // The feature graphic: the icon, the name and what it is, on the gold's ground, beside a
    // mosaic: a band of gold glass winding through pale stone, as in the picture on smaltino.org,
    // laid by hand (a little off square, each piece turned a little). The same every time.
    const font = dataUrl(require.resolve("@fontsource-variable/roboto/files/roboto-latin-wght-normal.woff2"), "font/woff2");
    let seed = 7;
    const random = () => ((seed = (seed * 16807) % 2147483647) / 2147483647);
    const gold = ["#c98a12", "#f2be3e", "#e0a21e", "#9c6608", "#f7d27a", "#d99a22", "#eab03a"];
    const stone = ["#f1e6cc", "#ece0c2", "#f5ecd8", "#e6d7b4", "#efe3c6"];
    const tesserae = [];
    const size = 30;
    for (let row = -1; row * size < 520; row++) {
      for (let x = 640 + (row % 2) * (size / 2); x < 1040; x += size) {
        const y = row * size;
        // The band's middle, winding down the mosaic, and how far a piece is from it.
        const middle = 250 + 120 * Math.sin((x - 640) / 110) - (x - 800) * 0.2;
        const slope = (120 / 110) * Math.cos((x - 640) / 110) - 0.2;
        const off = Math.abs(y + size / 2 - middle) / Math.sqrt(1 + slope * slope);
        const glass = off < 42;
        const fill = glass ? gold[Math.floor(random() * gold.length)] : stone[Math.floor(random() * stone.length)];
        // Fading in from the words' side.
        const fade = Math.min(1, Math.max(0, (x - 640) / 160));
        const w = size - 4 - random() * 3;
        const h = size - 4 - random() * 3;
        const turn = (random() - 0.5) * 10;
        const cx = x + size / 2 + (random() - 0.5) * 2;
        const cy = y + size / 2 + (random() - 0.5) * 2;
        tesserae.push(
          `<rect x="${(cx - w / 2).toFixed(1)}" y="${(cy - h / 2).toFixed(1)}" width="${w.toFixed(1)}" height="${h.toFixed(1)}" rx="${glass ? 4 : 3}" ` +
            `fill="${fill}" opacity="${(glass ? 0.3 + 0.7 * fade : 0.15 + 0.85 * fade).toFixed(2)}" transform="rotate(${turn.toFixed(1)} ${cx.toFixed(1)} ${cy.toFixed(1)})"/>`,
        );
        // Light in the glass.
        if (glass && random() < 0.6) {
          tesserae.push(`<rect x="${(cx - w / 2 + 4).toFixed(1)}" y="${(cy - h / 2 + 3).toFixed(1)}" width="${(w * 0.45).toFixed(1)}" height="3" rx="1.5" fill="#fff6d8" opacity="${(0.55 * fade).toFixed(2)}" transform="rotate(${turn.toFixed(1)} ${cx.toFixed(1)} ${cy.toFixed(1)})"/>`);
        }
      }
    }
    const html = `<!doctype html><html><head><style>
      @font-face { font-family: Roboto; src: url(${font}) format("woff2"); font-weight: 100 900; }
      body { margin: 0; width: 1024px; height: 500px; overflow: hidden; font-family: Roboto, sans-serif;
        background: linear-gradient(120deg, #fffaf0 0%, #fbf0d6 55%, #f6e2b5 100%); position: relative; }
      svg.band { position: absolute; inset: 0; }
      .card { position: absolute; left: 72px; top: 0; bottom: 0; width: 640px; display: flex; flex-direction: column; justify-content: center; }
      .head { display: flex; align-items: center; gap: 28px; }
      .icon { width: 132px; height: 132px; border-radius: 30px; background: #fbf4e2; display: grid; place-items: center;
        box-shadow: 0 10px 30px rgba(126, 87, 15, .22), 0 0 0 1px rgba(126, 87, 15, .08); }
      .icon img { width: 96px; height: 96px; transform: translateY(9px); }
      h1 { margin: 0; font-size: 92px; font-weight: 750; letter-spacing: -2px; color: #4a3104; }
      p { margin: 34px 0 0; font-size: 38px; line-height: 1.25; font-weight: 520; color: #6b4a0b; max-width: 600px; }
    </style></head><body>
      <svg class="band" width="1024" height="500" viewBox="0 0 1024 500">${tesserae.join("")}</svg>
      <div class="card">
        <div class="head"><div class="icon"><img src="${mark}"></div><h1>Smaltino</h1></div>
        <p>One Matrix chat app for the web, Android and iOS.</p>
      </div>
    </body></html>`;
    const graphic = join(out, "feature-graphic.png");
    await shoot(browser, html, 1024, 500, graphic);
    // Google Play takes no alpha channel in it.
    execFileSync("magick", [graphic, "-background", "#fbf0d6", "-alpha", "remove", "-alpha", "off", graphic]);
  }
} finally {
  await browser.close();
}
