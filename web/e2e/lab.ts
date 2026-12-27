import { existsSync, readdirSync, readFileSync } from "node:fs";
import { resolve } from "node:path";
import { expect, type Locator, type Page } from "@playwright/test";
import type { SettingsPage } from "../src/settingsPlace";
// Direct Matrix API calls against the lab homeserver, for arranging test situations that
// the app itself cannot create yet.

export const LAB = process.env.SMALTINO_LAB_URL ?? "http://localhost:38008";

/**
 * A suffix for the names a test registers. Tests run side by side, in several workers and
 * against the same server, so the time alone is not unique.
 */
/** Whether the lab server says, in `/versions`, that it takes the unstable feature `name`. */
export async function advertises(name: string): Promise<boolean> {
  const response = await fetch(`${LAB}/_matrix/client/versions`);
  const body = (await response.json()) as { unstable_features?: Record<string, boolean> };
  return body.unstable_features?.[name] === true;
}

export function runId(): string {
  return Date.now().toString(36) + Math.random().toString(36).slice(2, 6);
}

export interface User {
  name: string;
  password: string;
  userId: string;
}

async function call<T>(method: string, path: string, body?: unknown, token?: string): Promise<T> {
  const response = await fetch(`${LAB}/_matrix/client/v3${path}`, {
    method,
    headers: { "Content-Type": "application/json", ...(token ? { Authorization: `Bearer ${token}` } : {}) },
    body: body === undefined ? undefined : JSON.stringify(body),
  }).catch(() => {
    throw new Error(`lab homeserver not reachable at ${LAB}: run scripts/lab.sh start`);
  });
  if (!response.ok) throw new Error(`${method} ${path}: ${response.status} ${await response.text()}`);
  return (await response.json()) as T;
}

/**
 * Makes an account, with no device. (It has not agreed to the community rules, which the web
 * app does not ask for: only the store builds do.)
 */
export async function register(name: string): Promise<User> {
  const password = `${name}-secret`;
  const { user_id } = await call<{ user_id: string }>("POST", "/register", {
    username: name,
    password,
    inhibit_login: true,
    auth: { type: "m.login.dummy" },
  });
  return { name, password, userId: user_id };
}

/** Signs in over the API as a separate, keyless device and returns its access token. */
/**
 * The lab asaroton that signs in through OAuth 2.0 too, and so by QR code
 * (scripts/lab-oauth.sh); undefined where it is not running, and its tests are skipped.
 */
export const OAUTH_LAB = process.env.SMALTINO_OAUTH_LAB_URL;

/** Makes an account on the OAuth lab. */
export async function registerOnOauthLab(name: string): Promise<User> {
  const password = `${name}-secret`;
  const response = await fetch(`${OAUTH_LAB}/_matrix/client/v3/register`, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ username: name, password, inhibit_login: true, auth: { type: "m.login.dummy" } }),
  });
  if (!response.ok) throw new Error(`register on the OAuth lab: ${response.status} ${await response.text()}`);
  const { user_id } = (await response.json()) as { user_id: string };
  return { name, password, userId: user_id };
}

export async function apiToken(user: User): Promise<string> {
  const { access_token } = await call<{ access_token: string }>("POST", "/login", {
    type: "m.login.password",
    identifier: { type: "m.id.user", user: user.name },
    password: user.password,
  });
  return access_token;
}

export async function createEncryptedRoom(token: string, name: string, invite: User[]): Promise<string> {
  const { room_id } = await call<{ room_id: string }>(
    "POST",
    "/createRoom",
    {
      name,
      preset: "private_chat",
      invite: invite.map((u) => u.userId),
      initial_state: [{ type: "m.room.encryption", state_key: "", content: { algorithm: "m.megolm.v1.aes-sha2" } }],
    },
    token,
  );
  return room_id;
}

/** The newest events of a room exactly as the server stores them. */
/** A room that anyone may find and join, listed by the server under `alias` (its local part). Returns its ID. */
export async function createPublicRoom(token: string, name: string, alias: string, topic: string): Promise<string> {
  const response = await fetch(`${LAB}/_matrix/client/v3/createRoom`, {
    method: "POST",
    headers: { authorization: `Bearer ${token}`, "content-type": "application/json" },
    body: JSON.stringify({ name, topic, room_alias_name: alias, preset: "public_chat", visibility: "public" }),
  });
  if (!response.ok) throw new Error(`createRoom: ${response.status} ${await response.text()}`);
  return ((await response.json()) as { room_id: string }).room_id;
}

/** A room without encryption: the files sent in it lie on the server as they were sent. Returns its ID. */
export async function createPlainRoom(token: string, name: string, invite: User[] = []): Promise<string> {
  const { room_id } = await call<{ room_id: string }>("POST", "/createRoom", { name, preset: "private_chat", invite: invite.map((u) => u.userId) }, token);
  return room_id;
}

/** The bytes of a file on the lab server, by its `mxc://` address. */
export async function downloadMedia(token: string, mxc: string): Promise<Buffer> {
  const response = await fetch(`${LAB}/_matrix/client/v1/media/download/${mxc.replace(/^mxc:\/\//, "")}`, {
    headers: { authorization: `Bearer ${token}` },
  });
  if (!response.ok) throw new Error(`download ${mxc}: ${response.status} ${await response.text()}`);
  return Buffer.from(await response.arrayBuffer());
}

/** A room on room version 11, with people invited: one an upgrade has a newer version for. */
export async function createOldRoom(token: string, name: string, invite: User[]): Promise<string> {
  const response = await fetch(`${LAB}/_matrix/client/v3/createRoom`, {
    method: "POST",
    headers: { authorization: `Bearer ${token}`, "content-type": "application/json" },
    body: JSON.stringify({ name, preset: "private_chat", room_version: "11", invite: invite.map((u) => u.userId) }),
  });
  if (!response.ok) throw new Error(`createRoom: ${response.status} ${await response.text()}`);
  return ((await response.json()) as { room_id: string }).room_id;
}

/** A room that anyone may ask to join (join rule `knock`), at `#alias:server`. */
export async function createAskingRoom(token: string, name: string, alias: string): Promise<string> {
  const response = await fetch(`${LAB}/_matrix/client/v3/createRoom`, {
    method: "POST",
    headers: { authorization: `Bearer ${token}`, "content-type": "application/json" },
    body: JSON.stringify({
      name,
      room_alias_name: alias,
      preset: "private_chat",
      initial_state: [{ type: "m.room.join_rules", state_key: "", content: { join_rule: "knock" } }],
    }),
  });
  if (!response.ok) throw new Error(`createRoom: ${response.status} ${await response.text()}`);
  return ((await response.json()) as { room_id: string }).room_id;
}

/**
 * Whether the server's list of public rooms has one whose name holds `sought`. The lab's
 * Synapse keeps no such list (it answers with none, whatever is made public), so what
 * depends on the list is only tested where there is one.
 */
export async function listsPublicRoom(token: string, sought: string): Promise<boolean> {
  for (let attempt = 0; attempt < 10; attempt++) {
    const response = await fetch(`${LAB}/_matrix/client/v3/publicRooms`, {
      method: "POST",
      headers: { authorization: `Bearer ${token}`, "content-type": "application/json" },
      body: JSON.stringify({ limit: 5, filter: { generic_search_term: sought } }),
    });
    if (response.ok && ((await response.json()) as { chunk: unknown[] }).chunk.length > 0) return true;
    await new Promise((done) => setTimeout(done, 300));
  }
  return false;
}

/**
 * A space that anyone may join, under `alias` (its local part), which holds the rooms
 * `children` (their IDs), which are on `server`: a room's ID no longer says. Returns its ID.
 */
export async function createSpace(token: string, name: string, alias: string, children: string[], server: string): Promise<string> {
  const headers = { authorization: `Bearer ${token}`, "content-type": "application/json" };
  const made = await fetch(`${LAB}/_matrix/client/v3/createRoom`, {
    method: "POST",
    headers,
    body: JSON.stringify({ name, room_alias_name: alias, preset: "public_chat", creation_content: { type: "m.space" } }),
  });
  if (!made.ok) throw new Error(`createRoom (space): ${made.status} ${await made.text()}`);
  const space = ((await made.json()) as { room_id: string }).room_id;
  for (const child of children) {
    const put = await fetch(`${LAB}/_matrix/client/v3/rooms/${encodeURIComponent(space)}/state/m.space.child/${encodeURIComponent(child)}`, {
      method: "PUT",
      headers,
      body: JSON.stringify({ via: [server] }),
    });
    if (!put.ok) throw new Error(`m.space.child: ${put.status} ${await put.text()}`);
  }
  return space;
}

export async function rawEvents(token: string, roomId: string): Promise<{ type: string; content: Record<string, unknown> }[]> {
  const { chunk } = await call<{ chunk: { type: string; content: Record<string, unknown> }[] }>(
    "GET",
    `/rooms/${encodeURIComponent(roomId)}/messages?dir=b&limit=50`,
    undefined,
    token,
  );
  return chunk;
}

/** Joins a room the user was invited to, over the API. */
export async function joinRoom(token: string, roomId: string): Promise<void> {
  await call("POST", `/join/${encodeURIComponent(roomId)}`, {}, token);
}

/** Leaves a room, or declines an invitation to it, over the API. */
export async function leaveRoom(token: string, roomId: string): Promise<void> {
  await call("POST", `/rooms/${encodeURIComponent(roomId)}/leave`, {}, token);
}

/** Invites `user` to a room, over the API, as whoever `token` belongs to. */
export async function inviteToRoom(token: string, roomId: string, user: User): Promise<void> {
  await call("POST", `/rooms/${encodeURIComponent(roomId)}/invite`, { user_id: user.userId }, token);
}

/** Tells a room, over the API, that `user` (whom `token` belongs to) is typing for a minute, or has stopped. */
export async function setTyping(token: string, roomId: string, user: User, typing: boolean): Promise<void> {
  const path = `/rooms/${encodeURIComponent(roomId)}/typing/${encodeURIComponent(user.userId)}`;
  await call("PUT", path, typing ? { typing: true, timeout: 60_000 } : { typing: false }, token);
}

/** Bans `user` from a room, over the API, saying why where `reason` is given. */
export async function banFromRoom(token: string, roomId: string, user: User, reason?: string): Promise<void> {
  await call("POST", `/rooms/${encodeURIComponent(roomId)}/ban`, { user_id: user.userId, reason }, token);
}

/**
 * Gives a room the address `#alias:server`, on the server of the user `token` belongs to
 * (`userId`), as another client would: the alias made, then named the room's own. Returns
 * the address.
 */
export async function setRoomAddress(token: string, userId: string, roomId: string, alias: string): Promise<string> {
  const address = `#${alias}:${userId.slice(userId.indexOf(":") + 1)}`;
  await call("PUT", `/directory/room/${encodeURIComponent(address)}`, { room_id: roomId }, token);
  await call("PUT", `/rooms/${encodeURIComponent(roomId)}/state/m.room.canonical_alias/`, { alias: address }, token);
  return address;
}

/** Lifts the ban of `user` from a room, over the API. */
export async function unbanFromRoom(token: string, roomId: string, user: User): Promise<void> {
  await call("POST", `/rooms/${encodeURIComponent(roomId)}/unban`, { user_id: user.userId }, token);
}

/** What the account keeps under `type` at the server, as another device of its own reads it; undefined where nothing. */
export async function accountData(token: string, userId: string, type: string): Promise<Record<string, unknown> | undefined> {
  const path = `/user/${encodeURIComponent(userId)}/account_data/${encodeURIComponent(type)}`;
  return call<Record<string, unknown>>("GET", path, undefined, token).catch(() => undefined);
}

/** Has the account keep `content` under `type`, as another device of its own would. */
export async function setAccountData(token: string, userId: string, type: string, content: Record<string, unknown>): Promise<void> {
  await call("PUT", `/user/${encodeURIComponent(userId)}/account_data/${encodeURIComponent(type)}`, content, token);
}

/** The tags the account has on a room at the server, by name. */
export async function roomTags(token: string, userId: string, roomId: string): Promise<string[]> {
  const path = `/user/${encodeURIComponent(userId)}/rooms/${encodeURIComponent(roomId)}/tags`;
  return Object.keys((await call<{ tags: Record<string, unknown> }>("GET", path, undefined, token)).tags).sort();
}

export async function joinedRooms(token: string): Promise<string[]> {
  return (await call<{ joined_rooms: string[] }>("GET", "/joined_rooms", undefined, token)).joined_rooms;
}

/** How many of a room's message keys are in the account's server-side backup. */
export async function backedUpSessions(token: string, roomId: string): Promise<number> {
  const { version } = await call<{ version?: string }>("GET", "/room_keys/version", undefined, token);
  if (!version) return 0;
  const path = `/room_keys/keys/${encodeURIComponent(roomId)}?version=${encodeURIComponent(version)}`;
  const { sessions } = await call<{ sessions?: Record<string, unknown> }>("GET", path, undefined, token);
  return Object.keys(sessions ?? {}).length;
}

/**
 * Whether the server under test has this bug, reported and not fixed yet. `scripts/lab.sh`
 * keeps the list per server; a check skipped for it counts again once the issue is closed.
 */
export function knownIssue(issue: string): boolean {
  const known = (process.env.SMALTINO_KNOWN_ISSUES ?? "").split(",").some((i) => i.trim() === issue);
  if (known) console.log(`SKIPPED a check because of ${issue}`);
  return known;
}

/** Puts an event into a room as it is, the way another client would: not encrypted. */
export async function sendRaw(token: string, roomId: string, content: Record<string, unknown>, type = "m.room.message"): Promise<string> {
  const path = `/rooms/${encodeURIComponent(roomId)}/send/${type}/raw-${runId()}`;
  return ((await call("PUT", path, content, token)) as { event_id: string }).event_id;
}

/** Deletes a message, as another of the user's devices would. */
export async function redact(token: string, roomId: string, eventId: string): Promise<void> {
  await call("PUT", `/rooms/${encodeURIComponent(roomId)}/redact/${encodeURIComponent(eventId)}/${runId()}`, {}, token);
}

/** Puts state of any type in a room, as another client could. */
export async function sendState(
  token: string,
  roomId: string,
  type: string,
  key: string,
  content: Record<string, unknown>,
): Promise<string> {
  const path = `/rooms/${encodeURIComponent(roomId)}/state/${encodeURIComponent(type)}/${encodeURIComponent(key)}`;
  return ((await call("PUT", path, content, token)) as { event_id: string }).event_id;
}

/** State of a room as the server has it now; undefined where there is none. */
export async function roomState(token: string, roomId: string, type: string, key = ""): Promise<Record<string, unknown> | undefined> {
  const path = `/rooms/${encodeURIComponent(roomId)}/state/${encodeURIComponent(type)}/${encodeURIComponent(key)}`;
  return call<Record<string, unknown>>("GET", path, undefined, token).catch(() => undefined);
}

/**
 * Opens what the room list's "+" starts: one of the entries of its menu. (Not an API
 * call: a step every test that starts a conversation takes the same way.)
 */
export async function startNew(page: Page, what: "Chat with someone" | "New room" | "New space" | "Join a room"): Promise<void> {
  await page.getByRole("button", { name: "New chat, room or space" }).click();
  await page.getByRole("menuitem", { name: what }).click();
}

/** What the settings' pages are called, in English, by the names of their own they have in the app. */
export const SUBJECTS: Record<SettingsPage, string> = {
  account: "Account",
  devices: "Devices",
  security: "Security",
  notifications: "Notifications",
  privacy: "Privacy",
  conversations: "Conversations",
  appearance: "Appearance",
  language: "Language",
  about: "About and help",
};

/** The settings, whatever is open in them: the list of subjects, a page, or both beside each other. */
export function settingsDialog(page: Page): Locator {
  return page.locator("dialog.settings");
}

/** The page of the settings that is open, or that of `subject`. */
export function settingsPage(page: Page, subject?: SettingsPage): Locator {
  return settingsDialog(page).locator(subject ? `.settings-page[data-page="${subject}"]` : ".settings-page");
}

/**
 * Opens the settings, at the page of `subject`, and resolves to that page; without one at the
 * list, and resolves to the whole. From wherever one is, the settings open or not, on a wide
 * window and on a narrow one, and in any language.
 */
export async function openSettings(page: Page, subject?: SettingsPage): Promise<Locator> {
  const settings = settingsDialog(page);
  // (Again where they were just opening by themselves, over the button: as after a new start, with
  // their place in the page's address.)
  await expect(async () => {
    if (!(await settings.isVisible())) await page.locator("button.me").click({ timeout: 2000 });
    await expect(settings).toBeVisible({ timeout: 2000 });
  }).toPass();
  const list = settings.locator(".settings-list");
  await expect(list.or(settings.locator(".settings-page")).first()).toBeVisible();
  // (On a narrow window the page that is open stands over the list.)
  if (!(await list.isVisible())) await settings.locator("header .dialog-back").click();
  if (!subject) return settings;
  await list.getByTestId(`settings-${subject}`).click();
  const opened = settingsPage(page, subject);
  await expect(opened).toBeVisible();
  return opened;
}

/**
 * Signs out at the foot of the settings' list, where Android and iOS have it too. It is always
 * asked first, and answered with signing out, also where that costs encrypted messages.
 */
export async function signOut(page: Page): Promise<void> {
  const settings = await openSettings(page);
  await settings.getByRole("button", { name: "Sign out", exact: true }).click();
  await page.getByRole("alertdialog").getByRole("button", { name: /^Sign out( anyway)?$/ }).click();
}

/**
 * Opens the room's info beside the conversation, where inviting, the link, leaving and the
 * rest are; and one of the pages behind it if `part` names one. Resolves to the panel as it
 * is then called. (It must not be open yet: the room's name, the way to it, opens and closes it.)
 */
export async function roomInfo(page: Page, part?: "People" | "Files" | "Polls" | "Settings" | "Roles" | "Threads"): Promise<Locator> {
  await page.locator(".room > header .title-button").click();
  const info = page.getByRole("complementary", { name: "Room info" });
  if (!part) return info;
  // (The settings are on two pages, as Element X has them, each called by what it is of.)
  const called = part === "Settings" ? "Security & privacy" : part === "Roles" ? "Roles & permissions" : part;
  await info.getByRole("button", { name: new RegExp(`^${called}`) }).click();
  return page.getByRole("complementary", { name: called });
}

/** The files listed in `list`, one of the lists of the room's files: its items but for the months' names. */
export function filesIn(list: Locator): Locator {
  return list.getByRole("listitem").filter({ hasNot: list.page().getByRole("heading") });
}

/**
 * The newest mail the lab server sent to `address`, as text, once it is there: the lab
 * asaroton writes each mail to a file (`scripts/lab.sh mail`); Synapse sends none.
 */
export async function mailTo(address: string): Promise<string> {
  const folder = process.env.SMALTINO_LAB_MAIL || resolve("../.lab/mail");
  const started = Date.now();
  for (;;) {
    const names = existsSync(folder) ? readdirSync(folder).sort().reverse() : [];
    for (const name of names) {
      const text = readFileSync(`${folder}/${name}`, "utf8");
      if (text.split(/\r?\n/).includes(`To: ${address}`)) {
        // Quoted-printable undone.
        return text.replace(/=\r?\n/g, "").replace(/=([0-9A-F]{2})/g, (_, hex: string) => String.fromCharCode(parseInt(hex, 16)));
      }
    }
    if (Date.now() - started > 20_000) throw new Error(`no mail to ${address} in ${folder}`);
    await new Promise((done) => setTimeout(done, 100));
  }
}

/** The code in a lab mail. */
export function codeFrom(mail: string): string {
  const found = /The code is: (\d+)/.exec(mail);
  if (!found) throw new Error(`no code in the mail: ${mail}`);
  return found[1]!;
}
