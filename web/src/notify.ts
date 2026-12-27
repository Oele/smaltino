// Desktop notifications: whether the user wants them, and showing one.
//
// What deserves a notification is the core's decision (the user's own notification settings
// on the server, applied to what arrives). The page decides whether it would be noise: while
// the user is looking at it, what comes in the room on screen is not announced, as in
// Element X; what comes for any other room is.

import { t } from "./i18n";
import type { Announcement, Client, Ring, RoomList, RoomSummary } from "./core";
import { keepNotificationShows } from "./core/kept";
import { localpart, oneLine } from "./format";
import { mediaUrl } from "./media";
import { showingWorker } from "./webPush";
import { silent as muted } from "./notificationSounds";

/** Remembers, in this browser, that the user turned notifications on. */
const KEY = "smaltino.notify";
/** Remembers that the user answered the question above the list, either way, or chose in the settings. */
const DECIDED_KEY = "smaltino.notify-decided";

/** Whether the user has said, once, whether they want notifications: then they are not asked again. */
export function notifyDecided(): boolean {
  try {
    return localStorage.getItem(DECIDED_KEY) !== null || localStorage.getItem(KEY) !== null;
  } catch {
    return true;
  }
}

/** Remembers that the user said no for now, above the list. */
export function notifyNotNow(): void {
  try {
    localStorage.setItem(DECIDED_KEY, "1");
  } catch {
    // Asked again next time, then.
  }
}

/**
 * `off` until the user turns them on; `blocked` when the browser refuses for this site,
 * which only the browser's own site settings can change; `unsupported` when it has none.
 */
export type NotifyState = "unsupported" | "blocked" | "off" | "on";

export function notifyState(): NotifyState {
  if (!("Notification" in window)) return "unsupported";
  if (Notification.permission === "denied") return "blocked";
  return Notification.permission === "granted" && localStorage.getItem(KEY) === "on" ? "on" : "off";
}

/** Whether the user turned notifications on here, whatever the browser says of them since. */
export function notificationsWanted(): boolean {
  try {
    return localStorage.getItem(KEY) === "on";
  } catch {
    return false;
  }
}

const changes = new Set<() => void>();

/** Calls `listener` when the user turns notifications on or off; the result stops that. */
export function onNotifyChange(listener: () => void): () => void {
  changes.add(listener);
  return () => changes.delete(listener);
}

function changed(): NotifyState {
  for (const listener of changes) listener();
  return notifyState();
}

/** Turns notifications on. The browser may ask the user, which it only does after a click. */
export async function turnOnNotifications(): Promise<NotifyState> {
  if (!("Notification" in window)) return "unsupported";
  notifyNotNow();
  const permission = Notification.permission === "default" ? await Notification.requestPermission() : Notification.permission;
  if (permission === "granted") localStorage.setItem(KEY, "on");
  return changed();
}

export function turnOffNotifications(): NotifyState {
  notifyNotNow();
  localStorage.removeItem(KEY);
  return changed();
}

/**
 * What a notification shows, as Signal and WhatsApp let one choose: who wrote, where and what
 * (`all`, as it comes); who and where, without the words (`names`); or only that something
 * came, "New message" or "Incoming call" (`nothing`). Chosen for this browser, which is where
 * the notifications are seen, as on Android and iOS for their device; every notification
 * follows it, the service worker's too (public/sw.js reads it where core/kept.ts keeps it).
 */
export type NotificationShows = "all" | "names" | "nothing";

/** Remembers, in this browser, what a notification shows. */
const SHOWS_KEY = "smaltino.notification-shows";

/** What a notification shows here, as chosen in the settings. */
export function notificationShows(): NotificationShows {
  try {
    const kept = localStorage.getItem(SHOWS_KEY);
    return kept === "names" || kept === "nothing" ? kept : "all";
  } catch {
    return "all";
  }
}

/** Chooses what a notification shows here, also where the service worker reads it. */
export function chooseNotificationShows(shows: NotificationShows): Promise<void> {
  try {
    if (shows === "all") localStorage.removeItem(SHOWS_KEY);
    else localStorage.setItem(SHOWS_KEY, shows);
  } catch {
    // As it was, then.
  }
  return keepNotificationShows(notificationShows());
}

/** Whether the user is looking at this page right now. */
export function attending(): boolean {
  return document.visibilityState === "visible" && document.hasFocus();
}

/** Calls `onChange` when the user comes to this page or leaves it; the result stops that. */
export function onAttention(onChange: () => void): () => void {
  window.addEventListener("focus", onChange);
  window.addEventListener("blur", onChange);
  document.addEventListener("visibilitychange", onChange);
  return () => {
    window.removeEventListener("focus", onChange);
    window.removeEventListener("blur", onChange);
    document.removeEventListener("visibilitychange", onChange);
  };
}

/**
 * Shows a notification. While Web Push works here, or its service worker runs, it goes through
 * that worker, as the worker's own do, so that one about a room takes the place of the other
 * and the worker sees what was said (it then says nothing more of it); a click on it then
 * comes back through the worker (webPush.ts, `onNotificationOpen`). Otherwise the page shows
 * it, and `onOpen` is called on a click.
 */
async function show(
  title: string,
  options: NotificationOptions & { tag: string },
  data: { room_id: string; event_id?: string } & Partial<MissedCount>,
  onOpen: () => void,
): Promise<Notification | undefined> {
  const worker = await showingWorker();
  if (muted(data.missed ? "call" : "message")) options.silent = true;
  if (worker) {
    await worker.showNotification(title, { ...options, data });
    return undefined;
  }
  const shown = new Notification(title, options);
  shown.onclick = () => {
    window.focus();
    onOpen();
    shown.close();
  };
  return shown;
}

/**
 * The words of a notification: who and where on top, what below; as much of that as `shows`
 * lets it say. An invitation says who invited, and where to, also with names only: nobody
 * wrote anything in it.
 */
export function wording(announcement: Announcement, shows: NotificationShows = notificationShows()): { title: string; body: string } {
  if (shows === "nothing") return { title: t("New message"), body: "" };
  const who = announcement.sender.display_name ?? localpart(announcement.sender.user_id);
  const room = announcement.room_name;
  if (announcement.is_invitation) {
    return { title: t("{who} invited you", { who }), body: announcement.is_direct || !room ? t("to talk") : t("to {room}", { room }) };
  }
  // A conversation between two is named after the other person.
  const title = announcement.is_direct || !room || room === who ? who : t("{who} in {room}", { who, room });
  return { title, body: shows === "names" ? t("New message") : oneLine(announcement.text) };
}

/** smaltino's own picture, for a notification without one of who or where, or that is to show neither. */
const APP_ICON = `${import.meta.env.BASE_URL}apple-touch-icon.png`;

/**
 * Shows a desktop notification for something the core announces, unless the user has not
 * asked for them, or is looking at the page with its room open (`onScreen`): what comes
 * there they see as it comes. A click on it brings the page forward and calls `onOpen`. A
 * newer notification about the same room takes the place of the older one.
 */
export async function announce(client: Client, announcement: Announcement, onScreen: string | undefined, onOpen: () => void): Promise<void> {
  if (notifyState() !== "on" || (attending() && announcement.room_id === onScreen)) return;
  const shows = notificationShows();
  // The room's picture, or who wrote's; smaltino's own where there is neither, as a notification
  // from the service worker has it (public/sw.js), and where it is to say nothing of who.
  const picture = shows === "nothing" ? undefined : (announcement.room_avatar ?? announcement.sender.avatar_url);
  const icon =
    (picture ? await mediaUrl(client, `avatar 96 ${picture}`, () => client.avatar(picture, 96)).catch(() => undefined) : undefined) ?? APP_ICON;
  const { title, body } = wording(announcement, shows);
  const tag = announcement.room_id;
  const shown = await show(title, { body, icon, tag }, { room_id: tag, event_id: announcement.event_id ?? undefined }, onOpen);
  if (!shown) return;
  announcedHere.set(tag, shown);
  shown.onclose = () => {
    if (announcedHere.get(tag) === shown) announcedHere.delete(tag);
  };
}

/**
 * The notifications of rooms this page showed itself (where no service worker shows them),
 * for as long as they stand, by room. One shown through the service worker it finds there.
 */
const announcedHere = new Map<string, Notification>();

/**
 * A room is open and looked at: what was announced of it is seen there, and its notification
 * goes, as on Android and iOS. (Its missed calls go with `takeMissed`.)
 */
export async function seen(roomId: string): Promise<void> {
  announcedHere.get(roomId)?.close();
  announcedHere.delete(roomId);
  const worker = await showingWorker();
  for (const shown of (await worker?.getNotifications({ tag: roomId }).catch(() => [])) ?? []) shown.close();
}

/** Whether something waits in a room for the user: something unread, or an invitation for its answer. */
const waits = (room: RoomSummary) =>
  room.membership === "invited" || room.unread_messages > 0 || room.unread_notifications > 0 || room.unread_mentions > 0;

/**
 * Follows the room list, as Android does: where something waited and nothing does any more,
 * it was read or answered, here or on another device, and what was announced of it goes, its
 * missed calls too. A room gone from the whole list was declined, withdrawn or left.
 *
 * Read in the conversation the user looks at here (`open`), as it came, the calls missed there
 * stand: they are only then being said, and go when the room is opened again or a call there
 * answered.
 */
export function takenElsewhere(open: () => string | undefined): (list: RoomList) => void {
  let waiting = new Set<string>();
  return ({ rooms, has_more }) => {
    const there = new Map(rooms.map((room) => [room.id, room]));
    const now = new Set(rooms.filter(waits).map((room) => room.id));
    for (const id of waiting) {
      if (now.has(id)) continue;
      if (!there.has(id) && has_more) {
        now.add(id);
        continue;
      }
      void seen(id);
      if (id !== open() || !attending()) void takeMissed(id);
    }
    waiting = now;
  };
}

/** How many calls a notification of missed calls counts, and for which account. */
interface MissedCount {
  missed: number;
  account: string;
  /** The ring counted last: its event's ID. */
  last?: string;
}

/**
 * The notifications of missed calls this page showed itself (where no service worker shows
 * them), by tag, for as long as they stand: what they count is kept with them. One shown
 * through the service worker keeps it in its `data`.
 */
const missedHere = new Map<string, MissedCount & { shown: Notification }>();

/** What is done about missed calls, one thing after the other: each counts on from the one before. */
let missing: Promise<unknown> = Promise.resolve();
function inTurn(work: () => Promise<void>): Promise<void> {
  const done = missing.then(work, work);
  missing = done.catch(() => undefined);
  return done;
}

/**
 * Says that a call the user was rung for was missed: while notifications are on, whether
 * the page is looked at or not (it rang there, unanswered). A click leads to the room.
 * One notification for a room, as on Android and iOS: another call missed there while it
 * stands takes its place, saying how many were missed since it came, and who called last.
 * It goes when the user answers for them (`takeMissed`); closed by the user, the count
 * starts again from nothing, as it does once it went.
 */
/**
 * The rings that were on lately (their events' IDs), as the core said (Ringing.tsx): a call
 * missed that never rang here is said quietly. The core says a ring missed without ringing
 * where the one who called had left before it was heard, as when the page opens after they
 * hung up: an iPhone rang again then, with its sound, before it said the call was missed
 * (3 December 2026).
 */
const wereOn: string[] = [];

/** The rings that are on now, as the core says. */
export function heardRings(rings: Ring[]): void {
  for (const ring of rings) {
    if (!wereOn.includes(ring.event_id)) wereOn.push(ring.event_id);
  }
  wereOn.splice(0, Math.max(0, wereOn.length - 32));
}

export function announceMissed(client: Client, ring: Ring, onOpen: () => void): Promise<void> {
  return inTurn(() => sayMissed(client, ring, onOpen));
}

/** What the notification of missed calls in the room of `ring` counts for this account, where one stands. */
async function standingMissed(client: Client, ring: Ring): Promise<Partial<MissedCount> | undefined> {
  const tag = `missed ${ring.room_id}`;
  const worker = await showingWorker();
  // Kept with it, so that one the user closed counts no more.
  const standing = worker
    ? ((await worker.getNotifications({ tag }).catch(() => []))[0]?.data as Partial<MissedCount> | undefined)
    : missedHere.get(tag);
  return standing?.account === client.userId ? standing : undefined;
}

async function sayMissed(client: Client, ring: Ring, onOpen: () => void): Promise<void> {
  if (notifyState() !== "on") return;
  const standing = await standingMissed(client, ring);
  const counted = Number(standing?.missed) || 0;
  // One that went on from the ring counted last is the same call.
  const same = ring.goes_on_from !== null && standing?.last === ring.goes_on_from;
  // Quietly where it never rang here.
  await showMissed(client, ring, same ? counted : counted + 1, ring.event_id, !wereOn.includes(ring.event_id), onOpen);
}

/**
 * A ring is on (`ring`) that goes on from an earlier one, whose caller was gone for a moment
 * (`Ring.goes_on_from`): the call said to be missed then is not, and goes from the
 * notification of missed calls; what else that counted stays.
 */
export function ringsAgain(client: Client, ring: Ring, onOpen: () => void): Promise<void> {
  return inTurn(async () => {
    const standing = await standingMissed(client, ring);
    if (!standing || standing.last !== ring.goes_on_from) return;
    const others = (Number(standing.missed) || 0) - 1;
    if (others > 0) await showMissed(client, ring, others, undefined, true, onOpen);
    else await closeMissed(ring.room_id);
  });
}

/** Has the notification of missed calls in the room of `ring` say that `missed` were, `last` the last of them. */
async function showMissed(client: Client, ring: Ring, missed: number, last: string | undefined, silent: boolean, onOpen: () => void): Promise<void> {
  const shows = notificationShows();
  const picture = shows === "nothing" ? undefined : (ring.room_avatar ?? ring.caller.avatar_url);
  const icon = picture
    ? await mediaUrl(client, `avatar 96 ${picture}`, () => client.avatar(picture, 96)).catch(() => undefined)
    : undefined;
  const body = missedCallBody(ring, shows);
  const tag = `missed ${ring.room_id}`;
  const count = { missed, account: client.userId, last };
  const title = missed > 1 ? t("{n} missed calls", { n: missed }) : t("Missed call");
  const shown = await show(title, { body, icon, tag, silent }, { room_id: ring.room_id, ...count }, onOpen);
  if (!shown) {
    missedHere.delete(tag);
    return;
  }
  missedHere.set(tag, { ...count, shown });
  shown.onclose = () => {
    if (missedHere.get(tag)?.shown === shown) missedHere.delete(tag);
  };
}

/**
 * Who called, and where if that is not said by who, under "Missed call"; nothing where a
 * notification is to say nothing of who.
 */
function missedCallBody(ring: Ring, shows: NotificationShows): string {
  if (shows === "nothing") return "";
  const name = ring.caller.display_name ?? localpart(ring.caller.user_id);
  return !ring.room_name || ring.room_name === name ? name : t("{name} in {room}", { name, room: ring.room_name });
}

/**
 * The user answered for the calls missed in a room: they opened it, or answered or joined a
 * call there. Their notification goes, and a call missed there later counts from one.
 */
export function takeMissed(roomId: string): Promise<void> {
  return inTurn(() => closeMissed(roomId));
}

async function closeMissed(roomId: string): Promise<void> {
  const tag = `missed ${roomId}`;
  missedHere.get(tag)?.shown.close();
  missedHere.delete(tag);
  const worker = await showingWorker();
  for (const shown of (await worker?.getNotifications({ tag }).catch(() => [])) ?? []) shown.close();
}
