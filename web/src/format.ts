// Turning view models into words. The core hands over structure; language lives here.

import { locale, t } from "./i18n";
import type { CallStanding, EventBody, Person } from "./core";
import { playTime } from "./media";

// Dates and times in the language the app speaks (i18n.ts says in which kind of it).
const LOCALE = locale;
const time = new Intl.DateTimeFormat(LOCALE, { hour: "2-digit", minute: "2-digit" });
const weekday = new Intl.DateTimeFormat(LOCALE, { weekday: "short" });
const shortDate = new Intl.DateTimeFormat(LOCALE, { day: "numeric", month: "short" });
const monthAndYear = new Intl.DateTimeFormat(LOCALE, { month: "long", year: "numeric" });
const longDate = new Intl.DateTimeFormat(LOCALE, { weekday: "long", day: "numeric", month: "long" });
const fullDate = new Intl.DateTimeFormat(LOCALE, { day: "numeric", month: "long", year: "numeric" });
const dateAndTime = new Intl.DateTimeFormat(LOCALE, { dateStyle: "full", timeStyle: "medium" });
const mediumDate = new Intl.DateTimeFormat(LOCALE, { dateStyle: "medium" });
const dayAndClock = new Intl.DateTimeFormat(LOCALE, { dateStyle: "medium", timeStyle: "short" });
const shortDateAndTime = new Intl.DateTimeFormat(LOCALE, { day: "numeric", month: "short", hour: "2-digit", minute: "2-digit" });

const DAY = 24 * 60 * 60 * 1000;

const LATEST = Date.UTC(9999, 11, 30);

/**
 * When something happened, as a date. An event's time is what its sender's server says it is,
 * any whole number, and beyond the year 275760 there is no date: to write one threw, which took
 * the page down. No later than the last days of the year 9999, therefore.
 */
export function dateOf(timestamp: number): Date {
  return new Date(Math.min(timestamp, LATEST));
}

/** The same for a machine to read (`<time dateTime>`). */
export function machineTime(timestamp: number): string {
  return dateOf(timestamp).toISOString();
}

export function clockTime(timestamp: number): string {
  return time.format(dateOf(timestamp));
}

/** The month something was sent in, as the clock of this device has it ("January 2024"). */
export function monthOf(timestamp: number): string {
  return monthAndYear.format(dateOf(timestamp));
}

/** The day something happened, with its year, as the user's language writes it shortly ("3 Mar 2024"). */
export function dayOf(timestamp: number): string {
  return mediumDate.format(dateOf(timestamp));
}

/** The day and the time something happened, shortly ("1 Dec 2026, 19:52"): a forward's original. */
export function dayAndTime(timestamp: number): string {
  return dayAndClock.format(dateOf(timestamp));
}

/** All of when something happened, to the second: for when the pointer rests on its time. */
export function fullTime(timestamp: number): string {
  return dateAndTime.format(dateOf(timestamp));
}

/** Compact "when" for the room list: a time today, a weekday this week, else a date. */
export function recency(timestamp: number, now = Date.now()): string {
  const then = dateOf(timestamp);
  if (then.toDateString() === new Date(now).toDateString()) return time.format(then);
  if (now - timestamp < 6 * DAY) return weekday.format(then);
  return shortDate.format(then);
}

// A local day can last 23 or 25 hours when the clocks change.
function yesterday(now: number): string {
  const date = new Date(now);
  date.setDate(date.getDate() - 1);
  return date.toDateString();
}

export function dayLabel(timestamp: number, now = Date.now()): string {
  const then = dateOf(timestamp);
  if (then.toDateString() === new Date(now).toDateString()) return t("Today");
  if (then.toDateString() === yesterday(now)) return t("Yesterday");
  return then.getFullYear() === new Date(now).getFullYear() ? longDate.format(then) : fullDate.format(then);
}

/**
 * When someone read a message, shortly, at the end of their row in "Read by": the time alone
 * today ("04:32"), as Element X has it; "Yesterday, 04:32" as the line between two days and a
 * search's finding say yesterday; an earlier day by its date ("30 Nov, 04:32"), with its year
 * where that is another year's. As on Android and iOS.
 */
export function readAt(timestamp: number, now = Date.now()): string {
  const then = dateOf(timestamp);
  if (then.toDateString() === new Date(now).toDateString()) return time.format(then);
  if (then.toDateString() === yesterday(now)) return `${t("Yesterday")}, ${time.format(then)}`;
  return then.getFullYear() === new Date(now).getFullYear() ? shortDateAndTime.format(then) : dayAndClock.format(then);
}

/** The Matrix ID without its server part, for when there is no display name. */
export function localpart(userId: string): string {
  return userId.replace(/^@/, "").replace(/:.*$/, "");
}

/**
 * Who sent a message, as the conversation names them: their name, with their Matrix ID
 * beside it where someone else in the room goes by the same name (the SDK says so), so that
 * nobody passes for someone else by taking their name.
 */
export function senderShown(item: { sender: string; sender_name: string | null; sender_name_ambiguous: boolean }): string {
  if (item.sender_name === null) return localpart(item.sender);
  return item.sender_name_ambiguous ? `${item.sender_name} (${item.sender})` : item.sender_name;
}

export function initial(name: string): string {
  const first = [...name.replace(/^[@#!]/, "")][0];
  return first ? first.toUpperCase() : "?";
}

/**
 * What `table` holds under `key`, of its own: never what every object in JavaScript has
 * ("valueOf", "constructor", "__proto__"). The keys come from what others send (a message's
 * words, a kind of state), and such a message, looked up as it is, took the page down.
 */
function held<T>(table: Record<string, T>, key: string): T | undefined {
  return Object.hasOwn(table, key) ? table[key] : undefined;
}

/** Each change of someone's standing in a room, as a sentence about them. */
const MEMBERSHIP: Record<string, (who: string) => string> = {
  joined: (who) => t("{who} joined", { who }),
  left: (who) => t("{who} left", { who }),
  invited: (who) => t("{who} was invited", { who }),
  banned: (who) => t("{who} was banned", { who }),
  unbanned: (who) => t("{who} was unbanned", { who }),
  kicked: (who) => t("{who} was removed", { who }),
  kicked_and_banned: (who) => t("{who} was removed and banned", { who }),
  invitation_accepted: (who) => t("{who} joined", { who }),
  invitation_rejected: (who) => t("{who} declined the invitation", { who }),
  invitation_revoked: (who) => t("{who} had the invitation withdrawn", { who }),
  knocked: (who) => t("{who} asked to join", { who }),
  knock_accepted: (who) => t("{who} was let in", { who }),
  knock_retracted: (who) => t("{who} no longer asks to join", { who }),
  knock_denied: (who) => t("{who} was refused", { who }),
};

/** The changes someone makes to another's standing, as a sentence that names who made it. */
const DONE_TO: Record<string, (actor: string, who: string) => string> = {
  invited: (actor, who) => t("{actor} invited {who}", { actor, who }),
  banned: (actor, who) => t("{actor} banned {who}", { actor, who }),
  unbanned: (actor, who) => t("{actor} unbanned {who}", { actor, who }),
  kicked: (actor, who) => t("{actor} removed {who}", { actor, who }),
  kicked_and_banned: (actor, who) => t("{actor} removed and banned {who}", { actor, who }),
  invitation_revoked: (actor, who) => t("{actor} withdrew {who}'s invitation", { actor, who }),
  knock_accepted: (actor, who) => t("{actor} let {who} in", { actor, who }),
  knock_denied: (actor, who) => t("{actor} refused {who}", { actor, who }),
};

/** The same, made by the user. */
const DONE_BY_YOU: Record<string, (who: string) => string> = {
  invited: (who) => t("You invited {who}", { who }),
  banned: (who) => t("You banned {who}", { who }),
  unbanned: (who) => t("You unbanned {who}", { who }),
  kicked: (who) => t("You removed {who}", { who }),
  kicked_and_banned: (who) => t("You removed and banned {who}", { who }),
  invitation_revoked: (who) => t("You withdrew {who}'s invitation", { who }),
  knock_accepted: (who) => t("You let {who} in", { who }),
  knock_denied: (who) => t("You refused {who}", { who }),
};

/**
 * Text for events that are shown as a line of narration rather than a message, or undefined
 * for events that are messages. `own` says that the user sent the event: a change they made
 * to someone else's standing says "You" (as the room list does), not their name.
 */
export function narration(body: EventBody, sender: string, own = false): string | undefined {
  switch (body.type) {
    case "membership": {
      if (!body.change) return undefined;
      const who = body.display_name ?? localpart(body.user_id);
      // Who made a change to someone else is named; what one does oneself says only who.
      const byOther = body.actor !== body.user_id ? held(DONE_TO, body.change) : undefined;
      const line = byOther
        ? own
          ? held(DONE_BY_YOU, body.change)?.(who)
          : byOther(body.actor_name ?? localpart(body.actor), who)
        : held(MEMBERSHIP, body.change)?.(who);
      // Why, where it was said: as the words it is, never as markup.
      return line !== undefined && body.reason ? `${line}: ${body.reason}` : line;
    }
    case "profile_change": {
      const who = localpart(body.user_id);
      if (body.name_changed && body.avatar_changed) return t("{who} changed their name and picture", { who });
      return body.name_changed ? t("{who} changed their name", { who }) : t("{who} changed their picture", { who });
    }
    case "state":
      return held(STATE, body.event_type)?.(sender);
    case "call":
      return callLine(body.standing, sender);
    case "verification_request":
      return own ? t("You asked to verify") : t("{who} asked to verify", { who: sender });
    default:
      return undefined;
  }
}

/**
 * The word of a call, as the call stands (the core follows it): who started it while it is
 * on (or where a later word says how it stands), what became of it once it is over. As on
 * Android and iOS.
 */
function callLine(standing: CallStanding, sender: string): string {
  switch (standing.kind) {
    case "ended":
      return standing.duration_ms === null ? t("Call ended") : t("Call ended · {length}", { length: playTime(standing.duration_ms) });
    case "unanswered":
      return t("No answer");
    case "missed":
      return t("Missed call");
    default:
      return t("{who} started a call", { who: sender });
  }
}

const STATE: Record<string, (sender: string) => string> = {
  "m.room.create": (who) => t("{who} created the room", { who }),
  "m.room.name": (who) => t("{who} changed the room name", { who }),
  "m.room.topic": (who) => t("{who} changed the topic", { who }),
  "m.room.avatar": (who) => t("{who} changed the room picture", { who }),
  "m.room.encryption": () => t("Messages here are end-to-end encrypted"),
};

/** Whether an event with this body is drawn at all. */
/**
 * A conversation without the lines of days of which nothing is shown: a day's line stands
 * over at least one event. (What is not shown is taken out before this: a day can hold
 * nothing but that.)
 */
export function withoutEmptyDays<T extends { kind: string }>(items: T[]): T[] {
  const kept: T[] = [];
  let something = false;
  for (const item of items.toReversed()) {
    if (item.kind === "date_divider") {
      if (something) kept.push(item);
      something = false;
    } else {
      if (item.kind === "event") something = true;
      kept.push(item);
    }
  }
  return kept.reverse();
}

export function isVisible(body: EventBody): boolean {
  switch (body.type) {
    case "membership":
    case "profile_change":
    case "state":
    case "call":
      return narration(body, "") !== undefined;
    default:
      return true;
  }
}

/** The words of a message bubble. */
export function messageText(body: EventBody): { text: string; quiet: boolean } {
  switch (body.type) {
    case "text":
    case "notice":
    case "emote":
    case "gallery":
      return { text: body.text, quiet: false };
    case "location":
      // A place that can be shown is drawn by itself (`PlaceCard`), its words with it.
      return { text: body.place ? "" : (body.description ?? body.text), quiet: false };
    case "media":
      return { text: body.text, quiet: false };
    case "redacted":
      return { text: t("Message deleted"), quiet: true };
    case "unable_to_decrypt":
      return { text: t("Waiting for the key to this message…"), quiet: true };
    case "poll":
    case "live_location":
      // Drawn by itself (with its answers; on a map); this is for where one line stands for it.
      return { text: "", quiet: false };
    default:
      return { text: t("Unsupported message"), quiet: true };
  }
}

/**
 * What a picture or another file is called: by its caption, or else by its name. `words` are the
 * core's, of its message (or of a room's file): there where the caption as it was sent is
 * Markdown, or tells what a spoiler hides.
 */
export function fileTitle(body: Extract<EventBody, { type: "media" }>, words: string | null): string {
  return words === null ? body.text || body.filename : oneLine(words);
}

/**
 * A message in one line, as the core words it for the list of rooms, a notification or a
 * thread's latest answer, in the user's language. The core writes these in English, the
 * same few forms every time; what a person wrote is left as it is.
 */
export function oneLine(text: string): string {
  const whole = held(ONE_LINERS, text);
  if (whole) return whole();
  const media = /^\[(image|video|audio|file)\] /.exec(text);
  if (media) return `[${held(MEDIA_KINDS, media[1] ?? "")?.() ?? media[1]}] ${text.slice(media[0].length)}`;
  if (text.startsWith("Poll: ")) return t("Poll: {question}", { question: text.slice(6) });
  if (text === "[Location]") return `[${t("Location")}]`;
  if (text.startsWith("[Location] ")) return `[${t("Location")}] ${text.slice(11)}`;
  if (text === "[Live location]") return `[${t("Live location")}]`;
  // A message with something hidden in it, and why, in its writer's words.
  if (text.startsWith("Message with a spoiler (")) return `${t("Message with a spoiler")}${text.slice(22)}`;
  return text;
}

const ONE_LINERS: Record<string, () => string> = {
  "Voice message": () => t("Voice message"),
  "Message deleted": () => t("Message deleted"),
  "Waiting for this message": () => t("Waiting for this message"),
  "Room updated": () => t("Room updated"),
  Call: () => t("Call"),
  "Verification request": () => t("Verification request"),
  "Unsupported message": () => t("Unsupported message"),
  // What a notification says of a sticker, a poll, or a message this device cannot read yet.
  Sticker: () => t("Sticker"),
  Poll: () => t("Poll"),
  "New message": () => t("New message"),
  "Message with a spoiler": () => t("Message with a spoiler"),
};

const MEDIA_KINDS: Record<string, () => string> = {
  image: () => t("picture"),
  video: () => t("video"),
  audio: () => t("sound"),
  file: () => t("file"),
};

/**
 * Who is in a room's call, in a sentence; undefined when nobody is. The user's own
 * presence in it can only be on another device or in another app: calls cannot be joined
 * from here yet.
 */
export function inCallLine(people: Person[], ownId: string): string | undefined {
  const names = people.filter((p) => p.user_id !== ownId).map((p) => p.display_name ?? localpart(p.user_id));
  if (people.length === 0) return undefined;
  const [one, other] = names;
  if (one === undefined) return t("You are in a call here, on another device.");
  if (other === undefined) return t("{name} is in a call here.", { name: one });
  if (names.length === 2) return t("{one} and {other} are in a call here.", { one, other });
  if (names.length === 3) return t("{one}, {other} and 1 other are in a call here.", { one, other });
  return t("{one}, {other} and {n} others are in a call here.", { one, other, n: names.length - 2 });
}
