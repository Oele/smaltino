// The accounts this browser is signed in to. One of them is shown at a time: the active
// one, which the page restores when it loads. Going to another one is choosing it here
// and loading the page again.
//
// A session is what the core hands out at sign-in and takes back to resume: kept here by
// the account it belongs to. (Before there could be several, there was one, under a key
// of its own: it is taken over as the first.) Each is kept for the service worker too
// (kept.ts), which may renew one: the page takes that up when it loads (`newestSession`).

import { forgetAll, mirror, mirrored, mirroredAll, pushedFor, setPushedFor } from "./kept";

const OLD_SESSION_KEY = "smaltino.session";
const SESSIONS_KEY = "smaltino.sessions";
const ACTIVE_KEY = "smaltino.active";
const NAMES_KEY = "smaltino.account-names";
/** Set for one page load: show the sign-in form though there are accounts. */
const ADDING_KEY = "smaltino.adding";
/**
 * Followed by an account's Matrix ID: the account is to sign in again as its device, whose
 * store is named here ("soft logout": see `SignInAgain`).
 */
const AGAIN_KEY = "smaltino.sign-in-again.";

/** An account of this browser, as the list of them shows it. */
export interface KeptAccount {
  userId: string;
  /** The display name it had when it was last on screen. */
  name?: string;
  active: boolean;
}

function read(key: string): Record<string, string> {
  return readable(key) ?? {};
}

/** What is kept under `key`, an object of strings; undefined where it is something else. */
function readable(key: string): Record<string, string> | undefined {
  try {
    const kept: unknown = JSON.parse(localStorage.getItem(key) ?? "{}");
    if (!kept || typeof kept !== "object" || Array.isArray(kept)) return undefined;
    return Object.values(kept).every((value) => typeof value === "string") ? (kept as Record<string, string>) : undefined;
  } catch {
    return undefined;
  }
}

/**
 * Whether the list of sessions cannot be read: what is kept there is not what this app
 * writes (written over by something else, say). That is not "no account": it is made anew
 * from the copy of each session kept for the service worker where those make the whole list
 * (`rebuildUnreadable`); otherwise what it holds is kept as it is, and so are those copies,
 * until the user signs in, which writes a list anew, or lets them go (`forgetUnreadable`).
 */
export function sessionsUnreadable(): boolean {
  return localStorage.getItem(SESSIONS_KEY) !== null && readable(SESSIONS_KEY) === undefined;
}

/** The sessions by account, taking over the one from before there could be several. */
function sessions(): Record<string, string> {
  const kept = read(SESSIONS_KEY);
  // (Nothing is written over a list that cannot be read.)
  if (sessionsUnreadable()) return kept;
  const old = localStorage.getItem(OLD_SESSION_KEY);
  if (old) {
    const user = /"user_id"\s*:\s*"(@[^"]+)"/.exec(old)?.[1];
    if (user && !(user in kept)) {
      kept[user] = old;
      localStorage.setItem(SESSIONS_KEY, JSON.stringify(kept));
      localStorage.setItem(ACTIVE_KEY, user);
    }
    localStorage.removeItem(OLD_SESSION_KEY);
  }
  return kept;
}

function activeUser(kept: Record<string, string>): string | undefined {
  const active = localStorage.getItem(ACTIVE_KEY);
  return active && active in kept ? active : Object.keys(kept)[0];
}

/**
 * The session to resume when the page loads, if there is one: as kept here, or as the
 * service worker renewed it since (kept.ts), when it was renewed there because its token had
 * run out while no page was open. Only once the page's core holds the stores, which the
 * service worker renews under: what it holds then is the newest there is. A damaged
 * record stays in place for recovery, without replacing the worker's copy. Keep the
 * key with the session, as another tab may switch accounts while the core opens it.
 */
export async function newestSession(): Promise<{ userId: string; session: string } | Unread | undefined> {
  const kept = sessions();
  const user = activeUser(kept);
  if (!user) return undefined;
  const here = kept[user]!;
  const unread = notRestored(here, user);
  if (unread.lost) return unread;
  const there = await mirrored(user);
  if (there && there !== here && sameDevice(there, here) && renewals(there) > renewals(here)) {
    renew(user, there);
    return { userId: user, session: there };
  }
  // (Kept there too from now on: a session kept before there was a service worker to read
  // it, or one whose copy there was not written, in a page that closed in that moment.)
  if (there !== here) void mirror(user, here);
  return { userId: user, session: here };
}

/**
 * Where the list of sessions cannot be read (`sessionsUnreadable`), makes it anew from the
 * copies kept for the service worker (kept.ts): they are the very sessions the list held,
 * written, renewed and let go of with each, so the accounts come back as the devices they
 * were, with nothing asked of the user. Only where the copies make the whole list: each a
 * session of the account it is kept for, which the core can resume, and every account this
 * browser notes besides (the one on screen, those whose name it noted, those to sign in
 * again, which have no copy) among them. Otherwise what is there is not written over: it is
 * said as before (`unreadList`). Only once the page's core holds the stores, as the copies
 * are written only then. Gives whether the list was made anew.
 */
export async function rebuildUnreadable(): Promise<boolean> {
  if (!sessionsUnreadable()) return false;
  const copies = await mirroredAll();
  if (!copies?.length) return false;
  const rebuilt: Record<string, string> = {};
  for (const { userId, session } of copies) {
    const { user_id, device_id, store } = said(session);
    if (user_id !== userId || typeof device_id !== "string" || typeof store !== "string") return false;
    rebuilt[userId] = session;
  }
  const names = readable(NAMES_KEY);
  if (!names) return false;
  const again = Object.keys(localStorage).filter((key) => key.startsWith(AGAIN_KEY)).map((key) => key.slice(AGAIN_KEY.length));
  const noted = [localStorage.getItem(ACTIVE_KEY), ...Object.keys(names), ...again];
  if (noted.some((userId) => userId !== null && !(userId in rebuilt))) return false;
  // (Not over a list written anew meanwhile. Nothing of what was there is kept, nor said: it
  // may hold tokens.)
  if (!sessionsUnreadable()) return false;
  localStorage.setItem(SESSIONS_KEY, JSON.stringify(rebuilt));
  console.warn(`the list of kept sessions could not be read: made anew from the service worker's copies (${copies.length})`);
  return true;
}

/**
 * With no account kept here any more, what was kept for the service worker goes too. Not
 * where the list of them cannot be read (`sessionsUnreadable`): that is not "none".
 */
export async function forgetKeptWithoutAccounts(): Promise<void> {
  if (!sessionsUnreadable() && Object.keys(sessions()).length === 0) await forgetAll();
}

/** What a session says of itself, read as the core writes it (`Session` in session.rs). */
function said(session: string): {
  user_id?: unknown;
  device_id?: unknown;
  store?: unknown;
  renewals?: unknown;
  homeserver?: unknown;
  oauth_client?: unknown;
} {
  try {
    const parsed: unknown = JSON.parse(session);
    return parsed && typeof parsed === "object" ? parsed : {};
  } catch {
    return {};
  }
}

/**
 * An account whose server ended its sign-in but kept its device (a "soft logout", the core's
 * `sign_in_again`). Its session and its databases are kept, and nothing is asked of the
 * server with them, until the user signs in again as that device (`Client.loginAgain`),
 * which keeps its keys and what it holds; or signs out of it here.
 */
export interface SignInAgain {
  userId: string;
  /** Where its server is, as the session has it. */
  homeserver: string;
  /** The session as it was kept, for the core to sign in again as its device. */
  session: string;
  /** The name of its device's databases. */
  storeName: string;
  /** Whether it signed in at the server's own page (OAuth 2.0): it signs in again there. */
  oauth: boolean;
}

/**
 * An account of this browser that could not be brought back from what was kept of it: the
 * core failed to restore its session (its databases could not be opened just then, say), or
 * the list of sessions cannot be read at all (`sessionsUnreadable`), nor made anew from the
 * copies kept for the service worker (`rebuildUnreadable`). What was kept is not let
 * go of for that: it is read again at the next load of the page, or when the user asks ("Try
 * again"); until the user signs in, which takes its place, or lets it go ("Sign out
 * instead"). As on Android and iOS (`Unread` there).
 */
export interface Unread {
  /** Whose it is, where that is known. */
  userId?: string;
  /** Where its server is, as the session has it, where that is known. */
  homeserver?: string;
  /**
   * It never can be brought back: what is kept is not a session, or not a list of them.
   * There is nothing to try again then.
   */
  lost: boolean;
}

/** The account on screen, where the list of sessions cannot be read (`sessionsUnreadable`). */
export function unreadList(): Unread | undefined {
  if (adding() || !sessionsUnreadable()) return undefined;
  return { userId: localStorage.getItem(ACTIVE_KEY) ?? undefined, lost: true };
}

/** The account whose kept `session` could not be restored, as an `Unread`. */
export function notRestored(session: string, userId: string): Unread {
  const { user_id, device_id, store, homeserver } = said(session);
  // The key identifies the account to recover or forget. A record copied from a
  // different account cannot tell us this one's server or whose stores to delete.
  if (!userId || user_id !== userId) return { userId, lost: true };
  const server = typeof homeserver === "string" && homeserver.trim() ? homeserver : undefined;
  return {
    userId,
    homeserver: server,
    lost: !server || typeof device_id !== "string" || typeof store !== "string" || !store,
  };
}

/** The name of the databases of the session kept for `userId`, if it says. */
export function keptStoreOf(userId: string): string | undefined {
  const session = sessions()[userId];
  if (session === undefined) return undefined;
  const { user_id, store } = said(session);
  return user_id === userId && typeof store === "string" ? store : undefined;
}

/**
 * Lets go of a list of sessions that cannot be read (`sessionsUnreadable`), as the user
 * chooses: it, what was noted of its accounts, and the copies kept for the service worker.
 * Gives the accounts those copies were of, with the names of their databases, for those to
 * go too.
 */
export async function forgetUnreadable(): Promise<{ userId: string; store?: string }[]> {
  const copies = (await mirroredAll()) ?? [];
  for (const key of Object.keys(localStorage)) {
    if (key === SESSIONS_KEY || key === ACTIVE_KEY || key === NAMES_KEY || key.startsWith(AGAIN_KEY)) localStorage.removeItem(key);
  }
  await forgetAll();
  return copies.map(({ userId, session }) => {
    const store = said(session).store;
    return { userId, store: typeof store === "string" ? store : undefined };
  });
}

/** The account on screen, where it is to sign in again. */
export function signInAgain(): SignInAgain | undefined {
  if (adding()) return undefined;
  const kept = sessions();
  const userId = activeUser(kept);
  return userId ? waiting(userId, kept[userId]!) : undefined;
}

/** The account `userId`, wherever it is in the list, if it is to sign in again. */
export function signInAgainOf(userId: string): SignInAgain | undefined {
  const session = sessions()[userId];
  return session === undefined ? undefined : waiting(userId, session);
}

/** `userId`, kept with `session`, as an account that is to sign in again; undefined if it is not. */
function waiting(userId: string, session: string): SignInAgain | undefined {
  const { user_id, store, homeserver, oauth_client } = said(session);
  // (Only for the device it was noted for: a session of another device signed in since is not.)
  if (user_id !== userId || typeof store !== "string" || !store || localStorage.getItem(AGAIN_KEY + userId) !== store) return undefined;
  // A missing server still leaves this device signed out. App offers the editable
  // form for an empty server, without trying the refused session again.
  return { userId, homeserver: typeof homeserver === "string" ? homeserver : "", session, storeName: store, oauth: typeof oauth_client === "string" };
}

/**
 * Notes that an account is to sign in again as the device whose databases are `storeName`:
 * it is not restored until then, and the service worker no longer has its session. Other
 * accounts stay as they are.
 */
export function noteSignInAgain(userId: string, storeName: string): Promise<void> {
  localStorage.setItem(AGAIN_KEY + userId, storeName);
  return mirror(userId, undefined);
}

/** Whether two sessions are of one device: a session of a device signed out since is not taken up. */
function sameDevice(one: string, other: string): boolean {
  const [a, b] = [said(one), said(other)];
  return a.user_id === b.user_id && typeof a.device_id === "string" && a.device_id === b.device_id && a.store === b.store;
}

/**
 * How often a session's tokens were renewed where the core counts that: in the service
 * worker, which renews only while no page is open. A page's renewals keep the count, so a
 * session the service worker renewed since counts one more than what the page kept.
 */
function renewals(session: string): number {
  const count = said(session).renewals;
  return typeof count === "number" ? count : 0;
}

/** Remembers a session, and makes its account the one that is shown. */
export function keep(userId: string, session: string) {
  localStorage.setItem(SESSIONS_KEY, JSON.stringify({ ...sessions(), [userId]: session }));
  localStorage.setItem(ACTIVE_KEY, userId);
  localStorage.removeItem(AGAIN_KEY + userId);
  setAdding(false);
  void mirror(userId, session);
}

/** Keeps the renewed session of an account in place of the one before; nothing else changes. */
export function renew(userId: string, session: string) {
  const kept = sessions();
  // (Nor for one that is to sign in again: what the server refused is not kept anew.)
  if (!(userId in kept) || waiting(userId, kept[userId]!)) return;
  localStorage.setItem(SESSIONS_KEY, JSON.stringify({ ...kept, [userId]: session }));
  void mirror(userId, session);
}

/**
 * Forgets an account's session. Another account, if there is one, is shown next. Done once
 * the service worker has let go of it too.
 */
export async function drop(userId: string): Promise<void> {
  const { [userId]: _gone, ...rest } = sessions();
  localStorage.setItem(SESSIONS_KEY, JSON.stringify(rest));
  localStorage.removeItem(AGAIN_KEY + userId);
  const { [userId]: _name, ...names } = read(NAMES_KEY);
  localStorage.setItem(NAMES_KEY, JSON.stringify(names));
  if (localStorage.getItem(ACTIVE_KEY) === userId) localStorage.removeItem(ACTIVE_KEY);
  await Promise.all([
    mirror(userId, undefined),
    pushedFor().then((pushed) => (pushed === userId ? setPushedFor(undefined) : undefined)),
  ]);
}

/** The accounts of this browser, the one on screen first. */
export function accounts(): KeptAccount[] {
  const kept = sessions();
  const active = activeUser(kept);
  const names = read(NAMES_KEY);
  return Object.keys(kept)
    .map((userId) => ({ userId, name: names[userId], active: userId === active }))
    .sort((a, b) => Number(b.active) - Number(a.active));
}

/** Chooses the account to show; it is on screen once the page has been loaded again. */
export function switchTo(userId: string) {
  localStorage.setItem(ACTIVE_KEY, userId);
  setAdding(false);
}

/** Notes what an account calls itself, for the list of accounts. */
export function rememberName(userId: string, name: string | undefined) {
  const names = read(NAMES_KEY);
  if (names[userId] === name || !name) return;
  localStorage.setItem(NAMES_KEY, JSON.stringify({ ...names, [userId]: name }));
}

/** Whether this page load is for signing in to a further account. */
export function adding(): boolean {
  return sessionStorage.getItem(ADDING_KEY) !== null;
}

/** Asks for the sign-in form at the next page load, or no longer. */
export function setAdding(wanted: boolean) {
  if (wanted) sessionStorage.setItem(ADDING_KEY, "1");
  else sessionStorage.removeItem(ADDING_KEY);
}
