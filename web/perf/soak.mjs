// A long-lived tab, compressed into half an hour: what the page costs at rest before and
// after it has been used much, with others talking in its rooms all the while. See
// README.md beside this file.
//
//   node perf/soak.mjs        (from web/, with the app served at SMALTINO_WEB_URL)
//
//   SMALTINO_WEB_URL   where the app is served (a production build: perf/soak.sh)
//   SMALTINO_LAB_URL   the lab homeserver (default http://localhost:38008)
//   SOAK_OUT           folder for samples.jsonl, profiles and the log (required)
//   SOAK_SWITCHES      how many times rooms are switched in the use (default 200)
//   SOAK_IDLE          minutes of each idle phase (default 5)
//   SOAK_BASELINE      minutes of the fresh tab's idle (default 3)
//   SOAK_HEADED        1 for a window (needs a display)
//   SOAK_PLAN          "busy" for a shorter run instead: a busy room open, short and then
//                      read back to its start (how the cost of an update grows with what is
//                      loaded)
//   SOAK_TRACE         1 for a trace of the busy plan's last phase, after its samples: what
//                      the page was laid out and its styles worked out again for (trace())
//   SOAK_CSS           style put into the page over the app's own, to try a change of it

import { mkdirSync, readFileSync, readdirSync, appendFileSync, writeFileSync } from "node:fs";
import { resolve } from "node:path";
import { chromium } from "@playwright/test";

const BASE = process.env.SMALTINO_WEB_URL;
const LAB = process.env.SMALTINO_LAB_URL ?? "http://localhost:38008";
const OUT = process.env.SOAK_OUT;
if (!BASE || !OUT) throw new Error("SMALTINO_WEB_URL and SOAK_OUT are needed");
const SWITCHES = Number(process.env.SOAK_SWITCHES ?? 200);
const IDLE_MIN = Number(process.env.SOAK_IDLE ?? 4);
const BASELINE_MIN = Number(process.env.SOAK_BASELINE ?? 3);
const SAMPLE_EVERY = 30_000;
/** How much was said in the long room before the tab opened: read back in full at the end. */
const LONG_HISTORY = Number(process.env.SOAK_LONG_HISTORY ?? 600);
const PLAN = process.env.SOAK_PLAN ?? "day";
const PICTURE = resolve("../tests/fixtures/picture.png");
mkdirSync(OUT, { recursive: true });

const started = Date.now();
const log = (...what) => {
  const line = `${((Date.now() - started) / 1000).toFixed(0).padStart(5)}s ${what.join(" ")}`;
  console.log(line);
  appendFileSync(`${OUT}/soak.log`, line + "\n");
};
const sleep = (ms) => new Promise((done) => setTimeout(done, ms));
const pick = (list) => list[Math.floor(Math.random() * list.length)];

// --- The lab server, over its API --------------------------------------------------------

async function api(method, path, body, token) {
  const response = await fetch(`${LAB}/_matrix/client/v3${path}`, {
    method,
    headers: { "Content-Type": "application/json", ...(token ? { Authorization: `Bearer ${token}` } : {}) },
    body: body === undefined ? undefined : JSON.stringify(body),
  });
  if (!response.ok) throw new Error(`${method} ${path}: ${response.status} ${await response.text()}`);
  return response.json();
}

async function account(name, displayName) {
  const password = `${name}-secret`;
  await api("POST", "/register", { username: name, password, inhibit_login: true, auth: { type: "m.login.dummy" } });
  const { access_token, user_id } = await api("POST", "/login", {
    type: "m.login.password",
    identifier: { type: "m.id.user", user: name },
    password,
  });
  if (displayName) await api("PUT", `/profile/${encodeURIComponent(user_id)}/displayname`, { displayname: displayName }, access_token);
  return { name, password, userId: user_id, token: access_token, displayName };
}

let txn = 0;
const send = async (bot, roomId, content, type = "m.room.message") =>
  (await api("PUT", `/rooms/${encodeURIComponent(roomId)}/send/${type}/soak-${Date.now()}-${txn++}`, content, bot.token)).event_id;

// --- What is measured --------------------------------------------------------------------

/** Every thread of every process of this browser, by /proc: CPU seconds by process kind and thread name. */
function threadTimes(rootPid) {
  const ticks = 100; // USER_HZ
  const all = readdirSync("/proc").filter((d) => /^\d+$/.test(d));
  const parent = new Map();
  for (const pid of all) {
    try {
      const stat = readFileSync(`/proc/${pid}/stat`, "utf8");
      parent.set(Number(pid), Number(stat.slice(stat.lastIndexOf(")") + 2).split(" ")[1]));
    } catch {}
  }
  const mine = new Set([rootPid]);
  for (let grew = true; grew; ) {
    grew = false;
    for (const [pid, ppid] of parent) if (!mine.has(pid) && mine.has(ppid)) mine.add(pid), (grew = true);
  }
  const out = {};
  for (const pid of mine) {
    let kind = "browser";
    try {
      const cmd = readFileSync(`/proc/${pid}/cmdline`, "utf8");
      const type = /--type=([a-z-]+)/.exec(cmd)?.[1];
      if (type) kind = type === "utility" ? `utility:${/--utility-sub-type=([\w.]+)/.exec(cmd)?.[1] ?? "?"}` : type;
      if (type === "renderer" && cmd.includes("--extension-process")) kind = "extension";
    } catch {
      continue;
    }
    try {
      const rss = /VmRSS:\s+(\d+)/.exec(readFileSync(`/proc/${pid}/status`, "utf8"))?.[1];
      if (rss) out[`rss|${kind}`] = (out[`rss|${kind}`] ?? 0) + Number(rss) / 1024;
    } catch {}
    let tasks = [];
    try {
      tasks = readdirSync(`/proc/${pid}/task`);
    } catch {}
    for (const tid of tasks) {
      try {
        const stat = readFileSync(`/proc/${pid}/task/${tid}/stat`, "utf8");
        const comm = stat.slice(stat.indexOf("(") + 1, stat.lastIndexOf(")"));
        const fields = stat.slice(stat.lastIndexOf(")") + 2).split(" ");
        const cpu = (Number(fields[11]) + Number(fields[12])) / ticks;
        const key = `${kind}|${comm.replace(/\d+$/, "")}`;
        out[key] = (out[key] ?? 0) + cpu;
      } catch {}
    }
  }
  return out;
}

/** A CDP session's way to a worker of the page, through the page's own session (Target.sendMessageToTarget). */
class WorkerChannel {
  constructor(cdp, sessionId) {
    this.cdp = cdp;
    this.sessionId = sessionId;
    this.next = 1;
    this.waiting = new Map();
    cdp.on("Target.receivedMessageFromTarget", ({ sessionId: from, message }) => {
      if (from !== this.sessionId) return;
      const reply = JSON.parse(message);
      const asked = this.waiting.get(reply.id);
      if (!asked) return;
      this.waiting.delete(reply.id);
      if (reply.error) asked.reject(new Error(JSON.stringify(reply.error)));
      else asked.resolve(reply.result);
    });
  }
  send(method, params = {}) {
    const id = this.next++;
    return new Promise((resolve, reject) => {
      this.waiting.set(id, { resolve, reject });
      this.cdp.send("Target.sendMessageToTarget", { sessionId: this.sessionId, message: JSON.stringify({ id, method, params }) }).catch(reject);
    });
  }
}

/** Sums a .cpuprofile by function: self time in ms, the top `n`. */
function hottest(profile, n = 25) {
  const byNode = new Map(profile.nodes.map((node) => [node.id, node]));
  const self = new Map();
  const dt = profile.timeDeltas;
  for (let i = 0; i < profile.samples.length; i++) {
    const node = byNode.get(profile.samples[i]);
    const f = node.callFrame;
    const key = `${f.functionName || "(anonymous)"} ${f.url.split("/").pop()}:${f.lineNumber + 1}`;
    self.set(key, (self.get(key) ?? 0) + (dt[i + 1] ?? 0) / 1000);
  }
  const total = [...self.values()].reduce((a, b) => a + b, 0);
  return { totalMs: Math.round(total), top: [...self.entries()].sort((a, b) => b[1] - a[1]).slice(0, n).map(([k, ms]) => `${ms.toFixed(0).padStart(6)} ms  ${k}`) };
}

// --- The page's traffic with its worker, counted from inside the page --------------------

// Every request to the core and every message back, by kind; the streams the page opened
// and ended (subscribe, openTimeline / unsubscribe, closeTimeline), and what still comes for
// a stream once the core has answered that it ended (what was on its way when the page asked
// to end it is counted apart). Also the object URLs made and not let go of (pictures, the
// files laid ready), and the addresses written to the tab's icons.
const COUNT_WORKER = () => {
  const counts = {
    requests: {},
    events: 0,
    eventsAfterEnd: 0,
    eventsWhileEnding: 0,
    replies: 0,
    open: new Set(),
    ending: new Map(),
    endingStreams: new Set(),
    ended: new Set(),
    byListener: {},
    urlsMade: 0,
    urls: new Set(),
    iconWrites: 0,
  };
  window.__soak = counts;
  const Original = window.Worker;
  window.Worker = class extends Original {
    constructor(...args) {
      super(...args);
      this.addEventListener("message", ({ data }) => {
        if (data && "event" in data) {
          counts.events++;
          counts.byListener[data.event] = (counts.byListener[data.event] ?? 0) + 1;
          if (counts.ended.has(data.event)) counts.eventsAfterEnd++;
          else if (counts.endingStreams.has(data.event)) counts.eventsWhileEnding++;
        } else {
          counts.replies++;
          const stream = counts.ending.get(data?.id);
          if (stream !== undefined) {
            counts.ending.delete(data.id);
            counts.endingStreams.delete(stream);
            counts.ended.add(stream);
          }
        }
      });
    }
    postMessage(message, ...rest) {
      if (message && message.op) {
        const name = message.op === "client" || message.op === "subscribe" || message.op === "timeline" ? `${message.op}:${message.method}` : message.op;
        counts.requests[name] = (counts.requests[name] ?? 0) + 1;
        if (message.op === "subscribe" || message.op === "openTimeline") counts.open.add(message.listener);
        const ends = message.op === "unsubscribe" ? message.listener : message.op === "closeTimeline" ? message.handle : undefined;
        if (ends !== undefined) counts.ending.set(message.id, ends), counts.endingStreams.add(ends), counts.open.delete(ends);
      }
      return super.postMessage(message, ...rest);
    }
  };
  const create = URL.createObjectURL.bind(URL);
  const revoke = URL.revokeObjectURL.bind(URL);
  URL.createObjectURL = (object) => {
    const url = create(object);
    counts.urlsMade++;
    counts.urls.add(url);
    return url;
  };
  URL.revokeObjectURL = (url) => {
    counts.urls.delete(url);
    revoke(url);
  };
  new MutationObserver((changes) => {
    for (const change of changes) if (change.target.matches?.('link[rel~="icon"]')) counts.iconWrites++;
  }).observe(document, { subtree: true, attributes: true, attributeFilter: ["href"] });
};

// --- The run -----------------------------------------------------------------------------

const run = Date.now().toString(36);
log(`run ${run}: app ${BASE}, lab ${LAB}`);
const me = await account(`cpu${run}`, `Tester ${run}`);
const NAMES = ["Anna", "Bram", "Cor", "Dirk", "Eva", "Fenna", "Gijs", "Hanna"];
const bots = [];
for (const name of NAMES) bots.push(await account(`${name.toLowerCase()}${run}`, `${name} ${run}`));
const everyone = [me, ...bots];

async function room(name, { encrypted = false } = {}) {
  const { room_id } = await api(
    "POST",
    "/createRoom",
    {
      name,
      preset: "private_chat",
      invite: everyone.slice(2).map((u) => u.userId).concat(me.userId),
      ...(encrypted ? { initial_state: [{ type: "m.room.encryption", state_key: "", content: { algorithm: "m.megolm.v1.aes-sha2" } }] } : {}),
    },
    bots[0].token,
  );
  for (const u of everyone) if (u !== bots[0]) await api("POST", `/join/${encodeURIComponent(room_id)}`, {}, u.token);
  return { id: room_id, name, recent: [] };
}

const rooms = [];
for (const name of ["Kitchen", "Garden", "Workshop", "Attic", "Cellar"]) rooms.push(await room(`${name} ${run}`));
rooms.push(await room(`Vault ${run}`, { encrypted: true }));
const long = await room(`Archive ${run}`);
rooms.push(long);
// History: a far-back message to be found, and much after it; some in every room.
await send(bots[1], long.id, { msgtype: "m.text", body: "the cobalt came in on Tuesday" });
for (let n = 1; n <= LONG_HISTORY; n++) await send(pick(bots), long.id, { msgtype: "m.text", body: `archive line ${n}: ${"lorem ipsum ".repeat(1 + (n % 5))}` });
for (const r of rooms.slice(0, 5)) {
  for (let n = 1; n <= 40; n++) r.recent.push(await send(pick(bots), r.id, { msgtype: "m.text", body: `${r.name} history ${n}` }));
}
log(`${rooms.length} rooms with ${everyone.length} people each`);

// Others talking: a message every few seconds somewhere, reactions, typing, receipts,
// now and then an edit or a reply; most of it where the user is (the first rooms).
let talking = true;
let talked = 0;
/** The room most of the talk goes to, if one does (the busy plan), and the pause between messages. */
let focus;
let pause = [1500, 3000];
async function talk() {
  const EMOJI = ["👍", "❤️", "😂", "🎉", "👀", "🙏"];
  let tick = 0;
  while (talking) {
    tick++;
    const r = focus && Math.random() < 0.8 ? focus : Math.random() < 0.6 ? pick(rooms.slice(0, 3)) : pick(rooms);
    const bot = pick(bots);
    try {
      // Typing, then the message, then receipts from some.
      await api("PUT", `/rooms/${encodeURIComponent(r.id)}/typing/${encodeURIComponent(bot.userId)}`, { typing: true, timeout: 6000 }, bot.token);
      await sleep(1200);
      let id;
      if (r.recent.length > 3 && tick % 9 === 0) {
        const target = pick(r.recent.slice(-5));
        id = await send(bot, r.id, { msgtype: "m.text", body: `> reply\n\nanswering ${tick}`, "m.relates_to": { "m.in_reply_to": { event_id: target } } });
      } else {
        id = await send(bot, r.id, { msgtype: "m.text", body: `${bot.displayName} says ${tick}: ${"words ".repeat(1 + (tick % 12))}` });
      }
      r.recent.push(id);
      if (r.recent.length > 50) r.recent.shift();
      await api("PUT", `/rooms/${encodeURIComponent(r.id)}/typing/${encodeURIComponent(bot.userId)}`, { typing: false }, bot.token);
      for (const reader of bots.filter(() => Math.random() < 0.4)) {
        await api("POST", `/rooms/${encodeURIComponent(r.id)}/receipt/m.read/${encodeURIComponent(id)}`, {}, reader.token).catch(() => {});
      }
      if (tick % 2 === 0) {
        const target = pick(r.recent.slice(-8));
        await send(pick(bots), r.id, { "m.relates_to": { rel_type: "m.annotation", event_id: target, key: pick(EMOJI) } }, "m.reaction").catch(() => {});
      }
      talked++;
    } catch (e) {
      log(`talk: ${e.message.slice(0, 160)}`);
    }
    await sleep(pause[0] + Math.random() * (pause[1] - pause[0]));
  }
}

const browser = await chromium.launch({
  headless: process.env.SOAK_HEADED !== "1",
  // (The marker finds the browser's process among the others' Chromiums.)
  args: ["--disable-audio-output", "--disable-audio-input", `--soak-marker=${run}`],
});
const rootPid = readdirSync("/proc")
  .filter((d) => /^\d+$/.test(d))
  .find((pid) => {
    try {
      const cmd = readFileSync(`/proc/${pid}/cmdline`, "utf8");
      return cmd.includes(`--soak-marker=${run}`) && !cmd.includes("--type=");
    } catch {
      return false;
    }
  });
log(`browser process ${rootPid}`);
const context = await browser.newContext({ viewport: { width: 1400, height: 900 }, locale: "en-US" });
await context.grantPermissions(["clipboard-read", "clipboard-write"], { origin: new URL(BASE).origin });
await context.addInitScript(COUNT_WORKER);
// SOAK_CSS: style put into the page as it loads, over the app's own: to try what a change of
// the style sheet would do to the cost before making it. (A sheet of the page's own, through
// the CSSOM: a <style> put in is refused by the site's Content-Security-Policy, style-src
// 'self', which vite preview sends as the site does, and was, with no word but in the console:
// the tries of December 2026 measured the app as it was.)
if (process.env.SOAK_CSS) {
  await context.addInitScript((css) => {
    const sheet = new CSSStyleSheet();
    sheet.replaceSync(css);
    document.adoptedStyleSheets = [...document.adoptedStyleSheets, sheet];
  }, process.env.SOAK_CSS);
}
const page = await context.newPage();
const errors = [];
page.on("pageerror", (e) => errors.push(e.message));
const cdp = await context.newCDPSession(page);
await cdp.send("Performance.enable", { timeDomain: "threadTicks" });

// The core's worker, once it is there.
let worker;
cdp.on("Target.detachedFromTarget", ({ sessionId }) => {
  if (worker?.sessionId === sessionId) worker = undefined;
});
cdp.on("Target.attachedToTarget", ({ sessionId, targetInfo }) => {
  if (targetInfo.type === "worker" && !worker) {
    worker = new WorkerChannel(cdp, sessionId);
    log(`attached to the worker ${targetInfo.url.split("/").pop()}`);
  }
});
await cdp.send("Target.setAutoAttach", { autoAttach: true, waitForDebuggerOnStart: false, flatten: false });

await page.goto(BASE);
await page.getByLabel("Server").fill(LAB);
await page.getByLabel("Username").fill(me.name);
await page.getByLabel("Password").fill(me.password);
await page.getByRole("button", { name: "Sign in" }).click();
const nav = page.getByRole("navigation", { name: "Rooms" });
await nav.waitFor({ timeout: 60_000 });
const row = (name) => nav.locator("button.room-row").filter({ hasText: name });
for (const r of rooms) await row(r.name).waitFor({ timeout: 60_000 });
log("signed in, all rooms listed");
if (worker) await worker.send("Runtime.enable").catch((e) => log(`worker Runtime.enable: ${e.message}`));

void talk();

let phase = "fresh";
let last;
async function sample() {
  const metrics = Object.fromEntries((await cdp.send("Performance.getMetrics")).metrics.map((m) => [m.name, m.value]));
  const threads = rootPid ? threadTimes(Number(rootPid)) : {};
  let workerHeap;
  if (worker) workerHeap = await worker.send("Runtime.getHeapUsage").catch(() => undefined);
  const inPage = await page
    .evaluate(() => ({
      animations: document.getAnimations().length,
      runningAnimations: document.getAnimations().filter((a) => a.playState === "running").length,
      animated: [...new Set(document.getAnimations().map((a) => `${a.animationName ?? a.constructor.name} on ${a.effect?.target?.className ?? "?"}`))].slice(0, 12),
      elements: document.getElementsByTagName("*").length,
      messages: document.querySelectorAll("li.message").length,
      requests: window.__soak.requests,
      events: window.__soak.events,
      eventsAfterEnd: window.__soak.eventsAfterEnd,
      eventsWhileEnding: window.__soak.eventsWhileEnding,
      urlsAlive: window.__soak.urls.size,
      urlsMade: window.__soak.urlsMade,
      iconWrites: window.__soak.iconWrites,
      streamsOpen: window.__soak.open.size,
      streamsEnded: window.__soak.ended.size,
      busiestListeners: Object.entries(window.__soak.byListener).sort((a, b) => b[1] - a[1]).slice(0, 6),
    }))
    .catch((e) => ({ error: e.message }));
  const now = { t: Date.now(), phase, metrics, threads, workerHeap, inPage, talked };
  if (last) {
    const wall = (now.t - last.t) / 1000;
    const d = (name) => (metrics[name] ?? 0) - (last.metrics[name] ?? 0);
    const busy = {};
    for (const [key, cpu] of Object.entries(threads)) {
      if (key.startsWith("rss|")) continue;
      const was = last.threads[key] ?? 0;
      if (cpu - was > 0.05 * wall) busy[key] = Math.round((100 * (cpu - was)) / wall);
    }
    const renderer = Object.entries(threads)
      .filter(([k]) => k.startsWith("renderer|"))
      .reduce((sum, [k, cpu]) => sum + cpu - (last.threads[k] ?? 0), 0);
    const gpu = Object.entries(threads)
      .filter(([k]) => k.startsWith("gpu-process|"))
      .reduce((sum, [k, cpu]) => sum + cpu - (last.threads[k] ?? 0), 0);
    const requests = {};
    for (const [k, v] of Object.entries(inPage.requests ?? {})) if (v - (last.inPage.requests?.[k] ?? 0) > 0) requests[k] = v - (last.inPage.requests?.[k] ?? 0);
    now.summary = {
      rendererCpu: Math.round((100 * renderer) / wall),
      rendererRssMB: Math.round(threads["rss|renderer"] ?? 0),
      gpuCpu: Math.round((100 * gpu) / wall),
      mainThread: Math.round((100 * d("TaskDuration")) / wall),
      script: Math.round((100 * d("ScriptDuration")) / wall),
      layout: Math.round((100 * d("LayoutDuration")) / wall),
      style: Math.round((100 * d("RecalcStyleDuration")) / wall),
      layouts: d("LayoutCount"),
      styles: d("RecalcStyleCount"),
      heapMB: Math.round(metrics.JSHeapUsedSize / 1e6),
      workerHeapMB: workerHeap ? Math.round(workerHeap.usedSize / 1e6) : undefined,
      nodes: metrics.Nodes,
      listeners: metrics.JSEventListeners,
      eventsPerMin: Math.round(((inPage.events - last.inPage.events) * 60) / wall),
      busyThreads: busy,
    };
    log(
      `[${phase}] renderer ${now.summary.rendererCpu}% (main ${now.summary.mainThread}%: script ${now.summary.script}, layout ${now.summary.layout}, style ${now.summary.style}) gpu ${now.summary.gpuCpu}% ` +
        `heap ${now.summary.heapMB} MB worker ${now.summary.workerHeapMB} MB nodes ${now.summary.nodes} listeners ${now.summary.listeners} ` +
        `anims ${inPage.runningAnimations}/${inPage.animations} msgs ${inPage.messages} rss ${now.summary.rendererRssMB} MB streams ${inPage.streamsOpen} open/${inPage.streamsEnded} ended ` +
        `(${inPage.eventsAfterEnd} events after their end, ${inPage.eventsWhileEnding} on their way) events/min ${now.summary.eventsPerMin} ` +
        `object URLs ${inPage.urlsAlive} kept/${inPage.urlsMade} made icon writes ${inPage.iconWrites} talked ${talked}`,
    );
    log(`    threads ${JSON.stringify(busy)} requests ${JSON.stringify(requests)}`);
  }
  appendFileSync(`${OUT}/samples.jsonl`, JSON.stringify(now) + "\n");
  last = now;
}

async function profile(name) {
  await cdp.send("Profiler.enable");
  await cdp.send("Profiler.start");
  if (worker) await worker.send("Profiler.enable").then(() => worker.send("Profiler.start")).catch((e) => log(`worker profiler: ${e.message}`));
  await sleep(10_000);
  const { profile: main } = await cdp.send("Profiler.stop");
  writeFileSync(`${OUT}/${name}-main.cpuprofile`, JSON.stringify(main));
  const hotMain = hottest(main);
  log(`profile ${name} main thread: ${hotMain.totalMs} ms sampled\n${hotMain.top.join("\n")}`);
  if (worker) {
    const stopped = await worker.send("Profiler.stop").catch((e) => log(`worker profiler: ${e.message}`));
    if (stopped?.profile) {
      writeFileSync(`${OUT}/${name}-worker.cpuprofile`, JSON.stringify(stopped.profile));
      const hotWorker = hottest(stopped.profile);
      log(`profile ${name} worker: ${hotWorker.totalMs} ms sampled\n${hotWorker.top.join("\n")}`);
    }
  }
}

/**
 * A trace of the page for `seconds` (SOAK_TRACE=1, at the end of the busy plan): what its main
 * thread did and for how long, how often the page was laid out and over how much of it, and
 * what set that and its styles off, as the browser tracks it. In `NAME.trace.json` (for
 * DevTools' Performance panel), the most of it in soak.log.
 */
async function trace(name, seconds = 8) {
  const events = [];
  const collect = (e) => events.push(...e.value);
  cdp.on("Tracing.dataCollected", collect);
  await cdp.send("Tracing.start", {
    categories: "devtools.timeline,disabled-by-default-devtools.timeline.invalidationTracking",
    transferMode: "ReportEvents",
  });
  await sleep(seconds * 1000);
  const complete = new Promise((resolve) => cdp.once("Tracing.tracingComplete", resolve));
  await cdp.send("Tracing.end");
  await complete;
  cdp.off("Tracing.dataCollected", collect);
  writeFileSync(`${OUT}/${name}.trace.json`, JSON.stringify({ traceEvents: events }));
  const main = new Set(events.filter((e) => e.name === "thread_name" && e.args?.name === "CrRendererMain").map((e) => `${e.pid}:${e.tid}`));
  const onMain = events.filter((e) => e.ph === "X" && main.has(`${e.pid}:${e.tid}`));
  const took = new Map();
  for (const e of onMain) took.set(e.name, (took.get(e.name) ?? 0) + (e.dur ?? 0) / 1000);
  const layouts = onMain.filter((e) => e.name === "Layout");
  const laidOut = layouts.reduce((all, e) => all + (e.args?.beginData?.totalObjects ?? 0), 0) / Math.max(1, layouts.length);
  const most = (kind, key, many = 8) => {
    const counted = new Map();
    for (const e of events) if (e.name === kind) counted.set(key(e.args?.data ?? {}), (counted.get(key(e.args?.data ?? {})) ?? 0) + 1);
    return [...counted].sort((a, b) => b[1] - a[1]).slice(0, many).map(([what, n]) => `      ${n}× ${what}`);
  };
  log(
    [
      `trace ${name} (${seconds} s): ${layouts.length} layouts of ${laidOut.toFixed(0)} objects, ${((took.get("Layout") ?? 0) / Math.max(1, layouts.length)).toFixed(1)} ms each`,
      `    main thread: ${[...took].sort((a, b) => b[1] - a[1]).slice(0, 8).map(([what, ms]) => `${what} ${ms.toFixed(0)} ms`).join(", ")}`,
      "    laid out again for:",
      ...most("LayoutInvalidationTracking", (d) => `${d.reason} ${d.nodeName}`),
      "    styles worked out again for:",
      ...most("ScheduleStyleInvalidationTracking", (d) => `${d.changedClass ?? d.changedAttribute ?? d.changedPseudo ?? d.changedId ?? "?"} on ${d.nodeName}`, 4),
      ...most("StyleRecalcInvalidationTracking", (d) => `${d.reason} ${d.nodeName}`, 4),
    ].join("\n"),
  );
}

/** Idles for `minutes`, sampling; a CPU profile in the middle. */
async function idle(name, minutes) {
  phase = name;
  log(`--- ${name}: idle ${minutes} min`);
  const until = Date.now() + minutes * 60_000;
  let profiled = false;
  await sample();
  while (Date.now() < until) {
    await sleep(Math.min(SAMPLE_EVERY, until - Date.now()));
    await sample();
    if (!profiled && Date.now() > until - (minutes * 60_000) / 2) {
      profiled = true;
      await profile(name);
    }
  }
}

// Exercise an active conversation and a fresh page load.

const composer = () => page.getByRole("textbox", { name: "Message" });
/** The box, once the conversation is open enough to write in. */
async function ready() {
  await page.locator('.composer textarea[aria-label="Message"]:not([disabled])').waitFor({ timeout: 15_000 });
}
const messages = () => page.getByRole("list", { name: "Messages" });
let failures = 0;
async function step(name, what) {
  try {
    await what();
  } catch (e) {
    failures++;
    log(`step ${name} failed: ${e.message.split("\n")[0].slice(0, 200)}`);
    await page.keyboard.press("Escape").catch(() => {});
  }
}
async function open(r) {
  await row(r.name).click();
  await page.locator(".room > header").getByRole("heading", { name: r.name }).waitFor({ timeout: 15_000 });
}
const STYLED = (() => {
  const para = (n) =>
    `<p>Paragraph ${n}: <b>bold words</b>, <i>slanted ones</i>, a <a href="https://example.org/${n}">link</a>, <code>code()</code> and <span style="color: rgb(200, 30, 30); font-family: Georgia">coloured text</span> that goes on for a while.</p>`;
  const html = `<meta charset="utf-8"><div style="font-size: 14px">${Array.from({ length: 14 }, (_, n) => para(n + 1)).join("")}<ul><li>one</li><li>two</li></ul></div>`;
  return { html, text: html.replace(/<[^>]+>/g, (tag) => (tag.startsWith("</p") || tag.startsWith("<li") ? "\n" : "")) };
})();

async function pasteStyled(andSend) {
  await ready();
  await composer().click();
  await page.evaluate(
    async ({ html, text }) =>
      navigator.clipboard.write([new ClipboardItem({ "text/html": new Blob([html], { type: "text/html" }), "text/plain": new Blob([text], { type: "text/plain" }) })]),
    STYLED,
  );
  await page.keyboard.press("Control+V");
  for (let i = 0; i < 25; i++) await page.keyboard.press("Shift+ArrowLeft");
  await page.keyboard.type(" changed");
  for (let i = 0; i < 4; i++) await page.keyboard.press("Shift+ArrowUp");
  for (let i = 0; i < 6; i++) await page.keyboard.press("Shift+ArrowRight");
  await page.keyboard.press("Backspace");
  await page.keyboard.type("again ");
  if (andSend) await page.keyboard.press("Enter");
}

async function mention() {
  await ready();
  const who = pick(NAMES);
  await composer().click();
  await composer().pressSequentially(`@${who.slice(0, 2)}`, { delay: 40 });
  await page.getByRole("listbox", { name: "People to mention" }).getByRole("option").first().waitFor({ timeout: 10_000 });
  await page.keyboard.press("Enter");
  await composer().pressSequentially(" what do you think?", { delay: 20 });
  await page.keyboard.press("Enter");
}

async function reply() {
  await ready();
  const theirs = messages().locator("li.message").filter({ hasText: "says" }).last();
  await theirs.hover();
  await theirs.getByRole("button", { name: "Reply" }).click({ timeout: 10_000 });
  await composer().pressSequentially("agreed", { delay: 20 });
  await page.keyboard.press("Enter");
}

async function react() {
  await ready();
  const theirs = messages().locator("li.message").filter({ hasText: "says" }).last();
  await theirs.hover();
  await theirs.getByRole("button", { name: "React", exact: true }).click({ timeout: 10_000 });
  await theirs.getByRole("button", { name: "React with 👍" }).click({ timeout: 10_000 });
}

async function emojiPicker() {
  await page.getByRole("button", { name: "Emoji", exact: true }).click();
  await page.getByRole("dialog", { name: "Emoji, GIFs and stickers" }).waitFor({ timeout: 10_000 });
  await sleep(500);
  await page.keyboard.press("Escape");
}

async function messageMenu() {
  const theirs = messages().locator("li.message").filter({ hasText: "says" }).last();
  await theirs.click({ button: "right" });
  await page.getByRole("menu").waitFor({ timeout: 10_000 });
  await sleep(300);
  await page.keyboard.press("Escape");
}

async function jumpBack() {
  await open(long);
  await page.locator(".room > header").getByRole("button", { name: "Search", exact: true }).click();
  const search = page.getByRole("complementary", { name: "Search" });
  await search.getByRole("searchbox").fill("cobalt tuesday");
  await search.getByRole("list", { name: "Results" }).getByRole("listitem").first().getByRole("button").click({ timeout: 20_000 });
  await page.getByText("You are looking at older messages.").waitFor({ timeout: 30_000 });
  // Moving about there a little, as a reader does.
  await messages().hover();
  for (let i = 0; i < 5; i++) await page.mouse.wheel(0, 400), await sleep(300);
  for (let i = 0; i < 3; i++) await page.mouse.wheel(0, -500), await sleep(300);
}

/** Reads the open conversation back to its start, and goes to its end again: all of it stays loaded. */
async function readBack() {
  await messages().hover();
  const began = Date.now();
  while (Date.now() - began < 120_000 && !(await page.getByText("This is the beginning of the conversation.").count())) {
    await page.mouse.wheel(0, -3000);
    await sleep(250);
  }
  log(`read back: ${await messages().locator("li.message").count()} messages loaded`);
  await page.getByRole("button", { name: /^Jump to the latest message/ }).click({ timeout: 10_000 });
}

if (PLAN === "busy") {
  // A room of nine where much is said: two talkers at once, most of it in the open room.
  focus = rooms[0];
  pause = [500, 1500];
  void talk();
  await step("first room", async () => {
    await open(rooms[0]);
    await ready();
  });
  await idle("busy, a short room", BASELINE_MIN);
  focus = long;
  await step("the long room", async () => {
    await open(long);
    await ready();
    await readBack();
  });
  await idle("busy, a long room at its end", BASELINE_MIN);
  if (process.env.SOAK_TRACE) await trace("busy, a long room at its end");
  talking = false;
  log(`done: ${errors.length} page errors${errors.length ? `: ${errors.slice(0, 5).join(" | ")}` : ""}`);
  await browser.close();
  process.exit(0);
}

// Open the first conversation in a fresh tab.
await step("first room", async () => {
  await open(rooms[0]);
  await ready();
});
await idle("fresh", BASELINE_MIN);

phase = "use";
log(`--- use: ${SWITCHES} room switches with the rest`);
const useStarted = Date.now();
await step("picture laid ready", async () => {
  await open(rooms[1]);
  await ready();
  await page.locator('.composer input[type="file"]').first().setInputFiles(PICTURE);
  await page.locator(".composer .picked").waitFor({ timeout: 10_000 });
});
for (let i = 1; i <= SWITCHES; i++) {
  const r = rooms[i % rooms.length];
  await step(`switch ${i}`, () => open(r));
  if (i % 7 === 0) await step("mention", mention);
  if (i % 11 === 0) await step("reply", reply);
  if (i % 13 === 0) await step("react", react);
  if (i % 17 === 0) await step("emoji picker", emojiPicker);
  if (i % 19 === 0) await step("message menu", messageMenu);
  if (i % 23 === 0) await step("say", async () => {
    await ready();
    await composer().fill(`a plain word ${i}`);
    await page.keyboard.press("Enter");
  });
  if (i % 37 === 0) await step("paste styled", () => pasteStyled(r !== rooms[2]));
  if (i % 40 === 0) {
    await step("jump back", jumpBack);
    await sleep(15_000);
    await step("back to the latest", () => page.getByRole("button", { name: "Back to the latest" }).click({ timeout: 10_000 }));
  }
  if (Date.now() - (last?.t ?? 0) > SAMPLE_EVERY) await sample();
  await sleep(400);
}
log(`use took ${Math.round((Date.now() - useStarted) / 1000)} s, ${failures} failed steps`);

await step("to a room", () => open(rooms[0]));
await idle("used, in a room", IDLE_MIN);
await step("jump back to stay", jumpBack);
await idle("used, at an older message", IDLE_MIN);

// A conversation read far back and then followed at its end, as one left open for hours
// holds what was said in it all that time: everything that is loaded stays loaded.
await step("read the long room back", async () => {
  await page.getByRole("button", { name: "Back to the latest" }).click({ timeout: 10_000 });
  await page.getByText("You are looking at older messages.").waitFor({ state: "detached", timeout: 20_000 });
  await readBack();
});
await idle("used, a long room at its end", IDLE_MIN);
  const began = Date.now();
  while (Date.now() - began < 120_000 && !(await page.getByText("This is the beginning of the conversation.").count())) {
    await page.mouse.wheel(0, -3000);
    await sleep(250);
  }

// Reload the page.
await page.reload();
await nav.waitFor({ timeout: 60_000 });
await sleep(5_000);
if (worker) await worker.send("Runtime.enable").catch(() => {});
last = undefined;
await idle("reloaded", BASELINE_MIN);

talking = false;
log(`done: ${errors.length} page errors${errors.length ? `: ${errors.slice(0, 5).join(" | ")}` : ""}`);
await browser.close();
