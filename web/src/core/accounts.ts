// The accounts this browser is signed in to. One of them is shown at a time: the active
// one, which the page restores when it loads. Going to another one is choosing it here
// and loading the page again.
//
// A session is what the core hands out at sign-in and takes back to resume: kept here by
// the account it belongs to. (Before there could be several, there was one, under a key
// of its own: it is taken over as the first.) Each is kept for the service worker too
// (kept.ts), which may renew one: the page takes that up when it loads (`newestSession`).

import { forgetAll, mirror, mirrored, pushedFor, setPushedFor } from "./kept";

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
  try {
    const kept: unknown = JSON.parse(localStorage.getItem(key) ?? "{}");
    return kept && typeof kept === "object" ? (kept as Record<string, string>) : {};
  } catch {
    return {};
  }
}

/** The sessions by account, taking over the one from before there could be several. */
function sessions(): Record<string, string> {
  const kept = read(SESSIONS_KEY);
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
 * service worker renews under: what it holds then is the newest there is.
 */
export async function newestSession(): Promise<string | undefined> {
  const kept = sessions();
  const user = activeUser(kept);
  if (!user) return undefined;
  const here = kept[user]!;
  const there = await mirrored(user);
  if (there && there !== here && sameDevice(there, here) && renewals(there) > renewals(here)) {
    renew(user, there);
    return there;
  }
  // (Kept there too from now on: a session kept before there was a service worker to read
  // it, or one whose copy there was not written, in a page that closed in that moment.)
  if (there !== here) void mirror(user, here);
  return here;
}

/** With no account kept here any more, what was kept for the service worker goes too. */
export async function forgetKeptWithoutAccounts(): Promise<void> {
  if (Object.keys(sessions()).length === 0) await forgetAll();
}

/** What a session says of itself, read as the core writes it (`Session` in session.rs). */
function said(session: string): { device_id?: unknown; store?: unknown; renewals?: unknown; homeserver?: unknown; oauth_client?: unknown } {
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
  const { store, homeserver, oauth_client } = said(session);
  // (Only for the device it was noted for: a session of another device signed in since is not.)
  if (typeof store !== "string" || typeof homeserver !== "string" || localStorage.getItem(AGAIN_KEY + userId) !== store) return undefined;
  return { userId, homeserver, session, storeName: store, oauth: typeof oauth_client === "string" };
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
  return typeof a.device_id === "string" && a.device_id === b.device_id && a.store === b.store;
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
