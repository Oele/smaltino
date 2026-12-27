// smaltino's service worker (registered by src/webPush.ts): shows what the push gateway hands on
// while no tab of smaltino is looked at (Web Push), and leads a click on a notification to its
// room. It handles no requests: the app loads as it would without it.
//
// What arrives, decrypted by the browser: the room's ID and name, the event's ID, the name of
// who wrote, whether it is an invitation, a call or a message, and how much is unread. Never
// what was said. Where that is all there is, that is what is shown.
//
// Which of the two says more is settled by the stores, the browser's databases that hold the
// device's keys: a page of smaltino whose core runs holds them, by a lock of the browser's
// (src/core/worker.ts, `holdStores`), for as long as it lives.
//
// - A page holds them: it says what arrives itself, with what was said, through this worker
//   too (notify.ts), so that a newer notification about a room takes the place of the older
//   one. This waits a moment for it, and says the push's words where the page does not.
// - Nobody holds them (no page of smaltino is open, or none has begun): this takes them, and
//   reads the message with the core, as iOS's extension for notifications does (the core's
//   `woken.rs`): who wrote and what, also in an encrypted room, in the words the page uses,
//   in the language chosen there. A message the user is not to be told of (a reaction, an
//   edit, a room their settings keep quiet) is not shown, as on Android. Where the core finds
//   nothing better (the event not found in time, no session kept, anything that fails), the
//   push's words are shown, as without it. A ring found so is watched while the push lasts,
//   and becomes "Missed call" as soon as its caller gives up (`watched`).
//
// Whichever says it, it says as much as the user chose in the settings for this browser: who
// wrote, where and what; who and where only; or nothing but "New message" and "Incoming call"
// (notify.ts, `NotificationShows`; `shows` here).
//
// A page that loads meanwhile waits for the stores until this is done (at most some twenty
// seconds), and finds a session that was renewed here (src/core/accounts.ts).

/** How long an open page of smaltino is given to say what a push is about, before this does. */
const PAGE_SAYS_IT_WITHIN_MS = 4000;
/** The lock a page's core holds the stores by (src/core/worker.ts). */
const STORES = "smaltino.stores";
/**
 * How long reading a message here may take, counted from when the push came. A browser gives
 * a push some thirty seconds; past what this leaves the push's words are shown.
 */
const READ_WITHIN_MS = 20000;
/** How long the core is given at most for one try; a renewal of the tokens under way then is waited for up to six seconds more. */
const CORE_WITHIN_MS = 12000;
/** Less time left than this, and the core is not asked (again). */
const CORE_NEEDS_MS = 3000;

// The core, as a plain script (scripts/build-web.sh): the glue, which says which WebAssembly
// it goes with. The browser keeps it with this worker, so that the two always match. Where it
// is not there this worker does what it did before it.
try {
  importScripts("core/core.js");
} catch (e) {
  console.warn("smaltino: no core for the service worker:", e);
}

self.addEventListener("install", () => self.skipWaiting());
self.addEventListener("activate", (event) => event.waitUntil(self.clients.claim()));

/** The words in English, for what the page has not kept (a page of before they were said there). */
const ENGLISH = {
  message: "New message",
  someone: "Someone",
  in: "{who} in {room}",
  invited: "{who} invited you",
  toRoom: "to {room}",
  toTalk: "to talk",
  calling: "{name} is calling",
  callingIn: "{name} is calling, in {room}",
  started: "{name} started a call",
  startedIn: "{name} started a call in {room}",
  missed: "Missed call",
  missedCalls: "{n} missed calls",
  nameIn: "{name} in {room}",
  incoming: "Incoming call",
  incomingVoice: "Incoming voice call",
  incomingVideo: "Incoming video call",
  lines: {
    "Voice message": "Voice message",
    "Message deleted": "Message deleted",
    "Waiting for this message": "Waiting for this message",
    "Room updated": "Room updated",
    Call: "Call",
    "Unsupported message": "Unsupported message",
    Sticker: "Sticker",
    Poll: "Poll",
    "New message": "New message",
    "Message with a spoiler": "Message with a spoiler",
    "[Live location]": "[Live location]",
  },
  kinds: { image: "picture", video: "video", audio: "sound", file: "file" },
  poll: "Poll: {question}",
  location: "Location",
  test: "Test notification",
  testCame: "Push works: this came through this browser's push service.",
};

/** The words to say things with, in the user's language, as the page kept them (webPush.ts). */
async function words() {
  try {
    const cache = await caches.open("smaltino-words");
    const kept = await cache.match(new URL("smaltino-words", self.registration.scope).href);
    if (kept) return { ...ENGLISH, ...(await kept.json()) };
  } catch {
    // In English, then.
  }
  return ENGLISH;
}

/**
 * How much a notification shows, as chosen in the page's settings (notify.ts,
 * `NotificationShows`): "all" (who, where and what), "names" (who and where), or "nothing"
 * ("New message", "Incoming call"). Read anew for every push: it may have been chosen since.
 */
async function shows() {
  try {
    const chosen = await kept("notification-shows");
    return chosen === "names" || chosen === "nothing" ? chosen : "all";
  } catch {
    // Nothing kept for this worker: as it comes.
    return "all";
  }
}

/** Read at display time, also after a slow push or a wait for a caller to hang up. */
async function silent(kind) {
  const kinds = await kept("notification-silent").catch(() => undefined);
  return kinds?.split(" ").includes(kind) || undefined;
}

/** What marks a test notification from the settings (webPush.ts, `testWebPush`). */
const TEST_MARK = "$smaltino-push-test-";

/**
 * A test notification, sent from the settings: the page that waits for it is told it came,
 * and it is shown, as Android shows its test (also while smaltino is looked at): that the
 * browser shows what arrives is part of what is tested.
 */
async function tested(told) {
  const windows = await self.clients.matchAll({ type: "window", includeUncontrolled: true });
  for (const window of windows) window.postMessage({ smaltino: "push-test", event_id: told.event_id });
  const say = await words();
  await self.registration.showNotification(say.test, {
    body: say.testCame,
    silent: await silent("message"),
    tag: "smaltino-push-test",
    icon: new URL("apple-touch-icon.png", self.registration.scope).href,
    data: { event_id: told.event_id },
  });
}

function filled(text, values) {
  return text.replace(/\{(\w+)\}/g, (whole, name) => (name in values ? values[name] : whole));
}

/** The Matrix ID without its server part, for one who has no name (format.ts, `localpart`). */
function localpart(userId) {
  const plain = userId.startsWith("@") ? userId.slice(1) : userId;
  return plain.split(":")[0] || plain;
}

/**
 * The title and the words below it, of what the push alone says (as the page says them:
 * notify.ts), as much as `showing` lets them say (`shows`). The push says no words of a
 * message: with names only, it says what it would anyway.
 */
function wording(told, say, showing) {
  if (showing === "nothing") return { title: told.kind === "call" ? say.incoming : say.message, body: "" };
  const who = told.sender || say.someone;
  const room = told.room_name && told.room_name !== who ? told.room_name : undefined;
  if (told.kind === "invitation") {
    return { title: filled(say.invited, { who }), body: room ? filled(say.toRoom, { room }) : say.toTalk };
  }
  if (told.kind === "call") {
    return { title: room ? filled(say.callingIn, { name: who, room }) : filled(say.calling, { name: who }), body: "" };
  }
  return { title: room ? filled(say.in, { who, room }) : who, body: say.message };
}

/** A message in one line as the core words it, in the user's language (format.ts, `oneLine`). */
function oneLine(text, say) {
  // (Its own words only: not what every object has, such as "valueOf".)
  if (Object.hasOwn(say.lines, text)) return say.lines[text];
  const media = /^\[(image|video|audio|file)\] /.exec(text);
  if (media) return `[${say.kinds[media[1]] ?? media[1]}] ${text.slice(media[0].length)}`;
  if (text.startsWith("Poll: ")) return filled(say.poll, { question: text.slice(6) });
  // A message with something hidden in it, and why, in its writer's words. (The words kept by an
  // older page have no line for it.)
  if (text.startsWith("Message with a spoiler (")) return `${say.lines["Message with a spoiler"] ?? "Message with a spoiler"}${text.slice(22)}`;
  if (text === "[Location]") return `[${say.location}]`;
  if (text.startsWith("[Location] ")) return `[${say.location}] ${text.slice(11)}`;
  return text;
}

/**
 * The title and the words below it of what the core announces, as the page says them
 * (notify.ts, `wording`), as much as `showing` lets them say.
 */
function announced(announcement, say, showing) {
  if (showing === "nothing") return { title: say.message, body: "" };
  const who = announcement.sender.display_name ?? localpart(announcement.sender.user_id);
  const room = announcement.room_name;
  if (announcement.is_invitation) {
    return { title: filled(say.invited, { who }), body: announcement.is_direct || !room ? say.toTalk : filled(say.toRoom, { room }) };
  }
  // A conversation between two is named after the other person.
  const title = announcement.is_direct || !room || room === who ? who : filled(say.in, { who, room });
  return { title, body: showing === "names" ? say.message : oneLine(announcement.text, say) };
}

/**
 * The title and the words below it of a call that the core found: who is calling, and where
 * if that is not said by who, and whether by voice or by video, if the caller's app says
 * (Ringing.tsx); or, rung for and over by now, that it was missed (notify.ts, `announceMissed`),
 * said by `showMissed`. Where `showing` is to say nothing of who, that someone is calling, or
 * that a call was missed.
 */
function rung(ring, say, showing) {
  const name = ring.caller.display_name ?? localpart(ring.caller.user_id);
  const room = ring.room_name;
  // A conversation of two is named after the other: saying it twice says nothing.
  const elsewhere = room !== "" && room !== name;
  if (ring.rings && ring.until <= Date.now()) {
    const body = showing === "nothing" ? "" : elsewhere ? filled(say.nameIn, { name, room }) : name;
    return { title: say.missed, body, missed: true };
  }
  if (showing === "nothing") return { title: say.incoming, body: "" };
  if (ring.rings) {
    const body = ring.video == null ? say.incoming : ring.video ? say.incomingVideo : say.incomingVoice;
    return { title: elsewhere ? filled(say.callingIn, { name, room }) : filled(say.calling, { name }), body };
  }
  return { title: elsewhere ? filled(say.startedIn, { name, room }) : filled(say.started, { name }), body: "" };
}

/** When everything was last read elsewhere: what came before that is not shown any more. */
let allReadAt = 0;

/** Shows a notification about a room, unless everything was read elsewhere since `came`. */
async function show(came, room_id, event_id, { title, body }, kind = "message") {
  const quiet = await silent(kind === "call" ? "call" : "message");
  if (allReadAt > came) return;
  return self.registration.showNotification(title, {
    body,
    tag: room_id,
    silent: quiet,
    icon: new URL("apple-touch-icon.png", self.registration.scope).href,
    data: { room_id, event_id },
  });
}

/**
 * Says a missed call as the page does (notify.ts, `announceMissed`): one notification for a
 * room, beside that of its messages, which counts the calls missed there while it stands.
 */
async function showMissed(came, ring, body, say) {
  if (allReadAt > came) return;
  const { account, counted, last } = await standingMissed(ring.room_id);
  const quiet = await silent("call");
  if (allReadAt > came) return;
  // One that went on from the ring counted last is the same call.
  const missed = ring.goes_on_from && last === ring.goes_on_from ? counted : counted + 1;
  return sayMissed(ring.room_id, { missed, account, last: ring.event_id }, body, say, quiet);
}

/** What the notification of missed calls in a room counts for the account pushes come for. */
async function standingMissed(room_id) {
  const account = await kept("pushed-for").catch(() => undefined);
  const standing = (await self.registration.getNotifications({ tag: `missed ${room_id}` }))[0];
  if (!standing || !account || standing.data?.account !== account) return { account, counted: 0 };
  return { account, counted: Number(standing.data.missed) || 0, last: standing.data.last, standing };
}

/**
 * The ring `ring` goes on from an earlier one, whose caller was gone for a moment: the call
 * said to be missed then is not, as on the page (notify.ts, `ringsAgain`).
 */
async function ringsAgain(ring, say) {
  const { account, counted, last, standing } = await standingMissed(ring.room_id);
  if (!standing || last !== ring.goes_on_from) return;
  if (counted > 1) await sayMissed(ring.room_id, { missed: counted - 1, account }, standing.body, say, true);
  else standing.close();
}

function sayMissed(room_id, count, body, say, quiet) {
  const { missed } = count;
  return self.registration.showNotification(missed > 1 ? filled(say.missedCalls, { n: missed }) : say.missed, {
    body,
    tag: `missed ${room_id}`,
    icon: new URL("apple-touch-icon.png", self.registration.scope).href,
    silent: quiet,
    data: { room_id, ...count },
  });
}

async function pushed(event) {
  const came = Date.now();
  let told;
  try {
    told = event.data.json();
  } catch {
    return;
  }
  if (!told.event_id) {
    // All was read, elsewhere: what is shown is old news, and what is still being read too.
    if (told.unread === 0) {
      allReadAt = came;
      for (const shown of await self.registration.getNotifications()) shown.close();
    }
    return;
  }
  if (told.event_id.startsWith(TEST_MARK)) return tested(told);
  const windows = await self.clients.matchAll({ type: "window", includeUncontrolled: true });
  // Looked at: the page decides, and says it itself, through this worker, where it is about
  // another room than the one on screen (notify.ts, `announce`). Nothing is shown from here,
  // so that one notification comes, or none for the room the user is looking at.
  if (windows.some((window) => window.focused && window.visibilityState === "visible")) return;
  const found = await inTurn(() => readHere(told, came)).catch((e) => console.warn("smaltino: no lock on the stores:", e));
  if (found === "page") return pageSaysIt(told, came, windows);
  const say = await words();
  const showing = await shows();
  switch (found?.kind) {
    case "announce":
      return show(came, told.room_id, told.event_id, announced(found.announcement, say, showing));
    case "call": {
      const words = rung(found.ring, say, showing);
      if (words.missed) return showMissed(came, found.ring, words.body, say);
      if (found.ring.goes_on_from) await ringsAgain(found.ring, say);
      await show(came, told.room_id, told.event_id, words, "call");
      if (found.ring.rings) await watched(found.ring, came, say, showing);
      return;
    }
    case "nothing":
      // Nothing the user is to be told of.
      return;
    default:
      return show(came, told.room_id, told.event_id, wording(told, say, showing), told.kind);
  }
}

/**
 * A page holds the stores, and says it itself, with what was said, through this worker
 * (notify.ts): it may have already, or it will as soon as its sync brings the message, which
 * is mostly a moment after the push. Until then nothing is shown here, so that one
 * notification comes, not two in a row (the one from here, at once taken over by the page's).
 * A page that does not say it (asleep in the background) leaves it to this one after that
 * moment.
 */
async function pageSaysIt(told, came, windows) {
  const tag = told.room_id;
  const said = async () =>
    (await self.registration.getNotifications({ tag })).some((notification) => notification.data?.event_id === told.event_id);
  const until = Date.now() + (windows.length > 0 ? PAGE_SAYS_IT_WITHIN_MS : 0);
  for (;;) {
    if (await said()) return;
    if (Date.now() >= until) break;
    await new Promise((later) => setTimeout(later, 200));
  }
  return show(came, told.room_id, told.event_id, wording(told, await words(), await shows()), told.kind);
}

/**
 * How long after a push came what became of its ring is looked at, at most: a browser gives a
 * push some thirty seconds, as iOS gives its extension for notifications, which looks as long.
 */
const WATCH_RING_MS = 25000;
/** Less time left than this, and what became of a ring is not looked at. */
const WATCH_NEEDS_MS = 2000;

/**
 * The ring `ring`, shown, watched for as long as the push lets this worker run. Nothing
 * pushes the one who called giving up (their leave is no event a homeserver notifies of: the
 * core's ring_end.rs), so the ring's notification stood until it was swiped away, and nothing
 * said the call was missed. The core asks the homeserver every second what became of it, as
 * iOS's extension for notifications does, with the session's access token alone (no store,
 * so a page may hold the stores meanwhile), until the ring's own end or some 25 seconds after
 * the push:
 *
 * - Given up: "Missed call" in its place, now.
 * - Answered or declined on a device of the user's: it goes, quietly.
 * - Still on at its own end: a missed call, said then.
 * - Still on when the push's time is up (a ring that lasts longer): it stays, as before.
 *
 * A page of smaltino that took the stores meanwhile (opened from the notification, or
 * otherwise) has the ring as well, and says itself what became of it (notify.ts,
 * `announceMissed`): from here only the ring's notification goes then, so that one missed
 * call is not counted twice.
 */
async function watched(ring, came, say, showing) {
  const toItsEnd = ring.until <= came + WATCH_RING_MS;
  const end = Math.min(came + WATCH_RING_MS, ring.until);
  if (end - Date.now() < WATCH_NEEDS_MS) return;
  let over;
  try {
    // (The session as kept now: reading the push may have renewed it.)
    const userId = await kept("pushed-for");
    const session = userId && (await kept(`session ${userId}`));
    if (!session) return;
    const core = await loadCore();
    over = await core.ringEndFor(session, ring.room_id, ring.event_id, Math.max(0, end - Date.now()));
  } catch (e) {
    // The WebAssembly stopped (a panic): nothing more is asked of it while this worker lives.
    if (e instanceof WebAssembly.RuntimeError) broken = true;
    console.warn("smaltino: what became of a ring could not be looked at:", e);
    return;
  }
  if (over === "Unknown") {
    // Still on, as far as could be seen: missed once its own time is up, if that is now.
    const left = ring.until - Date.now();
    if (!toItsEnd || left > WATCH_NEEDS_MS) return;
    if (left > 0) await new Promise((later) => setTimeout(later, left));
  }
  // The ring's notification goes, unless something else said of the room took its place.
  for (const shown of await self.registration.getNotifications({ tag: ring.room_id })) {
    if (shown.data?.event_id === ring.event_id) shown.close();
  }
  if (over === "Answered" || over === "Declined" || (await pageHoldsStores())) return;
  // (Missed now: news even where everything was read elsewhere since the push came.)
  return showMissed(Date.now(), ring, rung({ ...ring, until: 0 }, say, showing).body, say);
}

/** Whether a page of smaltino holds the stores (its core runs), rather than nobody or this worker. */
async function pageHoldsStores() {
  if (readingHere) return false;
  if (!("locks" in navigator)) return (await windowsDecide()) === "page";
  const { held = [] } = await navigator.locks.query();
  return held.some((lock) => lock.name === STORES);
}

self.addEventListener("push", (event) => event.waitUntil(pushed(event)));

/** One push at a time is read here: each takes the stores, and the core reads one at a time. */
let turn = Promise.resolve();
function inTurn(work) {
  const done = turn.then(work, work);
  turn = done.catch(() => undefined);
  return done;
}

/**
 * What the core finds of the push `told`, read here while no page holds the stores: a `Woken`
 * of the core (`{ kind: "announce", announcement }`, `"call"` with `ring`, `"nothing"`,
 * `"unknown"`); "page" where a page holds the stores; undefined where it could not be asked.
 */
async function readHere(told, came) {
  if (!("locks" in navigator)) return windowsDecide();
  return navigator.locks.request(STORES, { ifAvailable: true }, async (held) => {
    if (!held) return "page";
    readingHere = true;
    try {
      return await read(told, came);
    } catch (e) {
      console.warn("smaltino: the message could not be read here:", e);
      return undefined;
    } finally {
      readingHere = false;
    }
  });
}

/** Whether this worker holds the stores, reading a push (`readHere`). */
let readingHere = false;

/** Without the browser's locks (none that pushes lacks them), any open page is taken to hold the stores. */
async function windowsDecide() {
  const windows = await self.clients.matchAll({ type: "window", includeUncontrolled: true });
  return windows.length > 0 ? "page" : undefined;
}

async function read(told, came) {
  const left = () => came + READ_WITHIN_MS - Date.now();
  if (left() < CORE_NEEDS_MS) return undefined;
  const userId = await kept("pushed-for");
  let session = userId && (await kept(`session ${userId}`));
  if (!session) return undefined;
  const core = await loadCore();
  for (;;) {
    let answer;
    try {
      answer = await core.announcementFor(session, told.room_id, told.event_id, Math.min(left(), CORE_WITHIN_MS));
    } catch (e) {
      // The WebAssembly stopped (a panic): nothing more is asked of it while this worker lives.
      if (e instanceof WebAssembly.RuntimeError) broken = true;
      throw e;
    }
    if (!answer.renewed) return answer.woken;
    // The session's tokens had run out, and were renewed: kept first, for the page to take up
    // too, and only then asked with.
    session = answer.renewed;
    await keep(`session ${userId}`, session);
    if (left() < CORE_NEEDS_MS) return undefined;
  }
}

/** The core, once loaded; whether it stopped. */
let loaded;
let broken = false;

function loadCore() {
  if (broken) return Promise.reject(new Error("the core stopped earlier"));
  if (typeof wasm_bindgen === "undefined" || !self.smaltinoCoreWasm) return Promise.reject(new Error("no core here"));
  loaded ??= wasm_bindgen({ module_or_path: new URL(`core/${self.smaltinoCoreWasm}`, self.location.href) }).then(
    () => wasm_bindgen,
    (e) => {
      // Tried again at the next push: the network may have been away.
      loaded = undefined;
      throw e;
    },
  );
  return loaded;
}

// What the page keeps for this worker (src/core/kept.ts): the sessions, and whom pushes are for.
// Not made here where the page has none (no account is kept in this browser).
async function keptDatabase() {
  if (indexedDB.databases && !(await indexedDB.databases()).some((database) => database.name === "smaltino-kept")) {
    throw new Error("no session is kept for this worker");
  }
  return new Promise((resolve, reject) => {
    const request = indexedDB.open("smaltino-kept", 1);
    request.onupgradeneeded = () => request.result.createObjectStore("kept");
    request.onsuccess = () => resolve(request.result);
    request.onerror = () => reject(request.error);
  });
}

async function kept(key) {
  const db = await keptDatabase();
  try {
    return await new Promise((resolve, reject) => {
      const request = db.transaction("kept").objectStore("kept").get(key);
      request.onsuccess = () => resolve(typeof request.result === "string" ? request.result : undefined);
      request.onerror = () => reject(request.error);
    });
  } finally {
    db.close();
  }
}

/** Writes `value` under `key`, and resolves once it is on disk. */
async function keep(key, value) {
  const db = await keptDatabase();
  try {
    await new Promise((resolve, reject) => {
      const transaction = db.transaction("kept", "readwrite", { durability: "strict" });
      transaction.objectStore("kept").put(value, key);
      transaction.oncomplete = () => resolve();
      transaction.onerror = transaction.onabort = () => reject(transaction.error);
    });
  } finally {
    db.close();
  }
}

async function opened(notification) {
  const roomId = notification.data?.room_id;
  const windows = await self.clients.matchAll({ type: "window", includeUncontrolled: true });
  const open = windows.find((window) => window.focused) ?? windows[0];
  if (open) {
    await open.focus();
    if (roomId) open.postMessage({ smaltino: "open", room_id: roomId });
    return;
  }
  const address = new URL(self.registration.scope);
  if (roomId) address.searchParams.set("room", roomId);
  await self.clients.openWindow(address.href);
}

self.addEventListener("notificationclick", (event) => {
  event.notification.close();
  event.waitUntil(opened(event.notification));
});
