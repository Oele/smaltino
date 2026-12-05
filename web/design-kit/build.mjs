// Builds the design kit (kit.tsx) into what a design system serves as its components, and a
// design canvas loads (scripts/build-design-kit.sh runs this from web/):
//
//   dist/bundle.js   ONE classic script that sets window.Smaltino: the web app's own
//                    components, on the React 18 the page has (window.React). No import, no
//                    network, no "</script" or "<!--" in it (a page may inline it).
//   dist/bundle.css  the app's own styles for them: theme.css, tokens.css and styles.css,
//                    the rules that can apply to what the kit draws (and the room list
//                    around it), each held inside the kit's root (.smaltino-kit) by
//                    :where(), so they weigh what they weigh in the app and touch nothing else
//                    on the page.
//
// The components are bundled by Vite (rolldown), with i18n.ts, media.ts and pictures.ts
// stood in for by stubs/ and React left to the page. The build fails if any other module of
// the app comes in at run time (the core, a fetch), so that the kit stays what it says.
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join, relative, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { build } from "vite";

const kit = dirname(fileURLToPath(import.meta.url));
const web = resolve(kit, "..");
const src = join(web, "src");
const out = join(kit, "dist");

// ── The script ─────────────────────────────────────────────────────────────────────────

const STUBS = { "i18n.ts": "stubs/i18n.ts", "media.ts": "stubs/media.ts", "pictures.ts": "stubs/pictures.ts" };
/** The app's modules the kit may run, besides the stubbed ones. */
const ALLOWED = new Set(["Avatar.tsx", "format.ts", "hue.ts", "Icon.tsx", "ListRow.tsx", "RoomRow.tsx", "SectionHeader.tsx", "Banner.tsx", "Button.tsx", "Choices.tsx", "ErrorText.tsx", "TextInput.tsx", "motion.ts", "Unfold.tsx"]);
const loaded = new Set();

const standIns = {
  name: "design-kit-stand-ins",
  enforce: "pre",
  async resolveId(source, importer, options) {
    if (source === "react/jsx-runtime" || source === "react/jsx-dev-runtime") return join(kit, "jsx-runtime.ts");
    if (source === "react") return { id: "react", external: true };
    if (!importer || !source.startsWith(".")) return null;
    const found = await this.resolve(source, importer, { ...options, skipSelf: true });
    if (!found) return null;
    const name = relative(src, found.id);
    return name in STUBS ? join(kit, STUBS[name]) : found;
  },
  load(id) {
    const name = relative(src, id);
    if (!name.startsWith("..")) {
      if (!ALLOWED.has(name)) throw new Error(`the kit would run ${name} of the app: stand in for it in design-kit/stubs/, or allow it in build.mjs`);
      loaded.add(name);
    }
    return null;
  },
};

const built = await build({
  root: web,
  configFile: false,
  logLevel: "warn",
  plugins: [standIns],
  oxc: { jsx: { runtime: "automatic", importSource: "react" } },
  define: { "process.env.NODE_ENV": JSON.stringify("production") },
  build: {
    write: false,
    target: "es2022",
    minify: false,
    lib: { entry: join(kit, "kit.tsx"), formats: ["cjs"], fileName: () => "kit.cjs" },
    rolldownOptions: { external: ["react"] },
  },
});
const chunk = (Array.isArray(built) ? built[0] : built).output.find((file) => file.type === "chunk" && file.isEntry);
const ORDER = ["SmaltinoRoot", "ListRow", "SectionHeader", "RoomRow", "Avatar", "Icon", "IconButton", "Banner", "Button", "Segmented", "Chip", "ChipSet", "Select", "TextInput", "SearchField"];
const names = [...chunk.exports].sort((a, b) => ORDER.indexOf(a) - ORDER.indexOf(b) || a.localeCompare(b));

// The bundle runs once React is there: at the first render of one of its components, which
// React itself is rendering. (A page may load it before React: the canvas's own script does
// what it does.) Each export is then a component that renders the app's one.
const script = `/* Smaltino's design kit: the web app's own components (web/src), built by scripts/build-design-kit.sh
   from web/design-kit/kit.tsx. Sets window.Smaltino; needs window.React (18 or later). */
(function () {
  "use strict";
  var kit;
  function load() {
    if (kit) return kit;
    var React = window.React;
    if (!React) throw new Error("The Smaltino design kit needs React on the page (window.React).");
    var module = { exports: {} };
    (function (require, module, exports) {
${chunk.code.replace(/^/gm, "      ").replace(/^\s+$/gm, "")}
    })(function (name) {
      if (name === "react") return React;
      throw new Error("The Smaltino design kit has no " + name + ".");
    }, module, module.exports);
    kit = module.exports;
    return kit;
  }
  function component(name) {
    var shown = function (props) {
      return window.React.createElement(load()[name], props);
    };
    shown.displayName = "Smaltino." + name;
    return shown;
  }
  window.Smaltino = {
${names.map((name) => `    ${name}: component(${JSON.stringify(name)})`).join(",\n")}
  };
})();
`;

// ── The stylesheet ─────────────────────────────────────────────────────────────────────

/**
 * The classes of what the kit draws, and of the room list around it (Chat.tsx: the list's
 * header, a banner, how it is arranged, the spaces, its sections, the "+"). A rule is taken
 * when every class it needs is among these: whatever else it needs is not in the kit's page,
 * so it could not apply there.
 */
const CLASSES = new Set(
  [
    "smaltino-kit",
    // ListRow.tsx
    "list-row two-line one-line compact bleed tall emphasized selected list-row-text list-row-headline list-row-supporting two",
    "destructive wrap disabled list-row-aside list-row-box list-row-hit list-row-mark list-row-radio list-row-switch good error",
    // Banner.tsx, Button.tsx, Choices.tsx, TextInput.tsx, ErrorText.tsx (steps 6-8)
    "banner info warning foot banner-main banner-icon banner-words banner-title banner-text banner-actions spinner",
    "button filled tonal outlined text danger segmented chip-set chip choice filter input suggestion chosen chip-words chip-remove select",
    "text-input text-input-under text-input-supporting text-input-count invalid monospace digits search-field search-field-clear error-text",
    "list-row-thumbnail list-row-chevron list-row-control list-row-meta list-row-meta-text",
    // Avatar.tsx, hue.ts
    "avatar small tiny initial hue-1 hue-2 hue-3 hue-4 hue-5 hue-6",
    // Icon.tsx
    "icon icon-button swapped going coming",
    // SectionHeader.tsx
    "section-header primary at-top folds section-header-title",
    // RoomRow.tsx
    "room-row room-marks in-call badge mention",
    // The room list around them (Chat.tsx, Security.tsx)
    "sidebar link me me-name actions banner notice filled arranging segmented spaces rooms fab sr-only",
    // Choices.tsx: the spaces above the list are choice chips (step 8b)
    "chip-set scroll chip choice chosen chip-words",
  ]
    .join(" ")
    .split(/\s+/),
);

/** Splits CSS into its top-level parts: rules ({prelude, body}), at-rules alike, comments dropped. */
function parts(css) {
  const found = [];
  let at = 0;
  while (at < css.length) {
    at = skipSpace(css, at);
    if (at >= css.length) break;
    let end = at;
    let depth = 0;
    while (end < css.length) {
      const c = css[end];
      if (c === "/" && css[end + 1] === "*") end = css.indexOf("*/", end + 2) + 2;
      else if (c === '"' || c === "'") end = css.indexOf(c, end + 1) + 1;
      else if (c === "(" || c === "[") (depth += 1), (end += 1);
      else if (c === ")" || c === "]") (depth -= 1), (end += 1);
      else if (depth === 0 && (c === "{" || c === ";")) break;
      else end += 1;
    }
    const prelude = stripComments(css.slice(at, end)).trim();
    if (css[end] === ";") {
      found.push({ prelude, body: undefined });
      at = end + 1;
      continue;
    }
    const close = matching(css, end);
    found.push({ prelude, body: css.slice(end + 1, close) });
    at = close + 1;
  }
  return found;
}

function skipSpace(css, at) {
  for (;;) {
    while (at < css.length && /\s/.test(css[at])) at += 1;
    if (css.startsWith("/*", at)) at = css.indexOf("*/", at + 2) + 2;
    else return at;
  }
}

function stripComments(text) {
  return text.replace(/\/\*[\s\S]*?\*\//g, "");
}

/** The index of the brace that closes the one at `open`. */
function matching(css, open) {
  let depth = 0;
  for (let at = open; at < css.length; at += 1) {
    const c = css[at];
    if (c === "/" && css[at + 1] === "*") at = css.indexOf("*/", at + 2) + 1;
    else if (c === '"' || c === "'") at = css.indexOf(c, at + 1);
    else if (c === "{") depth += 1;
    else if (c === "}" && --depth === 0) return at;
  }
  throw new Error("a brace is not closed");
}

/** Splits a list at its commas, but not those inside brackets, parentheses or quotes. */
function split(list) {
  const pieces = [];
  let depth = 0;
  let from = 0;
  for (let at = 0; at < list.length; at += 1) {
    const c = list[at];
    if (c === '"' || c === "'") at = list.indexOf(c, at + 1);
    else if (c === "(" || c === "[") depth += 1;
    else if (c === ")" || c === "]") depth -= 1;
    else if (c === "," && depth === 0) {
      pieces.push(list.slice(from, at).trim());
      from = at + 1;
    }
  }
  pieces.push(list.slice(from).trim());
  return pieces.filter(Boolean);
}

/** The end of the parenthesis that opens at `open`. */
function closing(text, open) {
  let depth = 0;
  for (let at = open; at < text.length; at += 1) {
    if (text[at] === "(") depth += 1;
    else if (text[at] === ")" && --depth === 0) return at;
  }
  throw new Error(`a parenthesis is not closed in ${text}`);
}

/**
 * Whether a selector can match in the kit: every class it needs is one of CLASSES, and it
 * names no ID (only the app's shell has them). What is inside :not() and :has() is not
 * needed; of :where() and :is(), one of the choices is.
 */
function applies(selector) {
  let text = selector.replace(/"[^"]*"|'[^']*'/g, '""').replace(/\[[^\]]*\]/g, "[]");
  for (;;) {
    const at = text.search(/:(not|has|where|is)\(/);
    if (at < 0) break;
    const open = text.indexOf("(", at);
    const end = closing(text, open);
    const kind = text.slice(at + 1, open);
    if ((kind === "where" || kind === "is") && !split(text.slice(open + 1, end)).some(applies)) return false;
    text = text.slice(0, at) + text.slice(end + 1);
  }
  if (/#[\w-]/.test(text)) return false;
  return [...text.matchAll(/\.([\w-]+)/g)].every(([, name]) => CLASSES.has(name));
}

/**
 * The kit's root, for a selector of the page (:root, body) with `rest` on it ([data-theme="dark"]):
 * the page's own when the root follows the page, else the root's.
 */
function root(rest) {
  return rest ? `:where(:root${rest} .smaltino-kit:not([data-theme]), .smaltino-kit[data-theme]${rest})` : ":where(.smaltino-kit)";
}

/** A selector of the app, held inside the kit's root. */
function scoped(selector) {
  if (selector === "*") return ":where(.smaltino-kit), :where(.smaltino-kit) *";
  const wrapped = /^:where\(:root/.exec(selector);
  if (wrapped) {
    const end = closing(selector, selector.indexOf("("));
    return root(selector.slice(":where(:root".length, end)) + selector.slice(end + 1);
  }
  const page = /^(:root|body)(?![\w-])((?:\[[^\]]*\]|:not\([^)]*\))*)(.*)$/.exec(selector);
  if (page) return root(page[2]) + page[3];
  return `:where(.smaltino-kit) ${selector}`;
}

/** The rules of `css` that can apply in the kit, scoped to it. */
function kitRules(css) {
  const kept = [];
  for (const { prelude, body } of parts(css)) {
    if (body === undefined) continue; // (@import and the like: none the kit needs)
    if (/^@(media|supports|container|layer)\b/.test(prelude)) {
      const inner = kitRules(body).map((rule) => (typeof rule === "string" ? rule : rule.text));
      if (inner.length > 0) kept.push(`${prelude} {\n${inner.map((rule) => `  ${rule}`).join("\n")}\n}`);
    } else if (/^@(keyframes|property)\b/.test(prelude)) {
      kept.push({ name: prelude.split(/\s+/)[1], text: `${prelude} {${body}}` });
    } else if (prelude.startsWith("@")) {
      continue; // (@font-face: a typeface the kit does not offer)
    } else {
      const selectors = split(prelude);
      if (selectors.some((s) => /#[\w-]/.test(s.replace(/"[^"]*"|'[^']*'|\[[^\]]*\]/g, "")))) continue; // (the app's shell)
      const taken = selectors.filter(applies);
      if (taken.length > 0) kept.push(`${taken.map(scoped).join(", ")} { ${declarations(body)} }`);
    }
  }
  return kept;
}

function declarations(body) {
  return stripComments(body).replace(/\s+/g, " ").trim();
}

const sources = ["theme.css", "tokens.css", "styles.css"].map((name) => ({ name, rules: kitRules(readFileSync(join(src, name), "utf8")) }));
const flat = sources.flatMap(({ rules }) => rules);
const text = flat.filter((rule) => typeof rule === "string").join("\n");
// Keyframes and registered properties only where a rule that was taken uses them.
const named = (rule) => typeof rule !== "string" && new RegExp(`(^|[^\\w-])${rule.name.replace(/[-]/g, "\\-")}([^\\w-]|$)`).test(text);
const stylesheet = [
  "/* Smaltino's design kit: the web app's own styles (web/src/theme.css, tokens.css, styles.css), the rules",
  "   that can apply to the kit's components and the room list around them, held inside .smaltino-kit",
  "   (Smaltino.SmaltinoRoot). Built by scripts/build-design-kit.sh; not edited by hand. */",
  ...sources.map(({ name, rules }) => [`/* ${name} */`, ...rules.filter((rule) => typeof rule === "string" || named(rule)).map((rule) => (typeof rule === "string" ? rule : rule.text))].join("\n")),
  "",
].join("\n");

// ── Out ────────────────────────────────────────────────────────────────────────────────

for (const [file, content] of [
  ["bundle.js", script],
  ["bundle.css", stylesheet],
]) {
  const banned = file.endsWith(".js") ? /<\/script|<!--/i : /<\/style/i;
  if (banned.test(content)) throw new Error(`${file} holds ${banned.exec(content)[0]}: a page that inlines it would break`);
}
mkdirSync(out, { recursive: true });
writeFileSync(join(out, "bundle.js"), script);
writeFileSync(join(out, "bundle.css"), stylesheet);
console.log(`components: ${names.join(", ")}`);
console.log(`the app's modules in it: ${[...loaded].sort().join(", ")}; stood in for: ${Object.keys(STUBS).join(", ")}`);
console.log(`rules taken: ${flat.filter((rule) => typeof rule === "string").length}`);
