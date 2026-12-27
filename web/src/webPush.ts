// Web Push: hearing of new messages while no tab of smaltino is open. The browser subscribes at
// its own push service (Google's, Mozilla's, Apple's) with the push gateway's key; the
// homeserver is told of a pusher with that subscription (setWebPusher); the gateway hands on,
// encrypted for this browser alone, the names of the room and of who wrote, and which event;
// the service worker (public/sw.js) reads that event with the core, with the session of the
// account it is noted for here (core/kept.ts), and says who wrote and what, in the words kept
// here; or the names alone, where it cannot. While a tab is open the page says it itself
// (notify.ts). Its notifications then go through the service worker too, so
// that a newer one about a room takes the place of the older, whoever showed it. The settings
// say whether push works (`checkWebPush`) and send a test notification the whole way round
// (`testWebPush`), as the apps on Android and iOS do.

import type { Client } from "./core";
import { keepNotificationShows, setPushedFor } from "./core/kept";
import { deviceName } from "./deviceName";
import { language, t } from "./i18n";
import { notificationShows } from "./notify";
import { mirrorSounds } from "./notificationSounds";

/** What homeservers know these pushers by: the gateway sends to browsers for it. */
export const WEB_APP_ID = "net.oele.smaltino.web";
/** Where the app lives, and so its service worker. */
const SCOPE = import.meta.env.BASE_URL;
/** Where the service worker finds its words (sw.js reads the same). */
const WORDS = "smaltino-words";

/**
 * The gateway's address for notifications, as homeservers are told it: of this build. A test
 * may name another, in a build for tests only (the development server, or the soak's build).
 */
function gateway(): string | undefined {
  const built = import.meta.env.VITE_SMALTINO_PUSH as string | undefined;
  if (built) return built;
  if (!import.meta.env.DEV && import.meta.env.VITE_SMALTINO_VERSION !== "test-built") return undefined;
  try {
    return localStorage.getItem("smaltino.test-push-gateway") ?? undefined;
  } catch {
    return undefined;
  }
}

/** Whether this build has a push gateway to be woken through. */
export function webPushBuilt(): boolean {
  return !!gateway();
}

/** Whether this browser has what Web Push takes: a service worker, a push service, notifications. */
export function browserPushes(): boolean {
  return "serviceWorker" in navigator && "PushManager" in window && "Notification" in window;
}

/** Whether this browser can be woken with Web Push by this build. */
export function webPushPossible(): boolean {
  return webPushBuilt() && browserPushes();
}

let active: ServiceWorkerRegistration | undefined;
const listeners = new Set<() => void>();

/** The service worker, while Web Push works for this page: notifications go through it. */
export function pushing(): ServiceWorkerRegistration | undefined {
  return active;
}

/**
 * The service worker of this site that runs, where there is one: the one Web Push works
 * through, or, in the first moments after a load, before Web Push has said again that it
 * works here, the one registered for it before. What the page shows goes through it then too,
 * so that the worker sees what the page said and does not say it again (public/sw.js).
 */
export async function showingWorker(): Promise<ServiceWorkerRegistration | undefined> {
  if (active) return active;
  if (!("serviceWorker" in navigator)) return undefined;
  try {
    const registration = await navigator.serviceWorker.getRegistration(SCOPE);
    return registration?.active ? registration : undefined;
  } catch {
    return undefined;
  }
}

/** Calls `listener` when Web Push starts or stops working here; the result stops that. */
export function onPushing(listener: () => void): () => void {
  listeners.add(listener);
  return () => listeners.delete(listener);
}

function setActive(now: ServiceWorkerRegistration | undefined) {
  active = now;
  for (const listener of listeners) listener();
}

/** Bytes in base64url, without padding, as push subscriptions and the gateway say keys. */
function encoded(buffer: ArrayBuffer | null): string {
  if (!buffer) return "";
  let text = "";
  for (const byte of new Uint8Array(buffer)) text += String.fromCharCode(byte);
  return btoa(text).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
}

function decoded(text: string): Uint8Array<ArrayBuffer> {
  const plain = atob(text.replace(/-/g, "+").replace(/_/g, "/"));
  const bytes = new Uint8Array(plain.length);
  for (let i = 0; i < plain.length; i++) bytes[i] = plain.charCodeAt(i);
  return bytes;
}

/** Keeps the words the service worker says things with, in the user's language, where it reads them. */
async function keepWords(): Promise<void> {
  const words = {
    message: t("New message"),
    someone: t("Someone"),
    in: t("{who} in {room}"),
    invited: t("{who} invited you"),
    toRoom: t("to {room}"),
    toTalk: t("to talk"),
    calling: t("{name} is calling"),
    callingIn: t("{name} is calling, in {room}"),
    started: t("{name} started a call"),
    startedIn: t("{name} started a call in {room}"),
    missed: t("Missed call"),
    missedCalls: t("{n} missed calls"),
    nameIn: t("{name} in {room}"),
    incoming: t("Incoming call"),
    incomingVoice: t("Incoming voice call"),
    incomingVideo: t("Incoming video call"),
    // What a message is, in one line, where the core words it (format.ts, `oneLine`).
    lines: {
      "Voice message": t("Voice message"),
      "Message deleted": t("Message deleted"),
      "Waiting for this message": t("Waiting for this message"),
      "Room updated": t("Room updated"),
      Call: t("Call"),
      "Verification request": t("Verification request"),
      "Unsupported message": t("Unsupported message"),
      Sticker: t("Sticker"),
      Poll: t("Poll"),
      "New message": t("New message"),
      "Message with a spoiler": t("Message with a spoiler"),
      "[Live location]": `[${t("Live location")}]`,
    },
    kinds: { image: t("picture"), video: t("video"), audio: t("sound"), file: t("file") },
    poll: t("Poll: {question}"),
    location: t("Location"),
    test: t("Test notification"),
    testCame: t("Push works: this came through this browser's push service."),
  };
  const cache = await caches.open(WORDS);
  await cache.put(
    new URL(WORDS, new URL(SCOPE, location.href)).href,
    new Response(JSON.stringify(words), { headers: { "content-type": "application/json" } }),
  );
}

/**
 * Starting, stopping and leaving, one after the other: each finishes before the next looks at
 * the subscription and the homeserver. A start takes a few seconds (the worker, the gateway's
 * key, the homeserver); notifications switched off meanwhile used to have their pusher taken
 * away, and then put back by the start that was still under way.
 */
let queued: Promise<unknown> = Promise.resolve();
function inTurn<T>(work: () => Promise<T>): Promise<T> {
  const done = queued.then(work, work);
  queued = done.catch(() => undefined);
  return done;
}

/** Where a start of Web Push stopped: at the gateway (its key), or at the browser (its subscription). */
class Stopped extends Error {
  constructor(
    readonly at: "gateway" | "browser",
    readonly why: string,
  ) {
    super(at === "gateway" ? `the push gateway gave no key: ${why}` : `the browser gave no subscription: ${why}`);
  }
}

/** What went wrong, in a few words. */
function said(e: unknown): string {
  return e instanceof Error ? e.message : String(e);
}

/**
 * Has the homeserver wake this browser for `client`'s account: subscribes at the browser's
 * push service, unless it is subscribed with the gateway's key already, and tells the
 * homeserver, unless it knows. Asked at every start while notifications are on: a
 * subscription the browser or the homeserver gave up is made anew.
 */
export function startWebPush(client: Client): Promise<void> {
  return inTurn(async () => void (await start(client)));
}

/** Starts Web Push (see `startWebPush`); the subscription it works through, unless it may not start. */
async function start(client: Client): Promise<PushSubscription | undefined> {
  const address = gateway();
  if (!address || !webPushPossible() || Notification.permission !== "granted") return undefined;
  let registration: ServiceWorkerRegistration;
  try {
    await navigator.serviceWorker.register(`${SCOPE}sw.js`, { scope: SCOPE });
    registration = await navigator.serviceWorker.ready;
  } catch (e) {
    // (A private window of Firefox has no service workers.)
    throw new Stopped("browser", said(e));
  }
  await keepWords();
  let answer: Response;
  try {
    answer = await fetch(new URL("/_smaltino/push/vapid", address));
  } catch (e) {
    throw new Stopped("gateway", said(e));
  }
  if (!answer.ok) throw new Stopped("gateway", `HTTP ${answer.status}`);
  const key = ((await answer.json()) as { key: string }).key;
  let subscription = await registration.pushManager.getSubscription();
  if (subscription && encoded(subscription.options.applicationServerKey) !== key) {
    // Made with a key the gateway no longer has: nothing reaches it any more.
    await client.removePusher(WEB_APP_ID, encoded(subscription.getKey("p256dh"))).catch(() => undefined);
    await subscription.unsubscribe();
    subscription = null;
  }
  try {
    subscription ??= await registration.pushManager.subscribe({ userVisibleOnly: true, applicationServerKey: decoded(key) });
  } catch (e) {
    // (Brave, unless its settings let it use Google's push service; a private window.)
    throw new Stopped("browser", said(e));
  }
  const p256dh = encoded(subscription.getKey("p256dh"));
  if (!(await client.hasPusher(WEB_APP_ID, p256dh))) {
    await client.setWebPusher(address, WEB_APP_ID, subscription.endpoint, p256dh, encoded(subscription.getKey("auth")), deviceName(), language);
  }
  // Whose session the service worker reads a message with, while no page is open; and how
  // much its notifications show (chosen in the settings before Web Push started, or since
  // a sign-out took what was kept for the worker away).
  await setPushedFor(client.userId);
  await keepNotificationShows(notificationShows());
  await mirrorSounds().catch((e: unknown) => console.warn("could not keep notification sounds:", e));
  setActive(registration);
  return subscription;
}

/**
 * What a look at push in the settings finds, with notifications on. As on Android and iOS
 * (`Push.Check`, `PushCheck`), with the browser's push service where Google's or Apple's is.
 */
export type PushCheck =
  /** The homeserver would wake this browser through the gateway and the browser's push service. */
  | { found: "works" }
  /** The homeserver does not list this browser's pusher, so it would not wake it. */
  | { found: "not-known" }
  /** The homeserver could not be asked. */
  | { found: "unknown" }
  /** The gateway gave no key to subscribe with: it could not be reached, or has no Web Push. */
  | { found: "no-gateway"; why: string }
  /** The browser gave no subscription at its push service (or has no service workers here). */
  | { found: "no-subscription"; why: string };

/**
 * Whether `client`'s homeserver would wake this browser. Starts Web Push first, as a load of
 * the page does: a subscription the browser gave up, or a pusher the homeserver forgot, is
 * made anew there and then (as Android tells the homeserver of a token it does not know).
 * Asked of the homeserver each time, not taken from what this page did.
 */
export function checkWebPush(client: Client): Promise<PushCheck> {
  return inTurn(async (): Promise<PushCheck> => {
    let subscription: PushSubscription | undefined;
    try {
      subscription = await start(client);
    } catch (e) {
      if (e instanceof Stopped) return e.at === "gateway" ? { found: "no-gateway", why: e.why } : { found: "no-subscription", why: e.why };
      // The homeserver did not take the pusher: asked below whether it has one anyway.
      subscription = (await (await navigator.serviceWorker.getRegistration(SCOPE))?.pushManager.getSubscription()) ?? undefined;
    }
    if (!subscription) return { found: "not-known" };
    try {
      return (await client.hasPusher(WEB_APP_ID, encoded(subscription.getKey("p256dh")))) ? { found: "works" } : { found: "not-known" };
    } catch {
      return { found: "unknown" };
    }
  });
}

/** What marks a test notification: no homeserver sends an event ID like it (as on Android and iOS). */
export const PUSH_TEST_MARK = "$smaltino-push-test-";
/** How long a test notification is waited for. */
const PUSH_TEST_WAIT_MS = 30_000;

/** How a test notification went. As on Android and iOS (`Push.Test`, `PushTest`). */
export type PushTest =
  /** It came back through the browser's push service and the service worker, after so many milliseconds. */
  | { came: "arrived"; ms: number }
  /** The gateway refused this browser's subscription: its push service no longer knows it. */
  | { came: "refused" }
  /** The gateway could not be reached, or answered with an error. */
  | { came: "unreachable"; why: string }
  /** The gateway took it, and nothing came within half a minute. */
  | { came: "never" }
  /** There is no subscription to send it to. */
  | { came: "no-subscription" };

/**
 * Sends this browser a notification the way the homeserver does: to the gateway, which hands
 * it, encrypted for this browser, to the browser's push service, which brings it to the
 * service worker. That shows it, as Android shows its test, and tells the page it came. It
 * tests all of the way but the homeserver's own step, which `checkWebPush` covers by asking
 * whether it lists the pusher. A subscription the gateway finds gone is made anew.
 */
export async function testWebPush(client: Client): Promise<PushTest> {
  const address = gateway();
  const registration = "serviceWorker" in navigator ? await navigator.serviceWorker.getRegistration(SCOPE) : undefined;
  const subscription = await registration?.pushManager.getSubscription();
  if (!address || !subscription) return { came: "no-subscription" };
  const event = PUSH_TEST_MARK + crypto.randomUUID();
  const p256dh = encoded(subscription.getKey("p256dh"));
  const notification = {
    event_id: event,
    prio: "high",
    counts: { unread: 0 },
    devices: [{ app_id: WEB_APP_ID, pushkey: p256dh, data: { endpoint: subscription.endpoint, auth: encoded(subscription.getKey("auth")) } }],
  };
  // Listened for before it is sent: it can come back before the gateway has answered.
  let heard: (event: MessageEvent) => void = () => undefined;
  let timer: ReturnType<typeof setTimeout> | undefined;
  const came = new Promise<number | undefined>((done) => {
    timer = setTimeout(() => done(undefined), PUSH_TEST_WAIT_MS);
    heard = (message: MessageEvent) => {
      const told = message.data as { smaltino?: string; event_id?: string } | null;
      if (told?.smaltino !== "push-test" || told.event_id !== event) return;
      clearTimeout(timer);
      done(performance.now());
    };
    navigator.serviceWorker.addEventListener("message", heard);
  });
  const started = performance.now();
  try {
    let answer: Response;
    try {
      answer = await fetch(address, {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ notification }),
        signal: AbortSignal.timeout(15_000),
      });
    } catch (e) {
      return { came: "unreachable", why: said(e) };
    }
    if (!answer.ok) return { came: "unreachable", why: `HTTP ${answer.status}` };
    const rejected = ((await answer.json().catch(() => ({}))) as { rejected?: string[] }).rejected ?? [];
    if (rejected.includes(p256dh)) {
      await renew(client);
      return { came: "refused" };
    }
    const at = await came;
    return at === undefined ? { came: "never" } : { came: "arrived", ms: at - started };
  } finally {
    clearTimeout(timer);
    navigator.serviceWorker.removeEventListener("message", heard);
  }
}

/** A new subscription and pusher in place of the ones the gateway found gone. */
function renew(client: Client): Promise<void> {
  return inTurn(async () => {
    await stop(client);
    await start(client);
  }).catch((e: unknown) => console.warn("Web Push:", e));
}

/** Stops the homeserver waking this browser, and gives the subscription up. */
export function stopWebPush(client: Client): Promise<void> {
  return inTurn(() => stop(client));
}

async function stop(client: Client): Promise<void> {
  setActive(undefined);
  await setPushedFor(undefined);
  if (!("serviceWorker" in navigator)) return;
  const registration = await navigator.serviceWorker.getRegistration(SCOPE);
  const subscription = await registration?.pushManager.getSubscription();
  if (!subscription) return;
  await client.removePusher(WEB_APP_ID, encoded(subscription.getKey("p256dh"))).catch(() => undefined);
  await subscription.unsubscribe();
}

/**
 * Stops the homeserver waking this browser for `client`'s account, but keeps the
 * subscription, for the account to be shown next: only the account on screen notifies.
 */
export function leaveWebPush(client: Client): Promise<void> {
  return inTurn(() => leave(client));
}

async function leave(client: Client): Promise<void> {
  setActive(undefined);
  await setPushedFor(undefined);
  if (!("serviceWorker" in navigator)) return;
  const registration = await navigator.serviceWorker.getRegistration(SCOPE);
  const subscription = await registration?.pushManager.getSubscription();
  if (subscription) await client.removePusher(WEB_APP_ID, encoded(subscription.getKey("p256dh")));
}

/** Calls `open` with the room of a notification clicked while this page is open; the result stops that. */
export function onNotificationOpen(open: (roomId: string) => void): () => void {
  if (!("serviceWorker" in navigator)) return () => undefined;
  const heard = (event: MessageEvent) => {
    const said = event.data as { smaltino?: string; room_id?: string } | null;
    if (said?.smaltino === "open" && said.room_id) open(said.room_id);
  };
  navigator.serviceWorker.addEventListener("message", heard);
  return () => navigator.serviceWorker.removeEventListener("message", heard);
}

/** The room of a notification whose click opened this page, taken out of its address at once. */
export const roomAsked: string | undefined = (() => {
  const address = new URL(location.href);
  const room = address.searchParams.get("room");
  if (!room) return undefined;
  address.searchParams.delete("room");
  history.replaceState(history.state, "", address);
  return room;
})();
