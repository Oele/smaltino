// What the service worker needs of this browser's accounts to read a message with no page of
// smaltino open (public/sw.js): each account's session, and which account the browser is woken
// for. A service worker cannot read the page's storage (localStorage), so the page keeps a
// copy of each session where both reach, in a database of the browser's; the service worker
// reads it there, and keeps a session there that it renewed because its token had run out,
// which the page takes up when it loads (accounts.ts, `newestSession`). The session is the
// same string the page keeps: what it holds was in this browser's storage already.
//
// Written only while this page's core holds the stores (the lock of `holdStores` in
// core/worker.ts), as the service worker writes only while it holds them: never both at once.
// public/sw.js reads and writes the same database by the same names.

const DATABASE = "smaltino-kept";
const STORE = "kept";
/** Under which the account the browser is woken for is kept. */
const PUSHED_FOR = "pushed-for";
/** Under which what a notification shows is kept (notify.ts, `NotificationShows`). */
const NOTIFICATION_SHOWS = "notification-shows";

function sessionKey(userId: string): string {
  return `session ${userId}`;
}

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
    request.onerror = () => reject(request.error ?? new Error("the database of kept sessions did not open"));
  }).catch((e: unknown) => {
    opened = undefined;
    throw e;
  }));
}

/** Writes `value` under `key`, or takes it away; resolves once it is written. */
async function write(key: string, value: string | undefined): Promise<void> {
  const db = await database();
  await new Promise<void>((done, failed) => {
    const transaction = db.transaction(STORE, "readwrite");
    if (value === undefined) transaction.objectStore(STORE).delete(key);
    else transaction.objectStore(STORE).put(value, key);
    transaction.oncomplete = () => done();
    transaction.onerror = transaction.onabort = () => failed(transaction.error ?? new Error("not written"));
  });
}

async function read(key: string): Promise<string | undefined> {
  const db = await database();
  return new Promise((done, failed) => {
    const request = db.transaction(STORE).objectStore(STORE).get(key);
    request.onsuccess = () => done(typeof request.result === "string" ? request.result : undefined);
    request.onerror = () => failed(request.error ?? new Error("not read"));
  });
}

/** Keeps `session` as the account's for the service worker, or (undefined) forgets it. */
export function mirror(userId: string, session: string | undefined): Promise<void> {
  return write(sessionKey(userId), session).catch((e: unknown) => console.warn("a session could not be kept for the service worker:", e));
}

/** The account's session as the service worker finds it, if there is one. */
export function mirrored(userId: string): Promise<string | undefined> {
  return read(sessionKey(userId)).catch(() => undefined);
}

/** Every session kept for the service worker, by account; undefined where the database cannot be read. */
export async function mirroredAll(): Promise<{ userId: string; session: string }[] | undefined> {
  try {
    const db = await database();
    return await new Promise((done, failed) => {
      const found: { userId: string; session: string }[] = [];
      const request = db.transaction(STORE).objectStore(STORE).openCursor();
      request.onsuccess = () => {
        const cursor = request.result;
        if (!cursor) return done(found);
        const key = String(cursor.key);
        if (key.startsWith(sessionKey("")) && typeof cursor.value === "string") {
          found.push({ userId: key.slice(sessionKey("").length), session: cursor.value });
        }
        cursor.continue();
      };
      request.onerror = () => failed(request.error ?? new Error("not read"));
    });
  } catch {
    return undefined;
  }
}

/** Notes that the browser is woken for `userId`'s account, or (undefined) for none. */
export function setPushedFor(userId: string | undefined): Promise<void> {
  return write(PUSHED_FOR, userId).catch((e: unknown) => console.warn("could not note whom pushes are for:", e));
}

/** The account the browser is woken for, if any. */
export function pushedFor(): Promise<string | undefined> {
  return read(PUSHED_FOR).catch(() => undefined);
}

/**
 * Keeps what a notification shows in this browser where the service worker reads it, for the
 * notifications it shows with no page open (notify.ts, `chooseNotificationShows`).
 */
export function keepNotificationShows(shows: string): Promise<void> {
  return write(NOTIFICATION_SHOWS, shows).catch((e: unknown) => console.warn("could not keep what notifications show:", e));
}

/** The kinds of notifications to show silently, even when the page is closed. */
export function keepNotificationSounds(silent: string): Promise<void> {
  return write("notification-silent", silent || undefined);
}

/** Deletes the database: no account is kept in this browser any more, and nothing of one stays. */
export async function forgetAll(): Promise<void> {
  (await opened?.catch(() => undefined))?.close();
  opened = undefined;
  await new Promise<void>((done) => {
    const request = indexedDB.deleteDatabase(DATABASE);
    // (Blocked by the service worker reading for a moment, it is deleted once that is done.)
    request.onsuccess = request.onerror = request.onblocked = () => done();
  });
}
