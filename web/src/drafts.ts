// What was written in a conversation and not sent: kept in this browser, for each
// conversation by itself, so that it is there again when the conversation is opened again,
// also after the page was loaded anew. Signing out removes all of it.

import type { Mention, PackImage } from "./core";

const PREFIX = "smaltino.draft.";

const key = (userId: string, roomId: string) => `${PREFIX}${userId} ${roomId}`;

export function draftOf(userId: string, roomId: string): string {
  try {
    return localStorage.getItem(key(userId, roomId)) ?? "";
  } catch {
    return "";
  }
}

export function keepDraft(userId: string, roomId: string, words: string) {
  const name = key(userId, roomId);
  try {
    if (words.trim() === "") {
      localStorage.removeItem(name);
      localStorage.removeItem(`${name} selection`);
    } else localStorage.setItem(name, words);
  } catch {
    // A browser that keeps nothing: the draft lasts as long as the conversation is open.
  }
}

type DraftSelection = [start: number, end: number, direction: HTMLTextAreaElement["selectionDirection"]];

/** Older drafts, and drafts left at the end, need only their words. */
export function selectionOf(userId: string, roomId: string, length: number): DraftSelection {
  try {
    const saved: unknown = JSON.parse(localStorage.getItem(`${key(userId, roomId)} selection`) ?? "null");
    if (Array.isArray(saved)) {
      const [start, end, direction] = saved;
      if (
        Number.isInteger(start) && Number.isInteger(end) && start >= 0 && start <= end && end <= length &&
        (direction === "none" || direction === "forward" || direction === "backward")
      ) return [start, end, direction];
    }
  } catch {
    // Nothing usable was kept.
  }
  return [length, length, "none"];
}

export function keepSelection(userId: string, roomId: string, field: HTMLTextAreaElement) {
  const name = key(userId, roomId);
  try {
    // Another tab may have changed the words since this field was last edited.
    if (localStorage.getItem(name) !== field.value) return;
    if (field.selectionStart === field.value.length) localStorage.removeItem(`${name} selection`);
    else localStorage.setItem(`${name} selection`, JSON.stringify([field.selectionStart, field.selectionEnd, field.selectionDirection]));
  } catch {
    // The selection lasts as long as the field is open.
  }
}

// The people named in what was written, as they were chosen from those offered: kept with
// the words, so that a name in the box is still a mention when the conversation is opened
// again. As on Android (Drafts.mentions).
const named = (userId: string, roomId: string) => `${key(userId, roomId)} named`;

export function mentionsOf(userId: string, roomId: string): Mention[] {
  try {
    const kept: unknown = JSON.parse(localStorage.getItem(named(userId, roomId)) ?? "[]");
    return Array.isArray(kept)
      ? kept.filter((m): m is Mention => typeof m?.user_id === "string" && typeof m?.text === "string")
      : [];
  } catch {
    return [];
  }
}

export function keepMentions(userId: string, roomId: string, mentions: Mention[]) {
  try {
    if (mentions.length === 0) localStorage.removeItem(named(userId, roomId));
    else localStorage.setItem(named(userId, roomId), JSON.stringify(mentions.map(({ user_id, text }) => ({ user_id, text }))));
  } catch {
    // A browser that keeps nothing: they last as long as the conversation is open.
  }
}

// Files and stickers laid ready in a conversation and not sent wait with it too: there
// again, in the same order and with the pictures that show them, when one comes back to the
// conversation, and also after the page was loaded anew. They are
// kept in a database of the browser's (IndexedDB), which takes files as they are: written as
// they change, read again when a conversation is first opened on a page.
//
// One store, `laid-ready`, in the database `smaltino-drafts`: under each conversation's key
// (as the words', above) the list of what lies ready there, in order (a sticker as itself, a
// file by its own key); under that key, a line break and the file's own key, the file. A file
// is written once, when it is laid ready, however often the list around it changes.
//
// At most CAP of files are kept, the newest first: what does not fit lies ready for as long
// as the page is open, as everything did before, and the page does not load itself anew
// while such a thing lies ready (update.ts). Taken out, sent, or in a conversation that was
// left for good, a thing is no longer kept; signing out removes the database.

/** What a voice message recorded here is, beside its sound: its length in milliseconds, and its loudness from 0 to 1. */
export type Voiced = { duration: number; waveform: number[] };

/**
 * Something laid ready to send: a file, or a sticker from a pack; `url` shows a picture. A
 * file with `voice` is a voice message recorded here, which can be listened to before it goes.
 */
export type LaidReady = { key: string; file?: File; sticker?: PackImage; url?: string; voice?: Voiced };

/**
 * How much of the files laid ready the browser keeps, in all. A homeserver takes a file of
 * up to 50 or 100 MB (Synapse's default is 50 MB): this holds several of the largest a
 * server takes, across all conversations, and is a small part of what a browser grants a
 * site (Chrome and Firefox a share of the disk of many gigabytes; Safari, before version 17,
 * asked the user past 1 GB).
 */
export const CAP = 500 * 1024 * 1024;

/** What a sticker counts for: only its address and its words are kept. */
const STICKER_SIZE = 1024;
const DATABASE = "smaltino-drafts";
const STORE = "laid-ready";
/** Set while what was kept is to be removed, until it is: a reload in between finishes it. */
const FORGOTTEN = "smaltino.drafts-forgotten";

type KeptItem = { key: string; laid: number; sticker?: PackImage; voice?: Voiced };
type KeptList = { items: KeptItem[] };

/** What lies ready, by conversation: what the page shows. */
const laidReady = new Map<string, LaidReady[]>();
/** When each thing was laid ready, by its key: the newest are kept within the cap. */
const laidAt = new Map<string, number>();
/** What the database holds, by conversation: the keys of the things, in order. */
const stored = new Map<string, string[]>();
/** The size of what is kept for accounts not on this page, which counts towards the cap too. */
let keptElsewhere = 0;
/** Each account's things, read from the database once a page; by user ID. */
const restoring = new Map<string, Promise<void>>();
/** Raised by signing out: what was being read or written for the account before is let go. */
let era = 0;
/** The writes, one after the other; whether one is waiting to be made, and whether one is. */
let writes: Promise<void> = Promise.resolve();
let owed = false;
let writing = false;

let opened: Promise<IDBDatabase> | undefined;

function database(): Promise<IDBDatabase> {
  return (opened ??= new Promise<IDBDatabase>((resolve, reject) => {
    const request = indexedDB.open(DATABASE, 1);
    request.onupgradeneeded = () => request.result.createObjectStore(STORE);
    request.onsuccess = () => {
      // (A later version of this database is not kept waiting for this page.)
      request.result.onversionchange = () => {
        request.result.close();
        opened = undefined;
      };
      resolve(request.result);
    };
    request.onerror = () => reject(request.error ?? new Error("the database of drafts did not open"));
  }).catch((e: unknown) => {
    opened = undefined;
    throw e;
  }));
}

/** Does `work` in one transaction of the store; resolves once it is done. */
async function transaction(mode: IDBTransactionMode, work: (store: IDBObjectStore) => void): Promise<void> {
  const db = await database();
  await new Promise<void>((done, failed) => {
    const doing = db.transaction(STORE, mode);
    work(doing.objectStore(STORE));
    doing.oncomplete = () => done();
    doing.onerror = doing.onabort = () => failed(doing.error ?? new Error("not written"));
  });
}

const fileKey = (conversation: string, item: string) => `${conversation}\n${item}`;
const sizeOf = (one: LaidReady) => one.file?.size ?? STICKER_SIZE;

/**
 * Removes what was kept, if that was asked for and is not done yet (`forgetDrafts`): the whole
 * database, as nothing of an account is left in the browser once the last is signed out; or
 * what is kept for the accounts that went while others stay.
 */
async function finishForgetting(): Promise<void> {
  let all: boolean;
  let gone: string[];
  try {
    all = localStorage.getItem(FORGOTTEN) !== null;
    gone = Object.keys(localStorage).filter((name) => name.startsWith(`${FORGOTTEN}.`));
  } catch {
    return;
  }
  if (all) {
    (await opened?.catch(() => undefined))?.close();
    opened = undefined;
    await new Promise<void>((done) => {
      const request = indexedDB.deleteDatabase(DATABASE);
      // (Blocked by another tab, it is deleted once that has let go: see `database`.)
      request.onsuccess = request.onerror = request.onblocked = () => done();
    });
    localStorage.removeItem(FORGOTTEN);
  } else if (gone.length > 0) {
    const theirs = gone.map((name) => key(name.slice(FORGOTTEN.length + 1), ""));
    await transaction("readwrite", (store) => {
      const cursor = store.openKeyCursor();
      cursor.onsuccess = () => {
        const at = cursor.result;
        if (!at) return;
        const name = String(at.key);
        if (theirs.some((prefix) => name.startsWith(prefix))) store.delete(at.primaryKey);
        at.continue();
      };
    });
  }
  for (const name of gone) localStorage.removeItem(name);
}
// (Done as the page loads: after signing out, the next page may be the sign-in form.)
writes = writes.then(finishForgetting).catch(() => undefined);

/**
 * Reads what was kept for `userId` into what lies ready, once a page: whatever was laid ready
 * here in the meantime comes after it. Notes the size of what is kept for others as well.
 */
function restore(userId: string): Promise<void> {
  const known = restoring.get(userId);
  if (known) return known;
  const began = era;
  const reading = (async () => {
    const lists = new Map<string, KeptList>();
    const files = new Map<string, File>();
    let elsewhere = 0;
    try {
      await finishForgetting();
      await transaction("readonly", (store) => {
        const cursor = store.openCursor();
        cursor.onsuccess = () => {
          const at = cursor.result;
          if (!at) return;
          const name = String(at.key);
          const mine = name.startsWith(key(userId, ""));
          if (at.value instanceof Blob) {
            if (mine) files.set(name, at.value as File);
            else elsewhere += at.value.size;
          } else if (mine && Array.isArray((at.value as Partial<KeptList> | undefined)?.items)) {
            lists.set(name, at.value as KeptList);
          }
          at.continue();
        };
      });
    } catch (e) {
      // Nothing can be kept in this browser: what lies ready lasts as long as the page.
      console.warn("files laid ready could not be read back:", e);
      return;
    }
    if (began !== era) return;
    keptElsewhere += elsewhere;
    for (const [conversation, list] of lists) {
      const back: LaidReady[] = [];
      for (const item of list.items) {
        if (typeof item?.key !== "string") continue;
        const file = files.get(fileKey(conversation, item.key));
        if (item.sticker) back.push({ key: item.key, sticker: item.sticker });
        // (A file gone from under its list is left out, and out of the list at the next write.)
        else if (file) back.push({ key: item.key, file, url: file.type.startsWith("image/") ? URL.createObjectURL(file) : undefined, ...(item.voice ? { voice: item.voice } : {}) });
        else continue;
        laidAt.set(item.key, typeof item.laid === "number" ? item.laid : 0);
      }
      stored.set(
        conversation,
        list.items.map((item) => item.key),
      );
      const now = laidReady.get(conversation) ?? [];
      const all = [...back.filter((one) => !now.some((other) => other.key === one.key)), ...now];
      if (all.length > 0) laidReady.set(conversation, all);
    }
  })();
  restoring.set(userId, reading);
  return reading;
}

/** Brings the database in line with what lies ready, soon: once, for whatever changed until then. */
function write() {
  if (owed) return;
  owed = true;
  const began = era;
  writes = writes
    .then(() => new Promise((rest) => setTimeout(rest, 50)))
    .then(() => Promise.all(restoring.values()))
    .then(async () => {
      owed = false;
      if (began !== era) return;
      writing = true;
      try {
        await bringInLine();
      } finally {
        writing = false;
      }
    })
    .catch((e: unknown) => console.warn("files laid ready could not be kept:", e));
}

/** Writes what is to be kept, and takes out what is not, in each conversation where that changed. */
async function bringInLine() {
  // The newest first, as long as they fit; one too large for what room is left is passed
  // over for older, smaller ones.
  const all = [...laidReady.values()].flat().sort((a, b) => (laidAt.get(b.key) ?? 0) - (laidAt.get(a.key) ?? 0));
  const lying = new Set(all.map((one) => one.key));
  for (const name of laidAt.keys()) if (!lying.has(name)) laidAt.delete(name);
  let room = CAP - keptElsewhere;
  const kept = new Set<string>();
  for (const one of all) {
    if (sizeOf(one) > room) continue;
    room -= sizeOf(one);
    kept.add(one.key);
  }
  for (const conversation of new Set([...laidReady.keys(), ...stored.keys()])) {
    const wanted = (laidReady.get(conversation) ?? []).filter((one) => kept.has(one.key));
    const were = stored.get(conversation) ?? [];
    const now = wanted.map((one) => one.key);
    if (now.length === were.length && now.every((name, at) => name === were[at])) continue;
    await transaction("readwrite", (store) => {
      for (const one of wanted) if (one.file && !were.includes(one.key)) store.put(one.file, fileKey(conversation, one.key));
      if (wanted.length === 0) store.delete(conversation);
      else {
        const list: KeptList = { items: wanted.map(({ key: name, sticker, voice }) => ({
          key: name, laid: laidAt.get(name) ?? 0, ...(sticker ? { sticker } : {}), ...(voice ? { voice } : {}),
        })) };
        store.put(list, conversation);
      }
      for (const name of were) if (!now.includes(name)) store.delete(fileKey(conversation, name));
    });
    if (now.length === 0) stored.delete(conversation);
    else stored.set(conversation, now);
  }
}

/** What lies ready in a conversation, as far as this page knows it yet (see `restoredIn`). */
export function laidReadyIn<T extends LaidReady>(userId: string, roomId: string): T[] {
  return (laidReady.get(key(userId, roomId)) as T[] | undefined) ?? [];
}

/**
 * What lies ready in a conversation once what was kept from before this page has been read
 * (at once, after the first time): what the box does not hold yet goes before what it does.
 */
export async function restoredIn<T extends LaidReady>(userId: string, roomId: string): Promise<T[]> {
  await restore(userId);
  return laidReadyIn<T>(userId, roomId);
}

export function keepLaidReady(userId: string, roomId: string, things: LaidReady[]) {
  for (const one of things) if (!laidAt.has(one.key)) laidAt.set(one.key, Date.now());
  if (things.length === 0) laidReady.delete(key(userId, roomId));
  else laidReady.set(key(userId, roomId), things);
  void restore(userId);
  write();
}

/** Forgets what lies ready in a conversation and in its threads: it was left for good. */
export function forgetLaidReady(userId: string, roomId: string) {
  const conversation = key(userId, roomId);
  for (const [name, things] of laidReady) {
    if (name !== conversation && !name.startsWith(`${conversation} `)) continue;
    for (const one of things) if (one.url) URL.revokeObjectURL(one.url);
    laidReady.delete(name);
  }
  void restore(userId);
  write();
}

/**
 * Whether anything lies ready, in whichever conversation, that is not kept (yet), and would
 * be lost to a new load of the page: what does not fit in the cap, what is still being
 * written, and everything in a browser that keeps nothing.
 */
export function anythingUnkept(): boolean {
  if (owed || writing) return true;
  for (const [conversation, things] of laidReady) {
    const kept = stored.get(conversation) ?? [];
    if (things.some((one) => !kept.includes(one.key))) return true;
  }
  return false;
}

/**
 * Forgets the drafts of `userId`, the account on screen, which is signed out while others stay
 * in this browser; or, without one, every draft: nobody is signed in any more.
 */
export function forgetDrafts(userId?: string) {
  era += 1;
  for (const things of laidReady.values()) for (const one of things) if (one.url) URL.revokeObjectURL(one.url);
  laidReady.clear();
  laidAt.clear();
  corrections.clear();
  stored.clear();
  restoring.clear();
  keptElsewhere = 0;
  try {
    const theirs = userId === undefined ? PREFIX : key(userId, "");
    for (const name of Object.keys(localStorage)) if (name.startsWith(theirs)) localStorage.removeItem(name);
    // What lies ready goes from the database after what is being written now; if the page
    // goes before that is done, the next one does it (`finishForgetting`).
    localStorage.setItem(userId === undefined ? FORGOTTEN : `${FORGOTTEN}.${userId}`, "1");
  } catch {
    // Nothing was kept.
  }
  writes = writes.then(finishForgetting).catch((e: unknown) => console.warn("files laid ready could not be removed:", e));
}

/** A new thing's own key among what is laid ready. */
export const laidReadyKey = () => `${Date.now()}-${Math.random()}`;

// What was sent from a conversation's box and could not go after all (the conversation could
// not be opened, or the core did not take it) goes back to where it was written: into the box,
// where that is on the page, and in any case into what is kept of the conversation, so that
// nothing is lost where it was left or stands behind the word that it could not be opened.

/** What did not go: its words, the people named in them, the files and stickers; or what a message was corrected to. */
export type Unsent = { words?: string; mentions?: Mention[]; things?: LaidReady[]; correction?: Correction<unknown> };

/** The new words of a message that could not be sent, and the message (`item`, as the box has it). */
export type Correction<T> = { item: T; words: string };
/** Those, by conversation, in the order in which they were made, until its box is free for them. */
const corrections = new Map<string, Correction<unknown>[]>();

/** The next correction in a conversation that could not be sent, if any: no longer waiting then. */
export function takeCorrection<T>(userId: string, roomId: string): Correction<T> | undefined {
  return corrections.get(key(userId, roomId))?.shift() as Correction<T> | undefined;
}

/** The boxes on the page, by conversation. */
const boxes = new Map<string, (back: Back) => void>();
/** What came back a moment ago, by conversation, in the order in which it was sent. */
const cameBack = new Map<string, Unsent[]>();

type Back = Required<Omit<Unsent, "correction">>;

/**
 * Calls `take` with what comes back to a conversation, for the box that shows it, until the
 * result is called. (Whether a correction is among it: `takeCorrection`.)
 */
export function takesBack(userId: string, roomId: string, take: (back: Back) => void): () => void {
  const conversation = key(userId, roomId);
  boxes.set(conversation, take);
  return () => {
    if (boxes.get(conversation) === take) boxes.delete(conversation);
  };
}

/**
 * The way to give back what is sent now, if it cannot go: to be asked for at the moment of
 * sending. Nothing comes back for an account that was signed out since.
 */
export function toGiveBack(userId: string, roomId: string): (unsent: Unsent) => void {
  const began = era;
  const conversation = key(userId, roomId);
  return (unsent) => {
    if (began !== era) return;
    const all = cameBack.get(conversation);
    if (all) {
      all.push(unsent);
      return;
    }
    const these = [unsent];
    cameBack.set(conversation, these);
    // (A moment later: whatever could not go for the same reason comes back together, in the
    // order in which it was sent, before what was written since.)
    setTimeout(() => {
      cameBack.delete(conversation);
      if (began !== era) return;
      const words = these.flatMap((one) => (one.words ? [one.words] : [])).join("\n");
      const mentions = these.flatMap((one) => one.mentions ?? []);
      const things = these.flatMap((one) => one.things ?? []);
      const corrected = these.flatMap((one) => one.correction ?? []);
      if (corrected.length > 0) corrections.set(conversation, [...(corrections.get(conversation) ?? []), ...corrected]);
      const now = draftOf(userId, roomId);
      if (words) keepDraft(userId, roomId, now ? `${words}\n${now}` : words);
      if (mentions.length > 0) keepMentions(userId, roomId, [...mentions, ...mentionsOf(userId, roomId)]);
      if (things.length > 0) keepLaidReady(userId, roomId, [...things, ...laidReadyIn(userId, roomId)]);
      boxes.get(conversation)?.({ words, mentions, things });
    }, 0);
  };
}
