// The hottest functions of a CPU profile that perf/soak.mjs took, by self time, with the
// minified places of the build read back through its source maps (dist/assets/*.map):
//
//   node perf/hot.mjs PROFILE.cpuprofile [HOW-MANY]     (from web/, after perf/soak.sh;
//                                                        SOAK_DIST as the soak had it)

import { existsSync, readFileSync } from "node:fs";
import { createRequire } from "node:module";

const require = createRequire(import.meta.url);
const { SourceMapConsumer } = require(require.resolve("source-map-js", { paths: [require.resolve("vite")] }));

const [file, many = "30"] = process.argv.slice(2);
const profile = JSON.parse(readFileSync(file, "utf8"));
const maps = new Map();
function mapOf(url) {
  const name = url.split("/").pop();
  if (!name || !name.endsWith(".js")) return undefined;
  if (!maps.has(name)) {
    const path = `${process.env.SOAK_DIST ?? "dist"}/assets/${name}.map`;
    maps.set(name, existsSync(path) ? new SourceMapConsumer(JSON.parse(readFileSync(path, "utf8"))) : undefined);
  }
  return maps.get(name);
}

const byNode = new Map(profile.nodes.map((node) => [node.id, node]));
const parentOf = new Map();
for (const node of profile.nodes) for (const child of node.children ?? []) parentOf.set(child, node.id);
function place(frame) {
  const map = mapOf(frame.url);
  if (map && frame.lineNumber >= 0) {
    const at = map.originalPositionFor({ line: frame.lineNumber + 1, column: frame.columnNumber });
    if (at.source) return `${at.name ?? frame.functionName ?? "(anonymous)"} ${at.source.replace(/^.*node_modules\/\.pnpm\/[^/]+\/node_modules\//, "").replace(/^(\.\.\/)+/, "")}:${at.line}`;
  }
  return `${frame.functionName || "(anonymous)"} ${frame.url.split("/").pop()}:${frame.lineNumber + 1}`;
}

const self = new Map();
const total = new Map();
let sum = 0;
for (let i = 0; i < profile.samples.length; i++) {
  const ms = (profile.timeDeltas[i + 1] ?? 0) / 1000;
  sum += ms;
  let id = profile.samples[i];
  const key = place(byNode.get(id).callFrame);
  self.set(key, (self.get(key) ?? 0) + ms);
  // Inclusive time: once for every function on the stack.
  const seen = new Set();
  while (id !== undefined) {
    const k = place(byNode.get(id).callFrame);
    if (!seen.has(k)) total.set(k, (total.get(k) ?? 0) + ms), seen.add(k);
    id = parentOf.get(id);
  }
}
const top = (m) => [...m.entries()].sort((a, b) => b[1] - a[1]).slice(0, Number(many));
console.log(`${sum.toFixed(0)} ms sampled\n\nself:`);
for (const [k, ms] of top(self)) console.log(`${ms.toFixed(0).padStart(7)} ms  ${k}`);
console.log("\ninclusive:");
for (const [k, ms] of top(total)) console.log(`${ms.toFixed(0).padStart(7)} ms  ${k}`);
