import { execFile, spawnSync } from "node:child_process";
import { readFileSync, statSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import type { AddressInfo } from "node:net";
import { basename, resolve } from "node:path";
import { promisify } from "node:util";
import { inflateSync } from "node:zlib";
import { type Browser, type BrowserContextOptions, chromium, type ConsoleMessage, expect, type Locator, type Page, type Route, test } from "@playwright/test";
import { ACCENTS, THEMES } from "../src/themes";
import {
  accountData,
  apiToken,
  backedUpSessions,
  banFromRoom,
  codeFrom,
  countsWhatCameBeforeASignIn,
  createAskingRoom,
  createEncryptedRoom,
  createOldRoom,
  createPlainRoom,
  createPublicRoom,
  createSpace,
  downloadMedia,
  inviteToRoom,
  joinedRooms,
  joinRoom,
  knownIssue,
  LAB,
  mailTo,
  OAUTH_LAB,
  registerOnOauthLab,
  listsPublicRoom,
  rawEvents,
  advertises,
  register,
  roomInfo,
  runId,
  sendRaw,
  sendState,
  setAccountData,
  setRoomAddress,
  signOut,
  startNew,
  unbanFromRoom,
  type User,
} from "./lab";

/** A small picture, 64 by 48 pixels; the tests run from web/. */
const PICTURE = resolve("../tests/fixtures/picture.png");
/** A sticker, 96 by 96 pixels: clear, with an orange disc (230, 120, 20) 56 across in its middle. */
const STICKER = resolve("../tests/fixtures/sticker.png");
/** A big one, 1600 by 1200 pixels. */
const WALL = resolve("../tests/fixtures/wall.png");
/** One second of video, 160 by 120 pixels, with sound; and one second of a tone. */
const CLIP = resolve("../tests/fixtures/clip.webm");
const TONE = resolve("../tests/fixtures/tone.ogg");

// Every page a test opens is watched: an error nobody caught, or the "Something went wrong"
// screen, fails the test that caused it, whatever else that test was looking at.
const opened: Page[] = [];
const pageErrors: string[] = [];

// Something blocked by the published site's policy can fail without anything on the screen
// saying so. Watch too for a room list whose data did not match what the core said changed.
function checkConsole(message: ConsoleMessage) {
  const text = message.text();
  if (text.includes("Content Security Policy") || text.includes("did not fit what changed")) pageErrors.push(text);
}

/** A page in a browser profile of its own, or a further tab of the profile of `sibling`. */
async function openPage(browser: Browser, sibling?: Page, options?: BrowserContextOptions): Promise<Page> {
  // Without the small movements the app makes where the user has not asked to be spared
  // them (a picture that grows as it opens): the tests measure where things are, at once.
  const context = sibling ? sibling.context() : await browser.newContext({ reducedMotion: "reduce", ...options });
  // Nothing from OpenStreetMap: its rules forbid tiles fetched by machines (the app takes
  // them from the test server; this is for whatever would slip through).
  if (!sibling) await context.route(/openstreetmap\.org/, (route) => route.abort());
  const page = await context.newPage();
  page.on("pageerror", (error) => pageErrors.push(error.message));
  page.on("console", checkConsole);
  opened.push(page);
  return page;
}

/**
 * Lets the page read the clipboard, and write it. (Playwright's WebKit has no permission to
 * write it: there, as in Safari, a click is enough.)
 */
async function allowClipboard(page: Page): Promise<void> {
  const webkit = page.context().browser()?.browserType().name() === "webkit";
  await page.context().grantPermissions(webkit ? ["clipboard-read"] : ["clipboard-read", "clipboard-write"]);
}

test.afterEach(async ({}, testInfo) => {
  const pages = opened.splice(0);
  for (const page of pages) {
    if (!page.isClosed()) await expect(page.getByRole("heading", { name: "Something went wrong" })).toHaveCount(0);
  }
  expect(pageErrors.splice(0)).toEqual([]);
  // A test that passed is done with its browsers; a failed one keeps them for the
  // screenshots and the trace that are taken afterwards.
  if (testInfo.status === testInfo.expectedStatus) {
    // On closing, Playwright takes a temporary WebKit screenshot using its own inline style.
    // All app assertions are complete. Keep that teardown out of the next test's console.
    for (const page of pages) page.off("console", checkConsole);
    for (const page of pages) if (!page.isClosed()) await page.context().close();
  }
});

/**
 * Opens the app where nobody is signed in: at the form for signing in, whose first field
 * is called `server` in the language the page speaks.
 */
async function openSignInForm(page: Page, server = "Server") {
  await page.goto("/");
  // Chromium drops what it is loading when a network interface comes or goes, which Docker
  // does on this machine whenever another test suite starts a container. Once more, then.
  await page.getByLabel(server).waitFor({ timeout: 15_000 }).catch(() => page.reload());
}

async function signIn(page: Page, user: User) {
  await openSignInForm(page);
  await page.getByLabel("Server").fill(LAB);
  await page.getByLabel("Username").fill(user.name);
  await page.getByLabel("Password").fill(user.password);
  await page.getByRole("button", { name: "Sign in" }).click();
  await expect(page.getByRole("navigation", { name: "Rooms" })).toBeVisible();
}

function composer(page: Page) {
  return page.getByRole("textbox", { name: "Message" });
}

/** Opens the picker by the message box, at its stickers. */
async function openStickers(page: Page) {
  await page.getByRole("button", { name: "Emoji", exact: true }).click();
  await page.getByRole("dialog", { name: "Emoji, GIFs and stickers" }).getByRole("tab", { name: "Stickers" }).click();
}

function messages(page: Page) {
  return page.getByRole("list", { name: "Messages" });
}

/**
 * The line over the messages that says older ones are on their way, or did not come
 * (RoomView.tsx, HistoryStatus): beside their list, not in it.
 */
function historyLine(page: Page) {
  return page.locator(".messages > .timeline > .history-status");
}

/** What is said for a moment over the foot of a conversation ("Link copied."): a toast. */
/**
 * Forwards to the conversations named, in the dialog a forward opens (SendTo.tsx): each one
 * ticked, then the button that says how many.
 */
async function forwardTo(page: Page, ...names: string[]) {
  const dialog = page.getByRole("dialog", { name: "Forward to" });
  for (const name of names) await dialog.getByRole("checkbox", { name, exact: true }).check();
  const many = names.length === 1 ? "Forward to 1 conversation" : `Forward to ${names.length} conversations`;
  await dialog.getByRole("button", { name: many }).click();
}

function toast(page: Page) {
  return page.getByRole("status").and(page.locator(".toast"));
}

async function expandSection(page: Page, name: string) {
  const button = page.getByRole("navigation", { name: "Rooms" }).getByRole("heading", { name: new RegExp(`^${name}\\b`) }).getByRole("button");
  await expect(button).toBeVisible();
  if (await button.getAttribute("aria-expanded") === "false") await button.click();
}

const conversationFilters = ["All conversations", "Unread", "DMs", "Favourites", "Rooms", "Mentions"] as const;

function filterButton(page: Page) {
  return page.locator(".conversation-filters").getByRole("button");
}

async function chooseFilter(page: Page, name: typeof conversationFilters[number]) {
  const button = filterButton(page);
  await button.click();
  const menu = page.getByRole("menu", { name: "Conversation filters" });
  await menu.getByRole("menuitemradio", { name, exact: true }).click();
  await expect(button).toHaveAccessibleName(name);
}

/** The entry of a conversation in the room list. */
function row(page: Page, name: string | RegExp) {
  // The row itself, not the dots beside it that lead to what can be done about the room.
  return page.getByRole("navigation", { name: "Rooms" }).locator("button.room-row").filter({ hasText: name });
}

/**
 * Opens the room `name` by its row, again until it is open: rooms just made, or just written
 * in, move in the list as the sync brings them, and a click in that moment met the row that
 * had come in its place (in WebKit, a few times in some hundreds of such clicks, 4 December
 * 2026).
 */
async function openRow(page: Page, name: string | RegExp) {
  await expect(async () => {
    await row(page, name).click();
    await expect(page.locator(".room > header").getByRole("heading", { name })).toBeVisible({ timeout: 2000 });
  }).toPass();
}

async function say(page: Page, text: string) {
  await composer(page).fill(text);
  await composer(page).press("Enter");
}

function localDatabases(page: Page): Promise<string[]> {
  return page.evaluate(async () => (await indexedDB.databases()).map((d) => d.name ?? ""));
}

/**
 * The names of the leases written in the browser's key stores: the SDK's locks between the
 * processes that share a store, a page's core and the service worker. (Their contents are
 * encrypted; the names are not.)
 */
function keyStoreLeases(page: Page): Promise<string[]> {
  return page.evaluate(async () => {
    const leases: string[] = [];
    for (const { name } of await indexedDB.databases()) {
      if (!name?.endsWith("::matrix-sdk-crypto")) continue;
      const db = await new Promise<IDBDatabase>((resolve, reject) => {
        const opening = indexedDB.open(name);
        opening.onsuccess = () => resolve(opening.result);
        opening.onerror = () => reject(opening.error);
      });
      try {
        if (!db.objectStoreNames.contains("lease_locks")) continue;
        const keys = await new Promise<IDBValidKey[]>((resolve, reject) => {
          const reading = db.transaction("lease_locks", "readonly").objectStore("lease_locks").getAllKeys();
          reading.onsuccess = () => resolve(reading.result);
          reading.onerror = () => reject(reading.error);
        });
        leases.push(...keys.map(String));
      } finally {
        db.close();
      }
    }
    return leases;
  });
}

test("two people find each other, talk encrypted, and manage rooms", async ({ browser }) => {
  // (The longest story of all; started with the check's heaviest moment, 45 seconds were
  // not always enough.)
  test.setTimeout(90_000);
  const run = runId();
  const alice = await register(`alice${run}`);
  const bob = await register(`bob${run}`);

  const a = await openPage(browser);
  const b = await openPage(browser);
  await signIn(a, alice);
  await signIn(b, bob);

  // The tab has its icon.
  for (const icon of await a.locator('link[rel~="icon"], link[rel="apple-touch-icon"]').all()) {
    const address = await icon.getAttribute("href");
    expect((await a.request.get(address!)).ok(), `${address} is served`).toBe(true);
  }
  expect(await a.locator('link[rel~="icon"]').count()).toBe(2);

  // Alice starts a conversation with Bob by his address.
  await startNew(a, "Chat with someone");
  await a.getByLabel("Who do you want to talk to?").fill(bob.userId);
  await a.getByRole("button", { name: bob.userId }).click();
  await expect(composer(a)).toBeEnabled();
  // (Encrypted: the lock before the room's name says so.)
  await expect(a.locator(".room > header").getByRole("button", { name: "Encrypted", exact: true })).toBeVisible();

  // Bob sees who is inviting him, and accepts.
  await expandSection(b, "Invites");
  await row(b, /Invitation from/).click();
  await expect(b.getByText(`${alice.name} invited you to talk.`)).toBeVisible();
  await b.getByRole("button", { name: "Accept" }).click();
  await expect(composer(b)).toBeEnabled();
  await expect(b.locator(".room > header").getByRole("button", { name: "Encrypted", exact: true })).toBeVisible();

  // Alice writes; Bob reads it; Bob answers; Alice reads that.
  await expect(messages(a).getByText(`${bob.name} joined`)).toBeVisible();
  await say(a, "hello from alice");
  await expect(messages(b).getByText("hello from alice")).toBeVisible();
  await say(b, "hello from bob");
  await expect(messages(a).getByText("hello from bob")).toBeVisible();
  // Bob opened the room in the instant he joined it; nothing may show twice because of that.
  await expect(messages(b).getByText("hello from bob")).toHaveCount(1);
  await expect(messages(b).getByText(`${bob.name} joined`)).toHaveCount(1);

  // The server only ever saw ciphertext.
  const aliceToken = await apiToken(alice);
  const [directChat] = await joinedRooms(aliceToken);
  const stored = await rawEvents(aliceToken, directChat!);
  expect(stored.filter((e) => e.type === "m.room.encrypted")).toHaveLength(2);
  expect(stored.filter((e) => e.type === "m.room.message")).toHaveLength(0);
  expect(JSON.stringify(stored)).not.toContain("hello from");

  // The room list previews the latest message, decrypted.
  await expect(row(a, bob.name)).toContainText("hello from bob");
  // Under the room's name, and beginning where the name begins: a short line of it stood
  // in the middle of the row once, when a card elsewhere was called the same and its
  // centring reached this line.
  const begins = await row(a, bob.name).evaluate((line) => {
    const left = (inside: Element) => {
      const words = document.createRange();
      words.selectNodeContents(inside);
      return words.getBoundingClientRect().left;
    };
    return [left(line.querySelector(".list-row-headline")!), left(line.querySelector(".list-row-supporting")!)];
  });
  expect(Math.abs(begins[0]! - begins[1]!)).toBeLessThan(1);

  // Bob reloads: no sign-in form, same device, history still readable from the local store.
  expect((await localDatabases(b)).some((name) => name.startsWith("smaltino-"))).toBe(true);
  await b.reload();
  await expect(b.getByRole("navigation", { name: "Rooms" })).toBeVisible();
  await expect(b.getByLabel("Password")).toHaveCount(0);
  // He is back in the conversation he had open, without picking it again.
  await expect(b.getByRole("heading", { name: alice.name })).toBeVisible();
  await expect(row(b, alice.name)).toHaveAttribute("aria-current", "page");
  await expect(messages(b).getByText("hello from alice")).toBeVisible();
  await expect(messages(b).getByText("hello from bob")).toBeVisible();

  // And new messages keep arriving after the reload.
  await say(a, "welcome back");
  await expect(messages(b).getByText("welcome back")).toBeVisible();

  // In a conversation of two the name leads to its info as a room's does: the two of them among its people, and no settings, which a room of more has.
  await b.locator(".room > header").getByRole("button", { name: alice.name }).click();
  const bobsInfo = b.getByRole("complementary", { name: "Room info" });
  await expect(bobsInfo.getByRole("button", { name: /^People \(2\)/ })).toBeVisible();
  await expect(bobsInfo.getByRole("button", { name: /^Settings/ })).toHaveCount(0);
  await bobsInfo.getByRole("button", { name: "Close" }).click();
  await expect(bobsInfo).toHaveCount(0);

  // Alice creates a room and invites Bob while doing so. Bob declines.
  const roomName = `Glass ${run}`;
  await startNew(a, "New room");
  await a.getByLabel("Room name").fill(roomName);
  await a.getByLabel("Invite someone (optional)").fill(bob.userId);
  await a.getByRole("button", { name: bob.userId }).click();
  await expect(a.getByRole("list", { name: "Invited" })).toContainText(bob.name);
  await a.getByRole("button", { name: "Create room" }).click();
  await expect(a.getByRole("heading", { name: roomName })).toBeVisible();
  await expect(a.getByText("Only you")).toBeVisible();

  // Hopping between rooms closes each one while its first requests are still under way.
  for (let hop = 0; hop < 5; hop++) {
    await row(a, bob.name).click();
    await row(a, roomName).click();
  }
  await expect(a.getByRole("heading", { name: roomName })).toBeVisible();
  await expect(composer(a)).toBeEnabled();

  await expandSection(b, "Invites");
  await row(b, roomName).click();
  await expect(b.getByText(`${alice.name} invited you to ${roomName}.`)).toBeVisible();
  await b.getByRole("button", { name: "Decline", exact: true }).click();
  await expect(row(b, roomName)).toHaveCount(0);

  // Alice invites him again from inside the room, from its info; this time he joins.
  await (await roomInfo(a)).getByRole("button", { name: "Invite", exact: true }).click();
  await a.getByLabel("Who do you want to invite?").fill(bob.userId);
  await a.getByRole("button", { name: bob.userId }).click();
  await expect(toast(a)).toContainText(`Invited ${bob.name}.`);
  // Said for a moment, and gone by itself.
  await expect(a.getByRole("status").filter({ hasText: `Invited ${bob.name}.` })).toHaveCount(0, { timeout: 10_000 });
  await expandSection(b, "Invites");
  await row(b, roomName).click();
  await b.getByRole("button", { name: "Accept" }).click();
  await expect(composer(b)).toBeEnabled();
  await expect(a.getByText("2 people")).toBeVisible();

  // Bob leaves the room again: it goes from his list, and Alice sees him go.
  await (await roomInfo(b)).getByRole("button", { name: "Leave room" }).click();
  await b.getByRole("alertdialog").getByRole("button", { name: "Leave" }).click();
  await expect(row(b, roomName)).toHaveCount(0);
  await expect(messages(a).getByText(`${bob.name} left`)).toBeVisible();
  await expect(a.getByText("Only you")).toBeVisible();

  // Signing out returns to the form and removes the device's local databases.
  await signOut(b);
  await expect(b.getByLabel("Password")).toBeVisible();
  await expect.poll(() => localDatabases(b)).toEqual([]);
});

// Opening a room in the instant of joining it used to show events twice: matrix-sdk-ui 0.19.1
// applied an update a second time when it arrived while the timeline was being built (see
// vendor/README.md). Invitations that are already waiting at sign-in set that up reliably.
test("joining a room that was waiting at sign-in shows every event once", async ({ browser }) => {
  const run = runId();
  const ada = await register(`ada${run}`);
  const grace = await register(`grace${run}`);
  const adaToken = await apiToken(ada);
  await createEncryptedRoom(adaToken, "Mosaic workshop", [grace]);
  await createEncryptedRoom(adaToken, "Kiln schedule", [grace]);

  const a = await openPage(browser);
  const g = await openPage(browser);
  await signIn(a, ada);
  await signIn(g, grace);
  await expandSection(g, "Invites");
  await row(g, "Mosaic workshop").click();
  await g.getByRole("button", { name: "Accept" }).click();
  await expect(composer(g)).toBeEnabled();
  await row(a, "Mosaic workshop").click();

  const lines: [Page, string][] = [
    [a, "the glass arrived"],
    [a, "three sheets, all intact"],
    [g, "then we finish the border"],
  ];
  for (const [page, text] of lines) {
    await say(page, text);
    await expect(messages(a).getByText(text)).toBeVisible();
    await expect(messages(g).getByText(text)).toBeVisible();
  }
  for (const [, text] of lines) await expect(messages(g).getByText(text)).toHaveCount(1);
  await expect(messages(g).getByText(`${ada.name} joined`)).toHaveCount(1);
  await expect(messages(g).getByText(`${grace.name} joined`)).toHaveCount(1);
});

// A new account is asked to make a recovery key. A second sign-in to the same account starts
// out unverified and cannot read what was said before; the key fixes both.
// On a phone the attach panel is a sheet from below with the camera in it, as on Android: the
// browser opens it for a field that asks for a photo or a video to be taken; files as before.
// Its round buttons in the order of the spec (.lab/attach/spec.md), four to a row.
test("the attach panel offers the camera on a phone, in a sheet from below", async ({ browser }) => {
  const run = runId();
  const tom = await register(`tom${run}`);
  const context = await browser.newContext({ reducedMotion: "reduce", hasTouch: true, isMobile: true, viewport: { width: 400, height: 800 } });
  const page = await context.newPage();
  page.on("pageerror", (error) => pageErrors.push(error.message));
  opened.push(page);
  await signIn(page, tom);
  await startNew(page, "New room");
  await page.getByLabel("Room name").fill(`Snaps ${run}`);
  await page.getByRole("button", { name: "Create room" }).click();
  await expect(composer(page)).toBeEnabled();
  await page.getByRole("button", { name: "Attach" }).click();
  const panel = page.getByRole("dialog", { name: "Attach" });
  await expect(panel.getByRole("button")).toHaveText(["Gallery", "Camera", "Video", "File", "Poll", "Location", "Formatting"]);
  // A sheet: across the window, at its foot; four to a row.
  const sheet = (await panel.boundingBox())!;
  expect(sheet.x).toBe(0);
  expect(sheet.width).toBe(400);
  expect(Math.round(sheet.y + sheet.height)).toBe(800);
  const places = await Promise.all((await panel.getByRole("button").all()).map(async (one) => (await one.boundingBox())!));
  for (const one of places.slice(1, 4)) expect(Math.abs(one.y - places[0]!.y)).toBeLessThan(1);
  expect(places[4]!.y).toBeGreaterThan(places[0]!.y + places[0]!.height - 1);
  // A touch beside it puts it away.
  await page.mouse.click(200, 100);
  await expect(panel).toHaveCount(0);
  // A swipe down on it too.
  await page.getByRole("button", { name: "Attach" }).click();
  await expect(panel).toBeVisible();
  const at = (await panel.boundingBox())!;
  const touch = await page.context().newCDPSession(page);
  const finger = async (type: "touchStart" | "touchMove" | "touchEnd", y: number) =>
    touch.send("Input.dispatchTouchEvent", { type, touchPoints: type === "touchEnd" ? [] : [{ x: 200, y }] });
  await finger("touchStart", at.y + 10);
  for (const step of [40, 80, 120, 160, 200]) await finger("touchMove", at.y + 10 + step);
  await finger("touchEnd", at.y + 210);
  await expect(panel).toHaveCount(0);

  await say(page, "What is in the kiln?");
  // Once the server has it: on its way, there is nothing to answer yet, and a right click
  // brings up no menu of the app's. (Against Synapse the click came while it was on its way.)
  const asked = messages(page).getByRole("listitem").filter({ hasText: "What is in the kiln?" });
  await expect(asked.getByRole("img", { name: "Sent" })).toBeVisible();
  await asked.locator(".text").click({ button: "right" });
  await page.getByRole("menuitem", { name: "Reply", exact: true }).click();
  await page.getByRole("button", { name: "Attach" }).click();
  await expect(panel.getByRole("button")).toHaveText(["Gallery", "Camera", "Video", "File", "Poll", "Location", "Formatting"]);
  const [chooser] = await Promise.all([page.waitForEvent("filechooser"), panel.getByRole("button", { name: "Camera" }).click()]);
  expect(await chooser.element().getAttribute("capture")).toBe("environment");
  expect(await chooser.element().getAttribute("accept")).toBe("image/*");
  await chooser.setFiles(PICTURE);
  await expect(page.getByRole("list", { name: "Files to send" })).toBeVisible();
  await expect(panel).toHaveCount(0);
});

// With a mouse and a keyboard, on a wide window, the attach panel stands by the plus: the focus
// goes into it, the arrows go from button to button, Escape puts it away and gives the focus
// back to the plus. Gallery asks the browser for photos and videos, File for any file; the
// camera is not offered (the browser could not take a photo). Formatting is switched on and
// off, and says which.
test("the attach panel stands by the plus on a wide window, and goes by the keyboard", async ({ browser }) => {
  const run = runId();
  const ida = await register(`ida${run}`);
  const page = await openPage(browser, undefined, { viewport: { width: 1200, height: 800 } });
  await signIn(page, ida);
  await startNew(page, "New room");
  await page.getByLabel("Room name").fill(`Panel ${run}`);
  await page.getByRole("button", { name: "Create room" }).click();
  await expect(composer(page)).toBeEnabled();
  const plus = page.getByRole("button", { name: "Attach" });
  await expect(plus).toHaveAttribute("aria-haspopup", "dialog");
  await expect(plus).toHaveAttribute("aria-expanded", "false");

  await plus.focus();
  await page.keyboard.press("Enter");
  const panel = page.getByRole("dialog", { name: "Attach" });
  await expect(panel.getByRole("button")).toHaveText(["Gallery", "File", "Poll", "Location", "Formatting"]);
  await expect(plus).toHaveAttribute("aria-expanded", "true");
  // By the plus: over it, its left edge in line with it; not across the window.
  const by = (await panel.boundingBox())!;
  const button = (await plus.boundingBox())!;
  expect(Math.abs(by.x - button.x)).toBeLessThan(2);
  expect(by.y + by.height).toBeLessThan(button.y + 1);
  expect(button.y - (by.y + by.height)).toBeLessThan(16);
  expect(by.width).toBeLessThan(600);
  // The focus in it, on its first button; the arrows go along a row and down a column.
  await expect(panel.getByRole("button", { name: "Gallery" })).toBeFocused();
  await page.keyboard.press("ArrowRight");
  await expect(panel.getByRole("button", { name: "File" })).toBeFocused();
  await page.keyboard.press("ArrowDown");
  await expect(panel.getByRole("button", { name: "Formatting" })).toBeFocused();
  await page.keyboard.press("ArrowUp");
  await expect(panel.getByRole("button", { name: "Gallery" })).toBeFocused();
  await page.keyboard.press("End");
  await expect(panel.getByRole("button", { name: "Formatting" })).toBeFocused();
  // Escape: away, and the focus back on the plus.
  await page.keyboard.press("Escape");
  await expect(panel).toHaveCount(0);
  await expect(plus).toBeFocused();
  await expect(plus).toHaveAttribute("aria-expanded", "false");

  // Gallery: photos and videos, several at once; File: any file.
  await plus.click();
  let [chooser] = await Promise.all([page.waitForEvent("filechooser"), panel.getByRole("button", { name: "Gallery" }).click()]);
  expect(await chooser.element().getAttribute("accept")).toBe("image/*,video/*");
  expect(chooser.isMultiple()).toBe(true);
  await chooser.setFiles(PICTURE);
  await expect(page.getByRole("list", { name: "Files to send" })).toBeVisible();
  await expect(panel).toHaveCount(0);
  await plus.click();
  [chooser] = await Promise.all([page.waitForEvent("filechooser"), panel.getByRole("button", { name: "File" }).click()]);
  expect(await chooser.element().getAttribute("accept")).toBe("");
  expect(chooser.isMultiple()).toBe(true);
  await chooser.setFiles(TONE);
  await expect(page.getByRole("list", { name: "Files to send" }).getByRole("listitem")).toHaveCount(2);

  // A click beside it puts it away.
  await plus.click();
  await expect(panel).toBeVisible();
  await page.mouse.click(900, 200);
  await expect(panel).toHaveCount(0);

  // Formatting: on, and the button says so; off again.
  await plus.click();
  await expect(panel.getByRole("button", { name: "Formatting" })).toHaveAttribute("aria-pressed", "false");
  await panel.getByRole("button", { name: "Formatting" }).click();
  await expect(page.getByRole("toolbar", { name: "Text formatting" })).toBeVisible();
  await plus.click();
  await expect(panel.getByRole("button", { name: "Formatting" })).toHaveAttribute("aria-pressed", "true");
  await panel.getByRole("button", { name: "Formatting" }).click();
  await expect(page.getByRole("toolbar", { name: "Text formatting" })).toHaveCount(0);
});

// An emoji that the device's own emoji font lacks is drawn all the same, from the font that
// comes with the app (scripts/emoji-font.py): as on a computer whose system is older than
// the emoji (🫪 is of Unicode 17; Ubuntu 24.04's Noto Color Emoji lacks it). Here a Chromium
// that knows no emoji font at all stands for one. The app's font is fetched only then. The
// picker offers what is drawn, and leaves out what is not (emojiDrawn.ts).
test("an emoji the device's own font lacks is drawn all the same", async ({ browserName, launchOptions }, testInfo) => {
  test.skip(browserName !== "chromium", "the device's fonts are left out through Chromium's fontconfig");
  const run = runId();
  const tom = await register(`tom${run}`);
  const fonts = testInfo.outputPath("fonts.conf");
  writeFileSync(
    fonts,
    `<?xml version="1.0"?><!DOCTYPE fontconfig SYSTEM "urn:fontconfig:fonts.dtd">
<fontconfig><dir>/usr/share/fonts/truetype/dejavu</dir><cachedir>${testInfo.outputPath("font-cache")}</cachedir></fontconfig>`,
  );
  const plain = await chromium.launch({ ...launchOptions, env: { ...process.env, FONTCONFIG_FILE: fonts } });
  try {
    const page = await openPage(plain);
    const fetched: string[] = [];
    page.on("request", (request) => fetched.push(new URL(request.url()).pathname));
    const emojiFont = "/fonts/smaltino-emoji.woff2";
    await signIn(page, tom);
    await startNew(page, "New room");
    await page.getByLabel("Room name").fill(`Faces ${run}`);
    await page.getByRole("button", { name: "Create room" }).click();
    await expect(composer(page)).toBeEnabled();
    expect(fetched).not.toContain(emojiFont);
    await say(page, "so 🫪");
    const said = messages(page).getByText("so 🫪", { exact: true });
    await expect(said).toBeVisible();
    await expect.poll(() => fetched).toContain(emojiFont);
    // Drawn in the message's own typeface, it has colour: not the empty box of a font that
    // lacks it.
    const coloured = () =>
      said.evaluate(async (el) => {
        const font = `48px ${getComputedStyle(el).fontFamily}`;
        // (Refused when any face of the family fails, as the other systems' emoji fonts do here.)
        await document.fonts.load(font, "🫪").catch(() => undefined);
        const canvas = document.createElement("canvas");
        canvas.width = canvas.height = 64;
        const drawing = canvas.getContext("2d")!;
        drawing.font = font;
        drawing.textBaseline = "top";
        drawing.fillText("🫪", 4, 4);
        const { data } = drawing.getImageData(0, 0, 64, 64);
        let count = 0;
        for (let i = 0; i < data.length; i += 4) {
          const [r, g, b, a] = [data[i]!, data[i + 1]!, data[i + 2]!, data[i + 3]!];
          if (a > 128 && Math.max(r, g, b) - Math.min(r, g, b) > 60) count++;
        }
        return count;
      });
    await expect.poll(coloured).toBeGreaterThan(200);
    await said.screenshot({ path: testInfo.outputPath("drawn.png") });

    // The picker by the message box offers it too, with the rest of Emoji 18.
    const pick = async (on: Page, name: string) => {
      await on.getByRole("button", { name: "Emoji", exact: true }).click();
      const picker = on.getByRole("dialog", { name: "Emoji, GIFs and stickers" });
      await picker.getByRole("tab", { name: "Emoji" }).click();
      await picker.getByLabel("Search emoji").fill(name);
      return picker.getByRole("button", { name, exact: true });
    };
    await expect(await pick(page, "distorted face")).toBeVisible();
    await page.keyboard.press("Escape");

    // Where nothing draws it, as here without the app's font, the picker leaves it out, and
    // so the other emoji since 2020; not the older ones, which every system has.
    const bare = await openPage(plain);
    await bare.route("**/fonts/smaltino-emoji.woff2", (route) => route.abort());
    await signIn(bare, tom);
    await bare.getByRole("navigation", { name: "Rooms" }).getByRole("button", { name: new RegExp(`^Faces ${run}`) }).click();
    await expect(composer(bare)).toBeEnabled();
    await expect(await pick(bare, "grinning face")).toBeVisible();
    const picker = bare.getByRole("dialog", { name: "Emoji, GIFs and stickers" });
    for (const name of ["distorted face", "melting face", "smiling face with tear"]) {
      await picker.getByLabel("Search emoji").fill(name);
      await expect(picker.getByRole("button", { name, exact: true })).toHaveCount(0);
    }
  } finally {
    await plain.close();
  }
});

// A dialog that is there to be typed in has its field ready as it opens: what is typed goes
// there at once, without a click on it first. The dialog is still one (its name, the focus
// kept in it), and Escape still closes it.
test("a dialog to type in takes the keys at once", async ({ browser }) => {
  const run = runId();
  const tia = await register(`tia${run}`);
  const ugo = await register(`ugo${run}`);
  const roomName = `Studio ${run}`;
  const token = await apiToken(tia);
  await createPlainRoom(token, roomName);
  // (Somewhere else to forward to: without it, there is no Forward.)
  await createPlainRoom(token, `Glazes ${run}`);
  const p = await openPage(browser);
  await signIn(p, tia);

  /** The dialog `name`, typed in as soon as it is there; the words are found in its `field`. */
  const typedAtOnce = async (name: string, field: string, words: string) => {
    const dialog = p.getByRole("dialog", { name });
    await expect(dialog).toBeVisible();
    await p.keyboard.type(words);
    await expect(dialog.getByLabel(field, { exact: true })).toHaveValue(words);
    await expect(dialog.getByLabel(field, { exact: true })).toBeFocused();
    return dialog;
  };
  const closedByEscape = async (dialog: Locator) => {
    await p.keyboard.press("Escape");
    await expect(dialog).toHaveCount(0);
  };

  // From the list's "+": someone to talk to, a room's name, a room to join.
  await startNew(p, "Chat with someone");
  const talking = await typedAtOnce("Chat with someone", "Who do you want to talk to?", ugo.userId);
  await expect(talking.getByRole("button", { name: ugo.userId })).toBeVisible();
  await closedByEscape(talking);
  await startNew(p, "New room");
  await closedByEscape(await typedAtOnce("New room", "Room name", `Kiln ${run}`));
  await startNew(p, "Join a room");
  await closedByEscape(await typedAtOnce("Join a room", "Room name or address", `pottery ${run}`));

  // In a room: inviting someone, from its info, and the room's name; the focus stays in the
  // dialog, going back from the field to its Close.
  await openRow(p, roomName);
  const info = await roomInfo(p);
  await info.getByRole("button", { name: "Invite", exact: true }).click();
  const inviting = await typedAtOnce(`Invite to ${roomName}`, "Who do you want to invite?", ugo.userId);
  await expect(inviting.getByRole("button", { name: ugo.userId })).toBeVisible();
  await p.keyboard.press("Shift+Tab");
  await expect(inviting.getByRole("button", { name: "Close" })).toBeFocused();
  await closedByEscape(inviting);
  await info.getByRole("button", { name: "Edit" }).click();
  const editing = p.getByRole("dialog", { name: "Name and topic" });
  await expect(editing.getByLabel("Room name")).toBeFocused();
  await p.keyboard.press("End");
  await p.keyboard.type(" and wheel");
  await expect(editing.getByLabel("Room name")).toHaveValue(`${roomName} and wheel`);
  await closedByEscape(editing);

  // A poll's question, from the attach panel.
  await p.getByRole("button", { name: "Attach" }).click();
  await p.getByRole("dialog", { name: "Attach" }).getByRole("button", { name: "Poll" }).click();
  await closedByEscape(await typedAtOnce("Poll", "Question", "Which glaze?"));

  // A forward's search for where it goes.
  await say(p, "the clay is wedged");
  const said = messages(p).getByRole("listitem").filter({ has: p.locator(".text", { hasText: "the clay is wedged" }) });
  await said.locator(".text").first().hover();
  await said.getByRole("button", { name: "More", exact: true }).click();
  await p.getByRole("menu", { name: "Message actions" }).getByRole("menuitem", { name: "Forward", exact: true }).click();
  const forwarding = p.getByRole("dialog", { name: "Forward to" });
  await expect(forwarding).toBeVisible();
  await p.keyboard.type("Glazes");
  const seeking = forwarding.getByRole("searchbox", { name: "Search conversations" });
  await expect(seeking).toHaveValue("Glazes");
  // (Escape in a search empties it first, as a browser's search field does; then it closes.)
  await p.keyboard.press("Escape");
  await expect(seeking).toHaveValue("");
  await closedByEscape(forwarding);

  // One's own name, from the account.
  await p.getByTitle("Account", { exact: true }).click();
  await p.getByRole("tab", { name: "Profile" }).click();
  await p.getByRole("button", { name: "Change name" }).click();
  const naming = p.getByRole("dialog", { name: "Your name" });
  await expect(naming.getByLabel("Name", { exact: true })).toBeFocused();
  await p.keyboard.press("ControlOrMeta+A");
  await p.keyboard.type("Tia Studio");
  await expect(naming.getByLabel("Name", { exact: true })).toHaveValue("Tia Studio");
  await closedByEscape(naming);
  // (Only that dialog: the account's stays.)
  await expect(p.getByRole("dialog", { name: "Account" })).toBeVisible();
});

// Someone and a whole room reported to those who run the server, with why; and an
// invitation declined with its sender ignored from then on, asked once more.
test("reporting someone and a room, and declining an invitation with ignoring", async ({ browser }) => {
  const run = runId();
  const kim = await register(`kim${run}`);
  const lou = await register(`lou${run}`);
  const k = await openPage(browser);
  const l = await openPage(browser);
  await signIn(k, kim);
  await signIn(l, lou);
  const roomName = `Loud ${run}`;
  await startNew(k, "New room");
  await k.getByLabel("Room name").fill(roomName);
  await k.getByLabel("Invite someone (optional)").fill(lou.userId);
  await k.getByRole("button", { name: lou.userId }).click();
  await k.getByRole("button", { name: "Create room" }).click();
  await expandSection(l, "Invites");
  await row(l, roomName).click();
  await l.getByRole("button", { name: "Accept", exact: true }).click();
  await expect(composer(l)).toBeEnabled();

  // The room, from its info.
  const info = await roomInfo(l);
  await info.getByRole("button", { name: "Report room" }).click();
  const reportingRoom = l.getByRole("alertdialog", { name: "Report this room?" });
  await reportingRoom.getByLabel("Reason (optional)").fill("nothing but noise");
  await reportingRoom.getByRole("button", { name: "Report", exact: true }).click();
  await expect(reportingRoom).toHaveCount(0);
  // (Said in the room's toast, as what was done is.)
  await expect(toast(l)).toHaveText("Reported.");

  // Someone, from their details.
  await info.getByRole("button", { name: /^People/ }).click();
  await l.getByRole("list", { name: "People" }).getByRole("listitem").filter({ hasText: kim.userId }).click();
  const about = l.getByRole("complementary", { name: `About ${kim.name}` });
  await about.getByRole("button", { name: "Report", exact: true }).click();
  const reportingKim = l.getByRole("alertdialog", { name: `Report ${kim.name}?` });
  await expect(reportingKim).toContainText("They are not told.");
  await reportingKim.getByRole("button", { name: "Report", exact: true }).click();
  await expect(about.getByRole("status")).toHaveText("Reported.");

  // A new invitation from her: declined, and she is ignored.
  const louder = `Louder ${run}`;
  await startNew(k, "New room");
  await k.getByLabel("Room name").fill(louder);
  await k.getByLabel("Invite someone (optional)").fill(lou.userId);
  await k.getByRole("button", { name: lou.userId }).click();
  await k.getByRole("button", { name: "Create room" }).click();
  await expandSection(l, "Invites");
  await row(l, louder).click();
  await l.getByRole("button", { name: "Decline and ignore" }).click();
  const asked = l.getByRole("alertdialog", { name: `Decline and ignore ${kim.name}?` });
  await asked.getByRole("button", { name: "Decline and ignore" }).click();
  await expect(row(l, louder)).toHaveCount(0);
  await expect(l.getByRole("button", { name: "Decline and ignore" })).toHaveCount(0);
  await row(l, roomName).click();
  await expect(composer(l)).toBeEnabled();
  await (await roomInfo(l, "People")).getByRole("listitem").filter({ hasText: kim.userId }).click();
  await expect(about.getByRole("button", { name: "Stop ignoring" })).toBeVisible();
});

// The account's password changed after the one it has (a wrong one refused), and the
// account deleted after its password, asked once more: the page goes back to signing in.
test("a password is changed, and the account deleted", async ({ browser }) => {
  const run = runId();
  const olav = await register(`olav${run}`);
  const page = await openPage(browser);
  await signIn(page, olav);
  await page.getByTitle("Account", { exact: true }).click();
  await page.getByRole("tab", { name: "Profile" }).click();
  await page.getByRole("button", { name: "Change password" }).click();
  const changing = page.getByRole("dialog", { name: "Change password" });
  await changing.getByLabel("Current password").fill("not the password");
  await changing.getByLabel("New password", { exact: true }).fill("a new secret");
  await changing.getByLabel("New password again").fill("a new secret");
  await changing.getByRole("button", { name: "Change password" }).click();
  await expect(changing.getByRole("alert")).toContainText("not this account's password");
  await changing.getByLabel("Current password").fill(olav.password);
  await changing.getByRole("button", { name: "Change password" }).click();
  await expect(changing).toHaveCount(0);
  await expect(page.getByRole("dialog", { name: "Account" }).getByRole("status")).toHaveText("Password changed.");

  await page.getByRole("button", { name: "Delete account" }).click();
  const deleting = page.getByRole("alertdialog", { name: "Delete your account?" });
  await expect(deleting).toContainText("This cannot be undone");
  await deleting.getByLabel("Password").fill("a new secret");
  await deleting.getByRole("button", { name: "Delete account" }).click();
  await expect(page.getByLabel("Server")).toBeVisible({ timeout: 30_000 });
});

// An email address on the account: added with the code from its mail, after the password
// (a wrong one refused, and the code not asked again), and taken off again.
test("an email address is added with the code from its mail, and taken off", async ({ browser }) => {
  test.skip(knownIssue("lab-server-sends-no-mail"), "this lab server sends no mail");
  const run = runId();
  const ezra = await register(`ezra${run}`);
  const address = `ezra${run}@example.org`;
  const page = await openPage(browser);
  await signIn(page, ezra);
  await page.getByTitle("Account", { exact: true }).click();
  await page.getByRole("tab", { name: "Profile" }).click();
  await expect(page.getByText("No email address is on your account yet.")).toBeVisible();
  await page.getByRole("button", { name: "Add an email address" }).click();
  const adding = page.getByRole("dialog", { name: "Add an email address" });
  await adding.getByLabel("Email address").fill(address);
  await adding.getByRole("button", { name: "Send code" }).click();
  await expect(adding).toContainText(`A mail is on its way to ${address}`);
  await adding.getByLabel("Code from the mail").fill(codeFrom(await mailTo(address)));
  await adding.getByLabel("Password").fill("not the password");
  await adding.getByRole("button", { name: "Add", exact: true }).click();
  await expect(adding.getByRole("alert")).toContainText("not this account's password");
  await adding.getByLabel("Password").fill(ezra.password);
  await adding.getByRole("button", { name: "Add", exact: true }).click();
  await expect(adding).toHaveCount(0);
  await expect(page.getByRole("dialog", { name: "Account" }).getByRole("status")).toHaveText(`${address} is on your account now.`);
  await expect(page.getByRole("list", { name: "Email addresses" }).getByText(address)).toBeVisible();

  await page.getByRole("button", { name: `Remove ${address}` }).click();
  const removing = page.getByRole("alertdialog", { name: "Remove this email address?" });
  await expect(removing).toContainText(`${address} will no longer be on your account.`);
  await removing.getByRole("button", { name: "Remove" }).click();
  await expect(page.getByRole("dialog", { name: "Account" }).getByRole("status")).toHaveText(`${address} was removed.`);
  await expect(page.getByText("No email address is on your account yet.")).toBeVisible();
});

// What is heard of across the account, under Settings: kept on the server, so a new page
// (another device) shows the same.
test("what is heard of across the account", async ({ browser }) => {
  const run = runId();
  const hedda = await register(`hedda${run}`);
  const a = await openPage(browser);
  await signIn(a, hedda);
  const settings = async (page: Page) => {
    await page.getByTitle("Account", { exact: true }).click();
    await page.getByRole("tab", { name: "Settings" }).click();
    return page.getByRole("tabpanel", { name: "Settings" });
  };
  let shown = await settings(a);
  const groups = shown.getByRole("radiogroup", { name: "Groups" });
  await expect(groups.getByRole("radio", { name: "All messages" })).toHaveAttribute("aria-checked", "true");
  await groups.getByRole("radio", { name: "Mentions and keywords" }).click();
  await expect(groups.getByRole("radio", { name: "Mentions and keywords" })).toHaveAttribute("aria-checked", "true");
  await expect(shown.getByRole("radiogroup", { name: "Conversations of two" }).getByRole("radio", { name: "All messages" })).toHaveAttribute("aria-checked", "true");
  // (Turned when the server has it: a click, then the switch follows.)
  await shown.getByRole("switch", { name: "Messages to everyone (@room)" }).click();
  await expect(shown.getByRole("switch", { name: "Messages to everyone (@room)" })).not.toBeChecked();
  await expect(shown.getByText("Off: a message to everyone in a room is heard of as any other.")).toBeVisible();
  await shown.getByLabel("New keyword").fill("kiln");
  await shown.getByRole("button", { name: "Add" }).click();
  await expect(shown.getByRole("list", { name: "Keywords" })).toContainText("kiln");
  await expect(shown.getByLabel("New keyword")).toHaveValue("");

  // Another device of the account has the same.
  const b = await openPage(browser);
  await signIn(b, hedda);
  shown = await settings(b);
  await expect(shown.getByRole("radiogroup", { name: "Groups" }).getByRole("radio", { name: "Mentions and keywords" })).toHaveAttribute("aria-checked", "true");
  await expect(shown.getByRole("switch", { name: "Messages to everyone (@room)" })).not.toBeChecked();
  await expect(shown.getByRole("list", { name: "Keywords" })).toContainText("kiln");
  await shown.getByRole("button", { name: "Remove kiln" }).click();
  await expect(shown.getByRole("list", { name: "Keywords" })).toHaveCount(0);
});

// With the recovery key lost and no other device at hand, a new device starts over with a
// new identity: asked once more, then the password; it comes out verified, without a
// recovery key until a new one is made.
test("a new identity when nothing is left to verify with", async ({ browser }) => {
  const run = runId();
  const nora = await register(`nora${run}`);
  const a = await openPage(browser);
  await signIn(a, nora);
  await a.getByRole("button", { name: "Set up recovery" }).click();
  await a.getByRole("button", { name: "Create recovery key" }).click();
  await a.getByRole("button", { name: "I have saved it" }).click();

  const a2 = await openPage(browser);
  await signIn(a2, nora);
  await a2.getByRole("button", { name: "Verify", exact: true }).click();
  await a2.getByRole("button", { name: "Start over with a new identity" }).click();
  // What it means, asked once more; "Cancel" leaves all as it was.
  const asked = a2.getByRole("alertdialog", { name: "Start over with a new identity?" });
  await expect(asked).toContainText("people who verified you are told");
  await asked.getByRole("button", { name: "Cancel" }).click();
  await expect(asked).toHaveCount(0);
  await a2.getByRole("button", { name: "Start over with a new identity" }).click();
  await asked.getByRole("button", { name: "Start over" }).click();
  // The lab's servers want the password; a wrong one is refused and can be tried again.
  const confirming = a2.getByRole("dialog", { name: "Start over with a new identity" });
  await expect(confirming).toContainText("Your server asks for your password");
  await confirming.getByLabel("Password").fill("not the password");
  await confirming.getByRole("button", { name: "Continue" }).click();
  await expect(confirming.getByRole("alert")).toContainText("not this account's password");
  await confirming.getByLabel("Password").fill(nora.password);
  await confirming.getByRole("button", { name: "Continue" }).click();
  await expect(confirming).toHaveCount(0);
  // Verified now, and a new recovery key is offered.
  await expect(a2.getByRole("button", { name: "Create recovery key" })).toBeVisible({ timeout: 30_000 });
  await a2.getByRole("button", { name: "Create recovery key" }).click();
  await a2.getByRole("button", { name: "I have saved it" }).click();
  // Nothing is asked of this device any more.
  await expect(a2.getByRole("button", { name: "Verify", exact: true })).toHaveCount(0);
  await expect(a2.getByRole("button", { name: "Set up recovery" })).toHaveCount(0);
});

/** With SHOTS set: the page as it is, in light, dark and black, for the design system. */
async function themedShots(page: Page, name: string) {
  if (!process.env.SHOTS) return;
  const was = await page.evaluate(() => ({ ...document.documentElement.dataset }));
  for (const theme of ["light", "dark", "black"] as const) {
    await page.evaluate((theme) => {
      const root = document.documentElement;
      root.dataset.theme = theme === "black" ? "dark" : theme;
      if (theme === "black") root.dataset.black = "";
      else delete root.dataset.black;
    }, theme);
    await page.screenshot({ path: `../.lab/design/shots/web/${name}-${theme}.png` });
  }
  await page.evaluate((was) => {
    const root = document.documentElement;
    for (const key of ["theme", "black"]) {
      if (was[key] === undefined) delete root.dataset[key];
      else root.dataset[key] = was[key];
    }
  }, was);
}

// Signing out asks first what it would cost, as Element does. The account's only device
// without recovery: the messages are lost for good, unless recovery is set up first, which
// leads back to the question. With a recovery key: whether the user has it, which is
// checked in the dialog itself. Another device left: the messages stay readable there.
// Signing out "anyway" signs out; "Cancel" keeps the session.
test("signing out warns when encrypted messages would be lost", async ({ browser }) => {
  test.setTimeout(120_000);
  const run = runId();
  const tove = await register(`tove${run}`);
  const ulla = await register(`ulla${run}`);
  await createEncryptedRoom(await apiToken(tove), "Kiln", []);
  await createEncryptedRoom(await apiToken(ulla), "Glazes", []);
  const a = await openPage(browser);
  await signIn(a, tove);
  await expect(row(a, "Kiln")).toBeVisible();
  const askToSignOut = async (page: Page) => {
    await page.getByTitle("Account", { exact: true }).click();
    await page.getByRole("tab", { name: "Profile" }).click();
    await page.getByRole("button", { name: "Sign out", exact: true }).click();
  };

  // The only device, no recovery: the strongest warning. Setting up recovery from it comes
  // back to the question, which then is whether the user has the key.
  await askToSignOut(a);
  const lost = a.getByRole("alertdialog", { name: "Sign out without recovery?" });
  await expect(lost).toContainText("your encrypted messages are lost for good");
  await expect(lost.locator(".dialog-actions").getByRole("button")).toHaveText(["Set up recovery", "Sign out anyway"]);
  await expect(lost.getByRole("button", { name: "Sign out anyway" })).toHaveClass(/danger/);
  await themedShots(a, "signout-last-device");
  await lost.getByRole("button", { name: "Set up recovery" }).click();
  await expect(lost).toHaveCount(0);
  await a.getByRole("button", { name: "Create recovery key" }).click();
  const key = (await a.getByLabel("Recovery key").innerText()).trim();
  await a.getByRole("button", { name: "I have saved it" }).click();
  const keyAsked = a.getByRole("alertdialog", { name: "Do you have your recovery key?" });
  await expect(keyAsked).toContainText("You need it to read your encrypted messages");
  await expect(keyAsked.locator(".dialog-actions").getByRole("button")).toHaveText(["Cancel", "Check my key", "Sign out"]);
  await themedShots(a, "signout-key-needed");

  // A key mistyped is refused in the dialog; the right one is taken (with Enter as well).
  await keyAsked.getByRole("button", { name: "Check my key" }).click();
  const field = keyAsked.getByLabel("Recovery key");
  await expect(field).toBeFocused();
  await field.fill(`${key.slice(0, -1)}${key.endsWith("a") ? "b" : "a"}`);
  await keyAsked.getByRole("button", { name: "Check my key" }).click();
  await expect(keyAsked.getByRole("alert")).toHaveText("That is not your recovery key.");
  await themedShots(a, "signout-key-wrong");
  await field.fill(` ${key} `);
  await field.press("Enter");
  await expect(keyAsked.getByRole("status")).toHaveText("That is your recovery key.");
  await expect(keyAsked.getByRole("button", { name: "Check my key" })).toHaveCount(0);
  await themedShots(a, "signout-key-right");
  // Nothing was done with it: this device is as it was.
  await expect(keyAsked).toBeVisible();

  // "Cancel" keeps the session, also over a reload.
  await keyAsked.getByRole("button", { name: "Cancel" }).click();
  await expect(keyAsked).toHaveCount(0);
  await a.getByRole("button", { name: "Close" }).click();
  await a.reload();
  await expect(row(a, "Kiln")).toBeVisible({ timeout: 30_000 });
  await expect(a.getByLabel("Password")).toHaveCount(0);
  // Asked again, "Sign out" signs out.
  await askToSignOut(a);
  await keyAsked.getByRole("button", { name: "Sign out" }).click();
  await expect(a.getByLabel("Password")).toBeVisible({ timeout: 30_000 });
  await expect.poll(() => localDatabases(a)).toEqual([]);

  // Another device left: the lighter question; signed out there, this one is the last.
  const u2 = await openPage(browser);
  await signIn(u2, ulla);
  const u = await openPage(browser);
  await signIn(u, ulla);
  await expect(row(u, "Glazes")).toBeVisible();
  await askToSignOut(u);
  const elsewhere = u.getByRole("alertdialog", { name: "Sign out?" });
  await expect(elsewhere).toContainText("stay readable on your other devices only");
  await expect(elsewhere.locator(".dialog-actions").getByRole("button")).toHaveText(["Cancel", "Sign out"]);
  await themedShots(u, "signout-other-devices");
  await elsewhere.getByRole("button", { name: "Sign out" }).click();
  await expect(u.getByLabel("Password")).toBeVisible({ timeout: 30_000 });
  await expect(row(u2, "Glazes")).toBeVisible();
  await askToSignOut(u2);
  // (The last once this device has heard that the other one is gone: a sync later.)
  const last = u2.getByRole("alertdialog", { name: "Sign out without recovery?" });
  await expect
    .poll(
      async () => {
        const asked = await u2.getByRole("alertdialog").getAttribute("aria-label");
        if (asked !== "Sign out without recovery?") {
          await u2.getByRole("alertdialog").getByRole("button", { name: "Cancel" }).click();
          await u2.getByRole("button", { name: "Sign out", exact: true }).click();
        }
        return asked;
      },
      { timeout: 30_000 },
    )
    .toBe("Sign out without recovery?");
  // (Closed, nothing happens.)
  await last.getByRole("button", { name: "Close" }).click();
  await expect(last).toHaveCount(0);
  await u2.getByRole("button", { name: "Sign out", exact: true }).click();
  await last.getByRole("button", { name: "Sign out anyway" }).click();
  await expect(u2.getByLabel("Password")).toBeVisible({ timeout: 30_000 });
  await expect.poll(() => localDatabases(u2)).toEqual([]);
});

// A message from a device its owner never verified carries a shield beside its time, which
// says why; one from a verified device has none. Someone in the room who starts over with a
// new identity is told of above the box, until the user takes note of it.
test("shields and an identity that changed", async ({ browser }) => {
  const run = runId();
  const vera = await register(`vera${run}`);
  const wout = await register(`wout${run}`);
  await createEncryptedRoom(await apiToken(vera), "Glazes", [wout]);
  const v = await openPage(browser);
  const w = await openPage(browser);
  await signIn(v, vera);
  await signIn(w, wout);
  await expandSection(w, "Invites");
  await row(w, "Glazes").click();
  await w.getByRole("button", { name: "Accept" }).click();
  await expect(composer(w)).toBeEnabled();
  await row(v, "Glazes").click();
  await say(v, "the kiln is hot");
  await expect(messages(w).getByText("the kiln is hot")).toBeVisible();
  await say(w, "the glaze is ready");
  const verified = messages(v).locator("li.message").filter({ hasText: "the glaze is ready" });
  await expect(verified).toBeVisible();
  await expect(verified.locator(".shield-mark")).toHaveCount(0);

  // A second device of Wout's, which he never verifies.
  const w2 = await openPage(browser);
  await signIn(w2, wout);
  await row(w2, "Glazes").click();
  await say(w2, "from the new phone");
  const mark = messages(v)
    .locator("li.message")
    .filter({ hasText: "from the new phone" })
    .getByRole("button", { name: "Sent from a device its owner has not verified." });
  await expect(mark).toBeVisible({ timeout: 30_000 });
  await mark.click();
  const why = v.getByRole("dialog", { name: "Who sent this" });
  await expect(why).toContainText("ask them some other way");
  await why.getByRole("button", { name: "OK" }).click();
  await expect(why).toHaveCount(0);

  // That device starts over with a new identity: Vera is told, and takes note of it.
  await w2.getByRole("button", { name: "Verify", exact: true }).click();
  await w2.getByRole("button", { name: "Start over with a new identity" }).click();
  await w2.getByRole("alertdialog", { name: "Start over with a new identity?" }).getByRole("button", { name: "Start over" }).click();
  const confirming = w2.getByRole("dialog", { name: "Start over with a new identity" });
  await confirming.getByLabel("Password").fill(wout.password);
  await confirming.getByRole("button", { name: "Continue" }).click();
  await expect(confirming).toHaveCount(0);
  const notice = v.locator(".identity-notice");
  await expect(notice).toContainText(`${wout.name}'s identity has changed.`, { timeout: 30_000 });
  await notice.getByRole("button", { name: "OK" }).click();
  await expect(notice).toHaveCount(0);
});

test("the recovery key verifies a new device and brings back the history", async ({ browser }) => {
  const run = runId();
  const alice = await register(`alice${run}`);
  const bob = await register(`bob${run}`);
  const a = await openPage(browser);
  const b = await openPage(browser);
  await signIn(a, alice);
  await signIn(b, bob);

  await a.getByRole("button", { name: "Set up recovery" }).click();
  await a.getByRole("button", { name: "Create recovery key" }).click();
  const key = (await a.getByLabel("Recovery key").innerText()).trim();
  expect(key).toMatch(/^\w{4}( \w{4}){11}$/);
  await a.getByRole("button", { name: "I have saved it" }).click();
  await expect(a.getByRole("button", { name: "Set up recovery" })).toHaveCount(0);

  // A conversation from before the second device existed.
  await startNew(a, "Chat with someone");
  await a.getByLabel("Who do you want to talk to?").fill(bob.userId);
  await a.getByRole("button", { name: bob.userId }).click();
  await expandSection(b, "Invites");
  await row(b, /Invitation from/).click();
  await b.getByRole("button", { name: "Accept" }).click();
  await expect(messages(a).getByText(`${bob.name} joined`)).toBeVisible();
  await say(a, "kept safe");
  await expect(messages(b).getByText("kept safe")).toBeVisible();
  // Another device can only fetch the message's key from the backup once it is there.
  const aliceToken = await apiToken(alice);
  const [room] = await joinedRooms(aliceToken);
  await expect.poll(() => backedUpSessions(aliceToken, room!)).toBeGreaterThan(0);

  const a2 = await openPage(browser);
  await signIn(a2, alice);
  // The fresh device knows the conversation by the other person's name.
  await row(a2, bob.name).click();
  await expect(messages(a2).getByText("Waiting for the key to this message…")).toBeVisible();

  await a2.getByRole("button", { name: "Verify", exact: true }).click();
  await a2.getByLabel("Recovery key").fill("this is not it");
  await a2.getByRole("button", { name: "Verify this device" }).click();
  await expect(a2.getByRole("alert")).toContainText("not this account's recovery key");
  await a2.getByLabel("Recovery key").fill(key);
  await a2.getByRole("button", { name: "Verify this device" }).click();
  await expect(a2.getByRole("dialog", { name: "Account" }).getByRole("status")).toContainText("This device is verified");
  await a2.getByRole("button", { name: "Close" }).click();
  await expect(a2.getByRole("button", { name: "Verify", exact: true })).toHaveCount(0);
  await expect(messages(a2).getByText("kept safe")).toBeVisible();
});

// Without the recovery key: a new sign-in asks an already trusted device, the user compares
// emoji on both, and the new device is trusted and can read the history.
test("a new device is verified by comparing emoji with a trusted one", async ({ browser }) => {
  const run = runId();
  const alice = await register(`alice${run}`);
  const a = await openPage(browser);
  await signIn(a, alice);

  // Something from before the second device existed.
  const roomName = `Notes ${run}`;
  await startNew(a, "New room");
  await a.getByLabel("Room name").fill(roomName);
  await a.getByRole("button", { name: "Create room" }).click();
  await expect(composer(a)).toBeEnabled();
  await say(a, "note to self");
  await expect(messages(a).getByText("note to self")).toBeVisible();

  const a2 = await openPage(browser);
  await signIn(a2, alice);
  await a2.getByRole("button", { name: "Verify", exact: true }).click();
  await a2.getByRole("button", { name: "Verify with another device" }).click();
  await expect(a2.getByRole("dialog", { name: "Account" }).getByRole("status")).toContainText("accept the request");

  // The trusted device is told, and the user accepts there. It hears of a new sign-in a
  // moment after it happens, and the SDK drops a request from a device it has not heard of
  // yet. A person is slower than that; the test asks again, as a person would.
  const respond = a.getByRole("button", { name: "Respond" });
  await expect(async () => {
    if (!(await respond.isVisible())) await a2.getByRole("button", { name: "Ask again" }).click();
    await expect(respond).toBeVisible({ timeout: 5000 });
  }).toPass();
  await respond.click();
  await expect(a.getByText("asks to be verified: ")).toContainText("smaltino web");

  // Both show the same seven emoji. If the request was asked again in the meantime, the
  // one on screen is a new one: accept whichever is there until the comparison starts.
  const emoji = (page: Page) => page.getByRole("list", { name: "Emoji to compare" }).getByRole("listitem");
  const shown = (page: Page) => emoji(page).allInnerTexts();
  await expect(async () => {
    const accept = a.getByRole("button", { name: "Accept" });
    if (await accept.isVisible()) await accept.click();
    await expect(emoji(a)).toHaveCount(7, { timeout: 5000 });
  }).toPass();
  await expect(emoji(a2)).toHaveCount(7);
  expect(await shown(a2)).toEqual(await shown(a));

  await a2.getByRole("button", { name: "They match" }).click();
  await expect(a2.getByRole("dialog", { name: "Account" }).getByRole("status")).toContainText("Waiting for you to confirm on the other device");
  await a.getByRole("button", { name: "They match" }).click();
  for (const page of [a, a2]) {
    await expect(page.getByRole("dialog").getByRole("status")).toContainText("verified each other");
    await page.getByRole("button", { name: "Continue" }).click();
  }

  // The new device is trusted now. Like the first one it is asked to set up recovery, which
  // only a verified device is asked, and no longer to verify.
  await expect(a2.getByRole("button", { name: "Create recovery key" })).toBeVisible();
  await a2.getByRole("button", { name: "Close" }).click();
  await expect(a2.getByRole("button", { name: "Verify", exact: true })).toHaveCount(0);
  await expect(a2.getByRole("button", { name: "Set up recovery" })).toBeVisible();
  // And it reads what was written before it existed.
  await row(a2, roomName).click();
  await expect(messages(a2).getByText("note to self")).toBeVisible();
});

test("reply attachments retain their target on cancel and retry, and share a single caption", async ({ browser }) => {
  const user = await register(`iris${runId()}`);
  const token = await apiToken(user);
  const name = "Reply attachments";
  const room = await createPlainRoom(token, name);
  const target = await sendRaw(token, room, { msgtype: "m.text", body: "Which batch?" });
  const page = await openPage(browser);
  await signIn(page, user);
  await openRow(page, name);
  const original = messages(page).locator("li.message").filter({ has: page.getByText("Which batch?", { exact: true }) }).first();
  const attach = page.getByRole("button", { name: "Attach", exact: true });
  const panel = page.getByRole("dialog", { name: "Attach" });
  const replying = page.getByRole("group", { name: /^Replying to/ });
  await original.hover();
  await original.getByRole("button", { name: "Reply", exact: true }).click();
  await attach.click();
  await expect(panel.getByRole("button")).toHaveText(["Gallery", "File", "Poll", "Location", "Formatting"]);
  const [chooser] = await Promise.all([page.waitForEvent("filechooser"), panel.getByRole("button", { name: "Gallery" }).click()]);
  await chooser.setFiles(PICTURE);
  await page.getByRole("button", { name: "Remove picture.png" }).click();
  await expect(replying).toBeVisible();

  const picture = { name: "glaze.png", mimeType: "image/png", buffer: readFileSync(PICTURE) };
  const notes = { name: "notes.txt", mimeType: "text/plain", buffer: Buffer.from("Kiln notes.") };
  const files = page.locator('.composer input[type="file"][multiple]');
  await files.setInputFiles([picture, notes]);
  // Fail the first read once, before the SDK has accepted the file. The other file goes
  // through, retaining its own reply; retrying only the failed picture keeps its caption.
  await page.evaluate(() => {
    const read = File.prototype.arrayBuffer;
    File.prototype.arrayBuffer = function () {
      if (this.name === "glaze.png") {
        File.prototype.arrayBuffer = read;
        return Promise.reject(new Error("Could not read the selected picture"));
      }
      return read.call(this);
    };
  });
  const caption = "The glaze that worked";
  await say(page, caption);
  await expect(page.getByText("Could not read the selected picture")).toBeVisible();
  await expect(replying).toBeVisible();
  await expect(composer(page)).toHaveValue(caption);
  await expect(page.getByRole("list", { name: "Files to send" }).getByRole("listitem")).toHaveCount(1);
  const sent = async () => (await rawEvents(token, room)).filter((e) => ["m.file", "m.image"].includes(String(e.content.msgtype)));
  await expect.poll(async () => (await sent()).map((e) => e.content.body)).toEqual(["notes.txt"]);
  await page.getByRole("button", { name: "Send", exact: true }).click();
  await expect(replying).toHaveCount(0);
  await expect.poll(async () => (await sent()).length).toBe(2);
  const attached = (await sent()).map((e) => e.content);
  expect(attached).toContainEqual(expect.objectContaining({ msgtype: "m.image", filename: "glaze.png", body: caption }));
  for (const event of attached) expect(event["m.relates_to"]).toEqual({ "m.in_reply_to": { event_id: target } });
  const image = messages(page).locator("li.message").filter({ has: page.getByText(caption, { exact: true }) });
  await expect(image.getByRole("button", { name: /Which batch/ })).toBeVisible();
  expect((await rawEvents(token, room)).filter((e) => e.content.msgtype === "m.text" && e.content.body === caption)).toHaveLength(0);

  await original.hover();
  await original.getByRole("button", { name: "Edit", exact: true }).click();
  await attach.click();
  await expect(panel.getByRole("button")).toHaveText(["Formatting"]);
  await page.keyboard.press("Escape");
  await files.setInputFiles(notes);
  await expect(page.getByRole("list", { name: "Files to send" })).toHaveCount(0);
  await expect(page.getByRole("group", { name: "Editing your message" })).toBeVisible();
});

test("a poll and a static place reply to the chosen message, and files answer within a thread", async ({ browser }) => {
  const user = await register(`cora${runId()}`);
  const token = await apiToken(user);
  const name = "Glaze decisions";
  const room = await createPlainRoom(token, name);
  const root = await sendRaw(token, room, { msgtype: "m.text", body: "What do we try?" });
  const inside = await sendRaw(token, room, {
    msgtype: "m.text", body: "The blue glaze",
    "m.relates_to": { rel_type: "m.thread", event_id: root, is_falling_back: true, "m.in_reply_to": { event_id: root } },
  });
  const page = await openPage(browser);
  await signIn(page, user);
  await openRow(page, name);
  const original = messages(page).locator("li.message").filter({ has: page.locator(".text", { hasText: "What do we try?" }) });
  async function pickReplyAction(action: string) {
    await original.hover();
    await original.getByRole("button", { name: "Reply", exact: true }).click();
    await page.getByRole("button", { name: "Attach", exact: true }).click();
    await page.getByRole("dialog", { name: "Attach" }).getByRole("button", { name: action }).click();
  }
  await pickReplyAction("Poll");
  const poll = page.getByRole("dialog", { name: "Poll" });
  await poll.getByLabel("Question", { exact: true }).fill("Which colour?");
  await poll.getByLabel("Answer 1", { exact: true }).fill("Blue");
  await poll.getByLabel("Answer 2", { exact: true }).fill("White");
  await poll.getByRole("button", { name: "Ask" }).click();
  const replying = page.getByRole("group", { name: /^Replying to/ });
  await expect(replying).toHaveCount(0);
  const relation = { "m.in_reply_to": { event_id: root } };
  await expect.poll(async () => (await rawEvents(token, room)).find((e) => e.type.endsWith(".poll.start"))?.content["m.relates_to"]).toEqual(relation);

  await pickReplyAction("Location");
  const place = page.getByRole("dialog", { name: "Location" });
  await expect(place.getByRole("button", { name: "Share live location" })).toHaveCount(0);
  await place.getByRole("button", { name: "Close" }).click();
  await expect(replying).toBeVisible();
  await page.getByRole("button", { name: "Attach", exact: true }).click();
  await page.getByRole("dialog", { name: "Attach" }).getByRole("button", { name: "Location" }).click();
  await place.getByRole("button", { name: "Send this place" }).click();
  await expect(replying).toHaveCount(0);
  await expect.poll(async () => (await rawEvents(token, room)).find((e) => e.content.msgtype === "m.location")?.content["m.relates_to"]).toEqual(relation);

  await original.getByRole("button", { name: /1 reply/ }).click();
  const thread = page.getByRole("complementary", { name: "Thread" });
  const target = thread.getByRole("listitem").filter({ has: page.locator(".text", { hasText: "The blue glaze" }) });
  await target.hover();
  await target.getByRole("button", { name: "Reply", exact: true }).click();
  await thread.locator('input[type="file"][multiple]').setInputFiles(PICTURE);
  await thread.getByRole("button", { name: "Send", exact: true }).click();
  await expect.poll(async () => (await rawEvents(token, room)).find((e) => e.content.msgtype === "m.image")?.content["m.relates_to"]).toMatchObject({
    rel_type: "m.thread", event_id: root, "m.in_reply_to": { event_id: inside },
  });
});

async function pictureNames(token: string, room: string) {
  const events = await rawEvents(token, room);
  return events.filter((event) => event.content.msgtype === "m.image").map((event) => event.content.body);
}

test("a slow second attachment is retried on its own and a pending upload can be stopped", async ({ browser }, testInfo) => {
  const ann = await register(`ann${runId()}`);
  const token = await apiToken(ann);
  const name = "Two attachments";
  const room = await createPlainRoom(token, name);
  const page = await openPage(browser);
  await signIn(page, ann);
  await openRow(page, name);
  const attached = () => pictureNames(token, room);
  // Both files are small enough to go without separate thumbnails. Hold the second
  // upload while the first goes all the way through to the room, then reject it.
  let release!: () => void;
  const held = new Promise<void>((done) => { release = done; });
  let stop!: () => void;
  const cancel = new Promise<void>((done) => { stop = done; });
  let uploads = 0;
  await page.context().route(/\/media\/v3\/upload(?:\?|$)/, async (route) => {
    if (route.request().method() !== "POST") return route.continue();
    const attempt = ++uploads;
    if (attempt === 2) {
      await held;
      return route.fulfill({ status: 413, json: { errcode: "M_TOO_LARGE", error: "Attachment refused by the server" } });
    }
    if (attempt === 4) {
      await cancel;
      return route.abort().catch(() => undefined); // the app may already have aborted the request
    }
    return route.continue();
  });
  const picture = (name: string) => ({ name, mimeType: "image/png", buffer: readFileSync(PICTURE) });
  const input = page.locator('.composer input[type="file"]');
  const send = page.getByRole("button", { name: "Send", exact: true });
  const message = (name: string) => messages(page).locator("li.message").filter({ has: page.getByRole("button", { name: `Show picture: ${name}` }) });
  try {
    await expect(composer(page)).toBeEnabled();
    await input.setInputFiles([picture("first.png"), picture("second.png")]);
    await expect(page.getByRole("list", { name: "Files to send" }).getByRole("listitem")).toHaveCount(2);
    await send.click();
    await expect.poll(attached).toEqual(["first.png"]);
    const second = message("second.png");
    await expect(second.getByText("Sending…", { exact: true })).toBeVisible();
    await expect(second.getByText("Still sending. Check your connection.")).toBeVisible();
    // Capture examples in Chromium. Playwright's WebKit screenshot inserts an inline stylesheet.
    if (browser.browserType().name() === "chromium") await second.screenshot({ path: testInfo.outputPath("pending-second-upload.png") });
    await second.getByRole("button", { name: "Stop sending" }).click();
    const dialog = page.getByRole("alertdialog", { name: "Stop sending this attachment?" });
    await dialog.getByRole("button", { name: "Cancel" }).click();
    release();
    const failed = second.getByRole("group", { name: "This message was not sent" });
    await expect(failed).toBeVisible();
    await failed.getByRole("button", { name: "Try again" }).click();
    await expect.poll(attached).toEqual(["second.png", "first.png"]);
    await expect(second.getByText("Sent", { exact: true })).toBeVisible();

    await input.setInputFiles(picture("third.png"));
    await send.click();
    await expect.poll(() => uploads).toBe(4);
    await message("third.png").getByRole("button", { name: "Stop sending" }).click();
    await dialog.getByRole("button", { name: "Stop sending" }).click();
    stop();
    await expect(message("third.png")).toHaveCount(0);
    await say(page, "after stopping the upload");
    await expect.poll(async () => (await rawEvents(token, room)).some((e) => e.content.body === "after stopping the upload")).toBe(true);
    expect(await attached()).toEqual(["second.png", "first.png"]);
  } finally {
    release();
    stop();
  }
});

async function uploadPng(token: string, bytes: Buffer): Promise<string> {
  const upload = await fetch(`${LAB}/_matrix/media/v3/upload`, {
    method: "POST", headers: { authorization: `Bearer ${token}`, "content-type": "image/png" }, body: new Uint8Array(bytes),
  });
  expect(upload.ok).toBe(true);
  return ((await upload.json()) as { content_uri: string }).content_uri;
}

test("a sent picture can be loaded again without sending either attachment again", async ({ browser }, testInfo) => {
  const ann = await register(`ann${runId()}`);
  const token = await apiToken(ann);
  const name = "Two pictures";
  const room = await createPlainRoom(token, name);
  const page = await openPage(browser);
  await countCoreTraffic(page);
  // A wide, shallow screenshot with a line painted into the original pixels.
  const screenshot = await page.evaluate(() => {
    const canvas = document.createElement("canvas");
    canvas.width = 400;
    canvas.height = 44;
    const pen = canvas.getContext("2d")!;
    pen.fillStyle = "white";
    pen.fillRect(0, 0, 400, 44);
    pen.fillStyle = "black";
    pen.fillRect(0, 38, 268, 4);
    return canvas.toDataURL();
  });
  const putPicture = async (label: string, bytes: Buffer, w: number, h: number) => {
    const url = await uploadPng(token, bytes);
    const id = await sendRaw(token, room, { msgtype: "m.image", body: label, url, info: { mimetype: "image/png", size: bytes.length, w, h } });
    return { id, mediaId: url.split("/").pop()! };
  };
  const first = await putPicture("first.png", readFileSync(PICTURE), 64, 48);
  const second = await putPicture("second.png", Buffer.from(screenshot.split(",")[1]!, "base64"), 400, 44);
  let release!: () => void;
  const delayed = new Promise<void>((done) => { release = done; });
  let attempts = 0;
  await page.context().route(
    (url) => url.pathname.includes("/download/") && url.pathname.endsWith(`/${second.mediaId}`),
    async (route) => {
      const attempt = ++attempts;
      if (attempt === 1) {
        await delayed;
        await route.fulfill({ contentType: "image/png", body: "old, incomplete PNG" });
      } else if (attempt === 2) {
        await route.fulfill({ status: 404, json: { errcode: "M_NOT_FOUND", error: "Picture unavailable" } });
      } else if (attempt === 3) {
        await route.fulfill({ contentType: "image/png", body: "damaged PNG" });
      } else {
        await route.continue();
      }
    },
  );
  try {
    await signIn(page, ann);
    await openRow(page, name);
    const event = (id: string) => messages(page).locator(`[data-event-id="${id}"]`);
    const secondRow = event(second.id);
    await expect(event(first.id).locator("img")).toHaveJSProperty("naturalWidth", 64);
    const receipt = secondRow.getByRole("img", { name: "Sent", exact: true });
    await expect(receipt).toContainText("Sent");
    await expect(secondRow.getByText("Sent", { exact: true })).toBeVisible();
    await expect(secondRow.getByText("Loading picture…", { exact: true })).toBeVisible();
    await expect(secondRow.getByText("This picture is taking longer to load.")).toBeVisible();
    const again = secondRow.getByRole("button", { name: "Try again", exact: true });
    const tile = secondRow.locator(".picture.has-problem");
    const fits = await tile.evaluate((element) => {
      const bounds = element.getBoundingClientRect();
      return [...element.querySelectorAll('button, [role="status"]')].every((control) => {
        const rect = control.getBoundingClientRect();
        return rect.top >= bounds.top && rect.bottom <= bounds.bottom && rect.left >= bounds.left && rect.right <= bounds.right;
      });
    });
    expect(fits).toBe(true);
    if (browser.browserType().name() === "chromium") await secondRow.screenshot({ path: testInfo.outputPath("sent-waiting-for-picture.png") });
    await again.click();
    const failed = secondRow.getByText("This picture could not be loaded.");
    await expect(failed).toBeVisible(); // HTTP error
    await again.click();
    await expect.poll(() => attempts).toBe(3);
    await expect(failed).toBeVisible(); // a successful HTTP response with unreadable bytes
    await again.click();
    const shown = secondRow.getByRole("button", { name: "Show picture: second.png" }).locator("img");
    await expect(shown).toHaveJSProperty("naturalWidth", 400);
    await expect(shown).toHaveCSS("object-fit", "contain");
    const pending = () => page.evaluate(() => (window as unknown as CoreWindow).core?.traffic.pendingMedia.size);
    await expect.poll(pending).toBe(1);
    release(); // The old response contains corrupt bytes and must not replace the picture, even on disk.
    await expect.poll(pending).toBe(0);
    const matchesOriginal = await shown.evaluate((img: HTMLImageElement) => {
      const canvas = document.createElement("canvas");
      canvas.width = img.naturalWidth;
      canvas.height = img.naturalHeight;
      const pen = canvas.getContext("2d")!;
      pen.drawImage(img, 0, 0);
      const pixels = pen.getImageData(0, 0, 400, 44).data;
      return pixels.every((value, i) => {
        const pixel = Math.floor(i / 4);
        const inLine = Math.floor(pixel / 400) >= 38 && Math.floor(pixel / 400) < 42 && pixel % 400 < 268;
        return value === (i % 4 === 3 || !inLine ? 255 : 0);
      });
    });
    expect(matchesOriginal).toBe(true);
    if (browser.browserType().name() === "chromium") await secondRow.screenshot({ path: testInfo.outputPath("sent-picture-restored.png") });
    await expect(receipt).toContainText("Sent");
    await expect(again).toHaveCount(0);
    // A reload drops the browser's blob URLs. The SDK's stored copy must now be usable too.
    await page.reload();
    await openRow(page, name);
    await expect(shown).toHaveJSProperty("naturalWidth", 400);
    expect(attempts).toBe(4);
    expect(await pictureNames(token, room)).toEqual(["second.png", "first.png"]);
  } finally {
    release();
  }
});

test("wide screenshots keep the text at both edges clear of the message time", async ({ browser }) => {
  const ann = await register(`ann${runId()}`);
  const token = await apiToken(ann);
  const name = "Wide screenshots";
  const room = await createPlainRoom(token, name);
  const page = await openPage(browser);
  await signIn(page, ann);
  await openRow(page, name);
  await expect(composer(page)).toBeEnabled();
  const png = await page.evaluate(() => {
    const canvas = document.createElement("canvas");
    canvas.width = 1600;
    canvas.height = 64;
    const p = canvas.getContext("2d")!;
    p.fillStyle = "white";
    p.fillRect(0, 0, 1600, 64);
    p.fillStyle = "red";
    p.fillRect(12, 10, 20, 40);
    p.fillStyle = "lime";
    p.fillRect(1568, 10, 20, 40);
    p.fillStyle = "black";
    p.font = "bold 44px sans-serif";
    p.fillText("BEGIN", 42, 48);
    p.textAlign = "right";
    p.fillText("EINDE", 1558, 48);
    return canvas.toDataURL().split(",")[1]!;
  });
  const input = page.locator('.composer input[type="file"][multiple]');
  const wide = { name: "edges.png", mimeType: "image/png", buffer: Buffer.from(png, "base64") };
  await input.setInputFiles([wide, { name: "normal.png", mimeType: "image/png", buffer: readFileSync(PICTURE) }]);
  await page.getByRole("button", { name: "Send", exact: true }).click();
  await expect.poll(() => pictureNames(token, room)).toEqual(["normal.png", "edges.png"]);
  // Matrix senders can omit the dimensions. Use the same uploaded file and thumbnail.
  const source = (await rawEvents(token, room)).find((e) => e.content.body === "edges.png")!.content;
  const info = { ...(source.info as Record<string, unknown>) };
  delete info.w;
  delete info.h;
  await sendRaw(token, room, { ...source, body: "unsized.png", info });
  await page.mouse.move(0, 0);
  const tile = (filename: string) => page.getByRole("button", { name: `Show picture: ${filename}`, exact: true });
  const stamp = (picture: Locator) => messages(page).getByRole("listitem").filter({ has: picture }).locator(".tail");
  // Every picture in, and drawn, before any is measured: the view of a reader at the end
  // follows what comes, and a picture measured before the last one came was elsewhere by the
  // time its edges were looked at (above the window, or a pixel of something else: 2026-12-08).
  for (const filename of ["edges.png", "normal.png", "unsized.png"]) {
    const img = tile(filename).locator("img");
    await expect(img).toBeVisible();
    await expect.poll(() => img.evaluate((one: HTMLImageElement) => one.complete && one.naturalWidth > 0)).toBe(true);
  }
  for (const filename of ["edges.png", "unsized.png"]) {
    const picture = tile(filename);
    await picture.scrollIntoViewIfNeeded();
    await standsStill(page);
    const r = (await picture.boundingBox())!;
    // Sample the painted edge markers. WebKit's screenshot tool itself injects inline CSS.
    if (browser.browserType().name() !== "webkit") {
      const hue = async (fraction: number) => (await pixelAt(page, r.x + r.width * fraction, r.y + r.height / 2)).match(/\d+/g)!.map(Number);
      const left = await hue(22 / 1600);
      const right = await hue(1578 / 1600);
      expect(left[0]).toBeGreaterThan(180);
      expect(left[1]).toBeLessThan(75);
      expect(right[1]).toBeGreaterThan(180);
      expect(right[0]).toBeLessThan(75);
    }
    // The full timestamp, including its background, belongs below the screenshot.
    const time = (await stamp(picture).boundingBox())!;
    expect(time.y).toBeGreaterThanOrEqual(r.y + r.height - 1);
  }
  const normal = tile("normal.png");
  await expect(normal.locator("img")).toBeVisible();
  const photo = (await normal.boundingBox())!;
  const time = (await stamp(normal).boundingBox())!;
  expect(time.y).toBeGreaterThan(photo.y);
  expect(time.y + time.height).toBeLessThanOrEqual(photo.y + photo.height);

  const caption = "The words underneath the screenshot";
  await composer(page).fill(caption);
  await input.setInputFiles(wide);
  await page.getByRole("button", { name: "Send", exact: true }).click();
  await expect(messages(page).getByText(caption, { exact: true })).toBeVisible();
  await expect(tile(caption).locator("img")).toBeVisible();
});

test("a missing thumbnail still lets the reader open the original picture", async ({ browser }) => {
  const ann = await register(`ann${runId()}`);
  const token = await apiToken(ann);
  const name = "Missing thumbnail";
  const room = await createPlainRoom(token, name);
  const bytes = readFileSync(PICTURE);
  const url = await uploadPng(token, bytes);
  const thumbnail = `${url}-missing-thumbnail`;
  const id = await sendRaw(token, room, {
    msgtype: "m.image", body: "drawing.png", url,
    info: { mimetype: "image/png", size: bytes.length, w: 64, h: 48, thumbnail_url: thumbnail },
  });
  const page = await openPage(browser);
  await signIn(page, ann);
  await openRow(page, name);
  const tile = messages(page).locator(`[data-event-id="${id}"]`);
  await expect(tile.getByText("This picture could not be loaded.")).toBeVisible();
  await tile.getByRole("button", { name: "Open original" }).click();
  const viewer = page.getByRole("dialog", { name: "drawing.png" });
  const shown = viewer.getByRole("img", { name: "drawing.png" });
  await expect(shown).toHaveJSProperty("naturalWidth", 64);
  await viewer.getByRole("button", { name: `Back to ${name}` }).click();
  await expect(tile.getByRole("button", { name: "Try again" })).toBeVisible();
  expect(await pictureNames(token, room)).toEqual(["drawing.png"]);
});

// A name and a picture for oneself, seen by someone else; a picture and a file sent in an
// encrypted conversation, shown and saved on the other side.
test("names, pictures and files", async ({ browser }) => {
  const run = runId();
  const alice = await register(`alice${run}`);
  const bob = await register(`bob${run}`);
  // (A second conversation for Bob, to go to and come back from.)
  await createEncryptedRoom(await apiToken(bob), "Elsewhere", []);
  const a = await openPage(browser);
  const b = await openPage(browser);
  await signIn(a, alice);
  await signIn(b, bob);

  // Alice gives herself a name and a picture.
  await a.getByTitle("Account", { exact: true }).click();
  await a.getByRole("tab", { name: "Profile" }).click();
  // As on Android: the name is changed in a dialog of its own.
  await a.getByRole("button", { name: "Change name" }).click();
  const naming = a.getByRole("dialog", { name: "Your name" });
  await naming.getByLabel("Name", { exact: true }).fill("Alice Glass");
  await naming.getByRole("button", { name: "Save" }).click();
  await expect(naming).toHaveCount(0);
  await expect(a.locator(".profile-name")).toHaveText("Alice Glass");
  await a.locator('input[type="file"][accept="image/*"]').setInputFiles(PICTURE);
  // A click on her picture shows it by itself; Escape closes only that.
  await a.getByRole("button", { name: "Show picture of Alice Glass" }).click();
  const own = a.getByRole("dialog", { name: "Alice Glass", exact: true }).getByRole("img", { name: "Alice Glass" });
  await expect.poll(() => own.evaluate((img: HTMLImageElement) => img.naturalWidth)).toBe(64);
  await a.keyboard.press("Escape");
  await expect(own).toHaveCount(0);
  await expect(a.getByRole("button", { name: "Change name" })).toBeVisible();
  await a.getByRole("button", { name: "Close" }).click();
  // Her picture and her new name now stand in the top left corner.
  await expect(a.getByTitle("Account", { exact: true }).locator("img.avatar")).toBeVisible();
  await expect(a.getByTitle("Account", { exact: true })).toHaveText("Alice Glass");

  // Bob looks her up, sees both, and starts a conversation; she accepts.
  await startNew(b, "Chat with someone");
  await b.getByLabel("Who do you want to talk to?").fill(alice.userId);
  const found = b.getByRole("button", { name: /Alice Glass/ });
  await expect(found.locator("img")).toBeVisible();
  await found.click();
  await expect(composer(b)).toBeEnabled();
  await expandSection(a, "Invites");
  await row(a, /Invitation from/).click();
  await a.getByRole("button", { name: "Accept" }).click();
  await expect(composer(a)).toBeEnabled();
  await expect(messages(b).getByText("Alice Glass joined")).toBeVisible();

  // A picture; what is typed goes along as its caption.
  await composer(b).fill("the new glass");
  await b.locator('.composer input[type="file"]').setInputFiles(PICTURE);
  // Picked, it is shown above the box and nothing has gone out; "Send" sends it.
  const ready = b.getByRole("list", { name: "Files to send" });
  await expect(ready.getByRole("img", { name: "picture.png" })).toBeVisible();
  await expect(composer(b)).toHaveValue("the new glass");
  await expect(messages(b).getByRole("button", { name: /Show picture/ })).toHaveCount(0);
  // One picked by mistake is taken away again.
  await b.locator('.composer input[type="file"]').setInputFiles(WALL);
  await expect(ready.getByRole("listitem")).toHaveCount(2);
  await ready.getByRole("button", { name: "Remove wall.png" }).click();
  await expect(ready.getByRole("listitem")).toHaveCount(1);
  // What lies ready waits with its conversation, as the words do: there again, the picture
  // that shows it and all, when he has been elsewhere and comes back.
  await row(b, "Elsewhere").click();
  await expect(b.getByRole("heading", { name: "Elsewhere" })).toBeVisible();
  await expect(b.getByRole("list", { name: "Files to send" })).toHaveCount(0);
  await expect(composer(b)).toHaveValue("");
  await row(b, "Alice Glass").click();
  await expect(ready.getByRole("listitem")).toHaveCount(1);
  await expect(ready.getByRole("img", { name: "picture.png" })).toBeVisible();
  await expect.poll(() => ready.getByRole("img", { name: "picture.png" }).evaluate((img: HTMLImageElement) => img.naturalWidth)).toBeGreaterThan(0);
  await expect(composer(b)).toHaveValue("the new glass");
  await b.getByRole("button", { name: "Send", exact: true }).click();
  await expect(ready).toHaveCount(0);
  await expect(composer(b)).toHaveValue("");
  const picture = messages(a).getByRole("button", { name: "Show picture: the new glass" });
  await expect(picture.locator("img")).toBeVisible();
  await expect.poll(() => picture.locator("img").evaluate((img: HTMLImageElement) => img.naturalWidth)).toBe(64);
  await expect(messages(a).getByText("the new glass")).toBeVisible();
  // A click shows it by itself, over the whole window, with a bar over it as in Element X:
  // back, named after the conversation; its details,
  // which say who sent it, its name, kind and size; downloading it. Escape closes it.
  await picture.click();
  const viewer = a.getByRole("dialog", { name: "the new glass" });
  await expect(viewer.getByRole("img", { name: "the new glass" })).toBeVisible();
  expect(await viewer.evaluate((d) => [d.clientWidth, d.clientHeight])).toEqual([a.viewportSize()!.width, a.viewportSize()!.height]);
  const roomName = (await a.locator(".room > header h2").first().textContent())!.trim();
  await expect(viewer.getByRole("button", { name: `Back to ${roomName}` })).toBeVisible();
  await expect(viewer.getByRole("button", { name: "Download" })).toBeVisible();
  await viewer.getByRole("button", { name: "Details" }).click();
  const details = viewer.getByRole("region", { name: "Details" });
  for (const said of [bob.name, "picture.png", "image/png", "64 × 48"]) await expect(details).toContainText(said);
  await viewer.getByRole("button", { name: "Details" }).click();
  await expect(details).toHaveCount(0);
  await a.keyboard.press("Escape");
  await expect(viewer).toHaveCount(0);
  // Back closes it as well.
  await picture.click();
  await viewer.getByRole("button", { name: `Back to ${roomName}` }).click();
  await expect(viewer).toHaveCount(0);
  // Carried a little way it comes back; carried further and let go, it flies off and
  // the view is closed.
  await picture.click();
  const large = viewer.getByRole("img", { name: "the new glass" });
  const box = (await large.boundingBox())!;
  const middle = { x: box.x + box.width / 2, y: box.y + box.height / 2 };
  await a.mouse.move(middle.x, middle.y);
  await a.mouse.down();
  await a.mouse.move(middle.x + 30, middle.y + 20, { steps: 20 });
  await a.waitForTimeout(300); // slow: a short pull, not a fling
  await a.mouse.up();
  await expect.poll(async () => Math.round((await large.boundingBox())!.x)).toBe(Math.round(box.x));
  await expect(viewer).toHaveCount(1);
  await a.mouse.down();
  await a.mouse.move(middle.x - 160, middle.y + 60, { steps: 8 });
  await a.mouse.up();
  await expect(viewer).toHaveCount(0);
  // Bob sees his own picture too.
  await expect(messages(b).getByRole("button", { name: "Show picture: the new glass" }).locator("img")).toBeVisible();

  // A big picture goes with a thumbnail, which is what the conversation shows; the
  // picture itself is fetched for the large view. Its long caption wraps above it
  // instead of pushing the large view sideways.
  const wallCaption = "the whole wall, from the window on the left all the way to the door on the right, with the shelves, the old radiator and the paintings that hang above it";
  await composer(b).fill(wallCaption);
  await b.locator('.composer input[type="file"]').setInputFiles(WALL);
  await composer(b).press("Enter");
  const wall = messages(a).getByRole("button", { name: `Show picture: ${wallCaption}` });
  await expect(wall.locator("img")).toBeVisible();
  await expect.poll(() => wall.locator("img").evaluate((img: HTMLImageElement) => img.naturalWidth)).toBe(800);
  // In the conversation it is as wide as a message's words may be, up to 400 pixels and
  // 360 high, whatever its own size (as on Android): 400 by 300 for this one of 1600 by 1200.
  expect(await wall.evaluate((button) => [button.clientWidth, button.clientHeight])).toEqual([400, 300]);
  // (The test stands in for the system's sheet to share files with, which a browser on
  // this machine has none of. It notes what event was being answered when it was asked:
  // Safari opens the sheet only in the click itself, not once something has been waited for.)
  await a.evaluate(() => {
    const handed: [string, string, number, string | undefined][] = [];
    Object.assign(window, { handed });
    Object.defineProperty(navigator, "canShare", { configurable: true, value: (data: ShareData) => Boolean(data.files?.length) });
    Object.defineProperty(navigator, "share", {
      configurable: true,
      value: async (data: ShareData) => {
        const during = window.event?.type;
        handed.push(...(data.files ?? []).map((f): [string, string, number, string | undefined] => [f.name, f.type, f.size, during]));
      },
    });
  });
  await wall.click();
  const wallViewer = a.getByRole("dialog", { name: wallCaption });
  const wallLarge = wallViewer.getByRole("img", { name: wallCaption });
  await expect(wallLarge).toBeVisible();
  await expect.poll(() => wallLarge.evaluate((img: HTMLImageElement) => img.naturalWidth)).toBe(1600);
  // All of it fits the window, and the long caption does not push anything out of it.
  const shownWidth = () => wallLarge.evaluate((img) => img.getBoundingClientRect().width);
  const fitted = await shownWidth();
  expect(fitted).toBeLessThanOrEqual(a.viewportSize()!.width);
  expect(await wallViewer.evaluate((d) => d.scrollWidth - d.clientWidth)).toBe(0);
  // Zooming in makes it larger, zooming out again brings back the size that fits, and
  // turning it lays it on its side.
  await wallViewer.getByRole("button", { name: "Zoom in" }).click();
  expect(await shownWidth()).toBeCloseTo(fitted * 1.25, 0);
  await wallViewer.getByRole("button", { name: "Zoom out" }).click();
  expect(await shownWidth()).toBeCloseTo(fitted, 0);
  await expect(wallViewer.getByRole("button", { name: "Zoom out" })).toBeDisabled();
  const upright = await wallLarge.evaluate((img) => img.getBoundingClientRect().width > img.getBoundingClientRect().height);
  await wallViewer.getByRole("button", { name: "Turn right" }).click();
  expect(await wallLarge.evaluate((img) => img.getBoundingClientRect().width > img.getBoundingClientRect().height)).toBe(!upright);
  // Where the browser can share files, the picture itself is handed to its sheet, in the click.
  await wallViewer.getByRole("button", { name: "Share" }).click();
  await expect.poll(() => a.evaluate(() => (window as unknown as { handed: unknown[] }).handed)).toEqual([
    [basename(WALL), "image/png", statSync(WALL).size, "click"],
  ]);
  await wallViewer.getByRole("button", { name: /^Back to / }).click();
  await expect(wallViewer).toHaveCount(0);

  // The server holds neither the caption nor a readable file.
  const stored = await rawEvents(await apiToken(alice), (await joinedRooms(await apiToken(alice)))[0]!);
  expect(stored.filter((e) => e.type === "m.room.message")).toHaveLength(0);
  expect(JSON.stringify(stored)).not.toContain("the new glass");

  // A file that is not a picture is saved with its name and contents.
  await b.locator('.composer input[type="file"]').setInputFiles({
    name: "notes.txt",
    mimeType: "text/plain",
    buffer: Buffer.from("cobalt, potash, sand"),
  });
  await expect(b.getByRole("list", { name: "Files to send" })).toContainText("notes.txt");
  await b.getByRole("button", { name: "Send", exact: true }).click();
  const file = messages(a).getByRole("button", { name: /notes\.txt/ });
  // In one line, as on Android.
  await expect(file).toHaveText("File: notes.txt (20 bytes)");
  const [saved] = await Promise.all([a.waitForEvent("download"), file.click()]);
  expect(saved.suggestedFilename()).toBe("notes.txt");
  expect(readFileSync(await saved.path(), "utf8")).toBe("cobalt, potash, sand");

  // A video and a sound say how long they are, and play in place when asked to. They are
  // fetched only then.
  await b.locator('.composer input[type="file"]').setInputFiles([CLIP, TONE]);
  await b.getByRole("button", { name: "Send", exact: true }).click();
  const playVideo = messages(a).getByRole("button", { name: "Play video: clip.webm" });
  const playSound = messages(a).getByRole("button", { name: "Play sound: tone.ogg" });
  // A video shows as its still picture with a play button over it and its length in a corner.
  await expect(playVideo).toContainText("0:01");
  // A sound: play, its name and length, and "Save", as on Android.
  await expect(messages(a).locator(".sound").filter({ has: a.getByRole("button", { name: "Play sound: tone.ogg" }) })).toContainText("tone.ogg · 0:01");
  // A frame of the video stands in for it until it is played.
  await expect(playVideo.locator("img.poster")).toBeVisible();
  await expect(messages(a).locator("video, audio")).toHaveCount(0);
  for (const [button, element] of [
    [playVideo, "video"],
    [playSound, "audio"],
  ] as const) {
    await button.click();
    const player = messages(a).locator(element);
    // 2 and up: the browser has decoded enough to show or play where it stands.
    await expect.poll(() => player.evaluate((media: HTMLMediaElement) => media.readyState)).toBeGreaterThanOrEqual(2);
    expect(await player.evaluate((media: HTMLMediaElement) => media.duration)).toBeGreaterThan(0.5);
  }
  expect(await messages(a).locator("video").evaluate((video: HTMLVideoElement) => [video.videoWidth, video.videoHeight])).toEqual([
    160, 120,
  ]);

  // Bob deletes the sound he sent: it is gone for both, and the video stays.
  const sound = messages(b).getByRole("listitem").filter({ has: b.getByRole("button", { name: "Play sound: tone.ogg" }) });
  await sound.hover();
  await sound.getByRole("button", { name: "Delete" }).click();
  await sound.getByRole("alertdialog", { name: "Delete this message?" }).getByRole("button", { name: "Delete" }).click();
  await expect(messages(b).getByRole("button", { name: "Play sound: tone.ogg" })).toHaveCount(0);
  await expect(messages(a).locator("audio")).toHaveCount(0);
  await expect(messages(a).locator("video")).toHaveCount(1);
  await expect(messages(b).getByRole("button", { name: "Play video: clip.webm" })).toBeVisible();

  // Alice's picture is next to what she writes, and on the conversation in Bob's list.
  await say(a, "they look lovely");
  await expect(messages(b).getByText("they look lovely")).toBeVisible();
  await expect(messages(b).locator(".sender", { hasText: "Alice Glass" }).locator("img")).toBeVisible();
  await expect(row(b, "Alice Glass").locator("img")).toBeVisible();

  // A recording with no sound in it, as Safari gives one when its microphone gave nothing in
  // that time (a few bytes, which nothing can play), is not sent: as on Android and iOS, the
  // composer says that nothing was recorded.
  await b.evaluate(() => {
    const Real = MediaRecorder;
    (window as unknown as { realRecorder: typeof MediaRecorder }).realRecorder = Real;
    window.MediaRecorder = class extends Real {
      constructor(stream: MediaStream, options?: MediaRecorderOptions) {
        super(stream, options);
        // What the recorder made is held back, and the 5 bytes that begin a WebM file given
        // in its place.
        this.addEventListener("dataavailable", (event) => {
          if (!event.isTrusted) return;
          event.stopImmediatePropagation();
          const header = new Blob([new Uint8Array([0x1a, 0x45, 0xdf, 0xa3, 0x9f])], { type: "audio/webm" });
          this.dispatchEvent(new BlobEvent("dataavailable", { data: header }));
        });
      }
    };
  });
  await b.getByRole("button", { name: "Record a voice message" }).click();
  await expect(b.getByRole("status").filter({ hasText: "Recording" })).toBeVisible();
  await b.waitForTimeout(800);
  await b.getByRole("button", { name: "Send recording" }).click();
  await expect(b.getByRole("alert").filter({ hasText: "Nothing was recorded." })).toBeVisible();
  await b.evaluate(() => {
    window.MediaRecorder = (window as unknown as { realRecorder: typeof MediaRecorder }).realRecorder;
  });

  // A voice message, recorded here and played there. (Playwright's WebKit has a stand-in
  // microphone that takes a second or more to start giving sound on a busy Mac, where
  // Chromium's gives it at once: there a stream of the test's own is kept open from the moment
  // the stand-in gives sound, so that the 1.2 seconds recorded have sound in them.)
  const warm = b.context().browser()?.browserType().name() === "webkit";
  if (warm) {
    await b.evaluate(async () => {
      const stream = await navigator.mediaDevices.getUserMedia({ audio: true });
      (window as unknown as { warmStream: MediaStream }).warmStream = stream;
      const context = new AudioContext();
      const analyser = context.createAnalyser();
      context.createMediaStreamSource(stream).connect(analyser);
      const samples = new Float32Array(analyser.fftSize);
      for (;;) {
        analyser.getFloatTimeDomainData(samples);
        if (samples.some((sample) => sample !== 0)) break;
        await new Promise((resolve) => setTimeout(resolve, 20));
      }
      await context.close();
    });
  }
  await b.getByRole("button", { name: "Record a voice message" }).click();
  await expect(b.getByRole("status").filter({ hasText: "Recording" })).toBeVisible();
  await b.waitForTimeout(1200);
  await b.getByRole("button", { name: "Send recording" }).click();
  const voice = messages(a).getByRole("group", { name: /^Voice message, 0:0[1-3]$/ });
  await expect(voice).toBeVisible();
  if (warm) {
    await b.evaluate(() => (window as unknown as { warmStream: MediaStream }).warmStream.getTracks().forEach((track) => track.stop()));
  }
  // The one sent, and only that.
  await expect(messages(a).getByRole("group", { name: /^Voice message/ })).toHaveCount(1);
  await voice.getByRole("button", { name: "Play voice message" }).click();
  await expect(voice.getByRole("button", { name: "Pause voice message" })).toBeVisible();
  // Faster, as Element X has it: a click goes to the next speed, for the one playing too.
  await voice.getByRole("button", { name: "Playback speed: 1×" }).click();
  await expect(voice.getByRole("button", { name: "Playback speed: 1.5×" })).toBeVisible();
  await expect.poll(() => voice.locator("audio").evaluate((audio: HTMLAudioElement) => audio.playbackRate)).toBe(1.5);
});

// Answering a message, correcting one's own, reacting and deleting, as the other side sees it.
test("replies, edits, reactions and deleting", async ({ browser }) => {
  const run = runId();
  const alice = await register(`alice${run}`);
  const bob = await register(`bob${run}`);
  const a = await openPage(browser);
  const b = await openPage(browser);
  await signIn(a, alice);
  await signIn(b, bob);
  await startNew(a, "Chat with someone");
  await a.getByLabel("Who do you want to talk to?").fill(bob.userId);
  await a.getByRole("button", { name: bob.userId }).click();
  await expandSection(b, "Invites");
  await row(b, /Invitation from/).click();
  await b.getByRole("button", { name: "Accept" }).click();
  await expect(messages(a).getByText(`${bob.name} joined`)).toBeVisible();

  // Typing goes to the message wherever the last click was: on a line of the
  // conversation, or on a button such as the room's name.
  await messages(a).getByText(`${bob.name} joined`).click();
  await expect(composer(a)).not.toBeFocused();
  await a.keyboard.type("typed after a click elsewhere");
  await expect(composer(a)).toBeFocused();
  await expect(composer(a)).toHaveValue("typed after a click elsewhere");
  await a.keyboard.press("Enter");
  await expect(messages(b).getByText("typed after a click elsewhere")).toBeVisible();
  // But not while something else is being filled in.
  await a.locator(".sidebar").getByRole("button", { name: "Search", exact: true }).click();
  const searching = a.getByRole("complementary", { name: "Search" }).getByRole("searchbox");
  await searching.click();
  await a.keyboard.type("zz");
  await expect(searching).toHaveValue("zz");
  await expect(composer(a)).toHaveValue("");
  await a.getByRole("complementary", { name: "Search" }).getByRole("button", { name: "Close" }).click();

  /** The message with this text; an answer that quotes it does not count. */
  const message = (page: Page, text: string) =>
    messages(page).getByRole("listitem").filter({ has: page.locator(".text", { hasText: text }) });

  await say(a, "the kiln is at 800 degrees");
  await expect(message(b, "the kiln is at 800 degrees")).toBeVisible();

  // Bob answers it; Alice sees the answer with what it answers.
  await message(b, "the kiln is at 800 degrees").hover();
  await message(b, "the kiln is at 800 degrees").getByRole("button", { name: "Reply" }).click();
  // What is answered is in a card at the top of the box, inside it, as in Element X (and
  // on Android): the sender over the words.
  const answering = b.getByRole("group", { name: `Replying to ${alice.name}: the kiln is at 800 degrees` });
  await expect(answering).toBeVisible();
  await expect(b.locator(".composer .box .drafting")).toContainText(alice.name);
  await expect(b.locator(".composer .box .drafting")).toContainText("the kiln is at 800 degrees");
  const card = (await answering.boundingBox())!;
  const field = (await composer(b).boundingBox())!;
  expect(card.y + card.height).toBeLessThanOrEqual(field.y + 1);
  await say(b, "too hot for the blue");
  await expect(b.getByRole("group", { name: /^Replying to/ })).toHaveCount(0);
  const quote = message(a, "too hot for the blue").getByRole("button", { name: /the kiln is at 800 degrees/ });
  await expect(quote).toHaveText(`${alice.name}the kiln is at 800 degrees`);
  expect(await quote.evaluate((button) => {
    const style = getComputedStyle(button);
    return { width: style.borderInlineStartWidth, line: style.borderInlineStartStyle, radius: style.borderRadius };
  })).toEqual({ width: "2px", line: "solid", radius: "0px" });
  await quote.press("Enter");
  await expect(message(a, "the kiln is at 800 degrees")).toHaveClass(/found/);

  // Alice corrects her message; Bob sees the new words, marked as edited.
  await message(a, "the kiln is at 800 degrees").hover();
  await message(a, "the kiln is at 800 degrees").getByRole("button", { name: "Edit" }).click();
  await expect(composer(a)).toHaveValue("the kiln is at 800 degrees");
  await composer(a).fill("the kiln is at 780 degrees");
  await a.getByRole("button", { name: "Save" }).click();
  await expect(message(b, "the kiln is at 780 degrees")).toContainText("edited");
  // What it said before, at the other side: from "More", the message's menu.
  await message(b, "the kiln is at 780 degrees").locator(".text").first().hover();
  await message(b, "the kiln is at 780 degrees").getByRole("button", { name: "More", exact: true }).click();
  await b.getByRole("menu", { name: "Message actions" }).getByRole("menuitem", { name: "Earlier versions" }).click();
  const versions = b.getByRole("dialog", { name: "Earlier versions" }).getByRole("list", { name: "Earlier versions" });
  await expect(versions.getByRole("listitem")).toHaveCount(2);
  await expect(versions.getByRole("listitem").first()).toContainText("the kiln is at 800 degrees");
  await expect(versions.getByRole("listitem").last()).toContainText("the kiln is at 780 degrees");
  await b.keyboard.press("Escape");
  await expect(versions).toHaveCount(0);
  await expect(message(b, "the kiln is at 800 degrees")).toHaveCount(0);
  // Bob may answer and react to it, but not change it. Delete it he may: in a
  // conversation of two, both keep order, as Matrix sets such a room up.
  await message(b, "the kiln is at 780 degrees").hover();
  await expect(message(b, "the kiln is at 780 degrees").getByRole("button", { name: "Edit" })).toHaveCount(0);
  await expect(message(b, "the kiln is at 780 degrees").getByRole("button", { name: "Delete" })).toHaveCount(1);

  // Bob reacts; Alice joins in with a click on his reaction, and takes it back again.
  await message(b, "the kiln is at 780 degrees").getByRole("button", { name: "React", exact: true }).click();
  await message(b, "the kiln is at 780 degrees").getByRole("button", { name: "React with 👍" }).click();
  const atAlice = message(a, "the kiln is at 780 degrees");
  await expect(atAlice.getByRole("button", { name: "👍, 1" })).toHaveAttribute("aria-pressed", "false");
  await atAlice.getByRole("button", { name: "👍, 1" }).click();
  await expect(message(b, "the kiln is at 780 degrees").getByRole("button", { name: "👍, 2" })).toHaveAttribute("aria-pressed", "true");
  // Who gave it: both by name on the reaction itself, and listed with a right click,
  // where a name leads to who it is.
  const both = message(b, "the kiln is at 780 degrees").getByRole("button", { name: "👍, 2" });
  await expect(both).toHaveAttribute("title", new RegExp(`${alice.name}.*${bob.name}|${bob.name}.*${alice.name}`));
  await both.click({ button: "right" });
  const who = b.getByRole("dialog", { name: "Reactions" });
  const listed = who.getByRole("tabpanel", { name: "All" });
  await expect(listed.getByRole("button", { name: new RegExp(`^${alice.name} thumbs up$`) })).toHaveAttribute("title", `About ${alice.name}`);
  await expect(listed.getByRole("button", { name: new RegExp(`^${bob.name} thumbs up You$`) })).toHaveAttribute("title", `About ${bob.name}`);
  await who.getByRole("button", { name: "Close" }).click();
  await expect(who).toHaveCount(0);
  await atAlice.getByRole("button", { name: "👍, 2" }).click();
  await expect(message(b, "the kiln is at 780 degrees").getByRole("button", { name: "👍, 1" })).toBeVisible();

  // "/me" says what one does, and reads with one's name before it on both sides; a
  // command that is not known is not sent, and stays in the box with the reason.
  await composer(b).fill("/me opens the kiln");
  await composer(b).press("Enter");
  await expect(message(a, "opens the kiln").getByText(`${bob.name} opens the kiln`)).toBeVisible();
  await expect(message(b, "opens the kiln").getByText(`${bob.name} opens the kiln`)).toBeVisible();
  await expect(messages(a).getByText("/me")).toHaveCount(0);
  // And "/slap", as mIRC had it: the trout, said of the one who is named.
  await composer(b).fill("/slap Alice");
  await composer(b).press("Enter");
  await expect(message(a, "large trout").getByText(`${bob.name} slaps Alice around a bit with a large trout`)).toBeVisible();
  await composer(b).fill("/frobnicate the kiln");
  await composer(b).press("Enter");
  await expect(b.getByText("/frobnicate is not a command here", { exact: false })).toBeVisible();
  await expect(composer(b)).toHaveValue("/frobnicate the kiln");
  await composer(b).fill("");

  // The first letters of a name and Tab complete it, as in Element and on IRC: with a
  // colon when it stands first. The message then names that person, as after "@".
  await composer(b).fill(alice.name.slice(0, 3));
  await composer(b).press("Tab");
  await expect(composer(b)).toHaveValue(`@${alice.name}: `);
  await composer(b).pressSequentially("and so says ");
  await composer(b).pressSequentially(alice.name.slice(0, 2).toUpperCase());
  await composer(b).press("Tab");
  await expect(composer(b)).toHaveValue(`@${alice.name}: and so says @${alice.name} `);
  await composer(b).press("Enter");
  await expect(message(a, "and so says")).toHaveClass(/highlighted/);
  await expect(message(a, "and so says").getByRole("link").first()).toHaveAttribute("href", `https://matrix.to/#/${alice.userId}`);

  // The reactions to pick from open under the message; under the last one, the list
  // moves up so that they are not behind the box to write in.
  const last = message(b, "and so says");
  const roomy = b.viewportSize()!;
  await b.setViewportSize({ width: roomy.width, height: 420 }); // so low that the list is full
  await last.locator(".text").first().hover();
  await last.getByRole("button", { name: "React", exact: true }).click();
  const offered = last.getByRole("group", { name: "Pick a reaction" });
  await expect(offered).toBeVisible();
  await expect(offered).toBeInViewport({ ratio: 0.95 });
  await last.getByRole("button", { name: "React", exact: true }).click();
  await expect(offered).toHaveCount(0);
  await b.setViewportSize(roomy);

  // Any other emoji is behind the quick ones, in a picker that is searched by name.
  await message(b, "the kiln is at 780 degrees").locator(".text").first().hover();
  await message(b, "the kiln is at 780 degrees").getByRole("button", { name: "React", exact: true }).click();
  await message(b, "the kiln is at 780 degrees").getByRole("button", { name: "More reactions" }).click();
  const emoji = b.getByRole("dialog", { name: "Emoji" });
  await expect(emoji.getByRole("button", { name: "grinning face", exact: true })).toBeInViewport();
  // All of them in one list, group after group under its name; the row above goes to a
  // group, and marks it.
  await expect(emoji.getByRole("heading", { name: "Food & Drink" })).toHaveCount(1);
  await expect(emoji.getByRole("button", { name: "hot dog", exact: true })).not.toBeInViewport();
  await emoji.getByRole("tab", { name: "Food & Drink" }).click();
  await expect(emoji.getByRole("button", { name: "hot dog", exact: true })).toBeInViewport();
  await expect(emoji.getByRole("button", { name: "grinning face", exact: true })).not.toBeInViewport();
  await expect(emoji.getByRole("tab", { name: "Food & Drink" })).toHaveAttribute("aria-selected", "true");
  await emoji.getByLabel("Search emoji").fill("fire");
  await emoji.getByRole("button", { name: "fire", exact: true }).click();
  await expect(emoji).toHaveCount(0);
  await expect(atAlice.getByRole("button", { name: "🔥, 1" })).toBeVisible();
  // The same picker puts emoji into a message, where the caret stands, and stays for more.
  await composer(b).fill("hot!");
  // (To the start by the arrow, which goes there on every system: on a Mac, Home only
  // scrolls.)
  for (let step = 0; step < "hot!".length; step++) await composer(b).press("ArrowLeft");
  await b.getByRole("button", { name: "Emoji", exact: true }).click();
  await expect(emoji.getByRole("heading", { name: "Picked most often" })).toBeVisible();
  await emoji.getByLabel("Search emoji").fill("fire engine");
  await emoji.getByLabel("Search emoji").press("Enter");
  await emoji.getByRole("button", { name: "fire engine", exact: true }).click();
  await expect(composer(b)).toHaveValue("🚒🚒hot!");
  await b.keyboard.press("Escape");
  await expect(emoji).toHaveCount(0);
  await composer(b).fill("");
  // Those picked are the account's: on another device of Bob's, the same, the most often
  // picked first (the fire engine, twice).
  const b2 = await openPage(browser);
  await signIn(b2, bob);
  await row(b2, alice.name).click();
  await b2.getByRole("button", { name: "Emoji", exact: true }).click();
  const often = b2.getByRole("dialog", { name: "Emoji" }).getByRole("group", { name: "Picked most often" });
  await expect(often.getByRole("button").first()).toHaveAccessibleName("fire engine");
  await expect(often.getByRole("button", { name: "fire", exact: true })).toBeVisible();
  await b2.keyboard.press("Escape");
  await message(b, "too hot for the blue").hover();
  await message(b, "too hot for the blue").getByRole("button", { name: "Delete" }).click();
  await b.getByRole("alertdialog", { name: "Delete this message?" }).getByRole("button", { name: "Delete" }).click();
  await expect(messages(a).getByText("too hot for the blue")).toHaveCount(0);
  await expect(messages(a).getByText("Message deleted")).toBeVisible();
  await expect(messages(b).getByText("Message deleted")).toBeVisible();
});

// The reactions one touch away under a message are the emoji picked most often (of those
// picked as often, the latest first), then the usual ones: six, each once. A reaction from
// them counts as picked, as one from all the emoji does; and those picked are the account's,
// from every device. (As Android's QuickReactionsTest and iOS's QuickReactionTests.)
test("the reactions one touch away are those picked most often, then the usual ones", async ({ browser }) => {
  const run = runId();
  const ria = await register(`ria${run}`);
  const sol = await register(`sol${run}`);
  // Another device of Ria's, over the API, for what the account keeps.
  const elsewhere = await apiToken(ria);
  const solToken = await apiToken(sol);
  const roomId = await createPlainRoom(solToken, `Glazes ${run}`, [ria]);
  await sendRaw(solToken, roomId, { msgtype: "m.text", body: "the celadon came out well" });
  const a = await openPage(browser);
  await signIn(a, ria);
  await expandSection(a, "Invites");
  await row(a, /Invitation from/).click();
  await a.getByRole("button", { name: "Accept" }).click();
  const said = messages(a).locator("li.message").filter({ hasText: "the celadon came out well" });
  await expect(said).toBeVisible();
  const quick = said.getByRole("group", { name: "Pick a reaction" });
  /** Opens the reactions one touch away under the message afresh. */
  const open = async () => {
    await said.locator(".text").first().hover();
    if (await quick.isVisible()) await said.getByRole("button", { name: "React", exact: true }).click();
    await expect(quick).toHaveCount(0);
    await said.getByRole("button", { name: "React", exact: true }).click();
    await expect(quick).toBeVisible();
  };
  /** The reactions one touch away, in order, and after them the way to all the others (three dots drawn). */
  const offering = (keys: string[], options?: { timeout: number }) => expect(quick.getByRole("button")).toHaveText([...keys, ""], options);
  /** Reacts with the emoji of that name, from all of them. */
  const pick = async (name: string) => {
    await open();
    await said.getByRole("button", { name: "More reactions" }).click();
    const emoji = a.getByRole("dialog", { name: "Emoji" });
    await emoji.getByLabel("Search emoji").fill(name);
    await emoji.getByRole("button", { name, exact: true }).click();
    await expect(emoji).toHaveCount(0);
  };

  // Nothing picked yet: the usual six, as they always were.
  await open();
  await offering(["👍", "❤️", "😂", "🎉", "😮", "😢"]);
  // Picked twice on another device: the account keeps it, and it comes first here.
  await setAccountData(elsewhere, ria.userId, "io.element.recent_emoji", { recent_emoji: [["🦊", 2]] });
  await expect(async () => {
    await open();
    await offering(["🦊", "👍", "❤️", "😂", "🎉", "😮"], { timeout: 1000 });
  }).toPass({ timeout: 30_000 });
  // Picked once from all the emoji, just now: after the one picked twice, which stays first,
  // and before the usual ones, the last of which makes way.
  await pick("rocket");
  await expect(said.getByRole("button", { name: "🚀, 1" })).toBeVisible();
  await open();
  await offering(["🦊", "🚀", "👍", "❤️", "😂", "🎉"]);
  // One of the usual ones, picked once: as often as the rocket and later, so before it; and
  // not twice.
  await pick("red heart");
  await expect(said.getByRole("button", { name: "❤️, 1" })).toBeVisible();
  await open();
  await offering(["🦊", "❤️", "🚀", "👍", "😂", "🎉"]);
  // One of the reactions one touch away counts as picked too, at once: the heart a second
  // time (which takes the reaction back), as often as the fox now and later, so first.
  await quick.getByRole("button", { name: "React with ❤️" }).click();
  await expect(quick).toHaveCount(0);
  await expect(said.getByRole("button", { name: "❤️, 1" })).toHaveCount(0);
  await open();
  await offering(["❤️", "🦊", "🚀", "👍", "😂", "🎉"]);
  // Kept with the account, for every device, as Element keeps them: the latest first, each
  // with how often it was picked.
  await expect
    .poll(async () => (await accountData(elsewhere, ria.userId, "io.element.recent_emoji"))?.recent_emoji)
    .toEqual([
      ["❤️", 2],
      ["🚀", 1],
      ["🦊", 2],
    ]);
});

// Markdown goes out as formatting; web addresses are links that open outside the app; and
// HTML written by someone else cannot run anything here.
test("formatted text, links, and HTML that means harm", async ({ browser }) => {
  const run = runId();
  const alice = await register(`alice${run}`);
  const bob = await register(`bob${run}`);
  const a = await openPage(browser);
  const b = await openPage(browser);
  await signIn(a, alice);
  await signIn(b, bob);
  await startNew(a, "Chat with someone");
  await a.getByLabel("Who do you want to talk to?").fill(bob.userId);
  await a.getByRole("button", { name: bob.userId }).click();
  await expandSection(b, "Invites");
  await row(b, /Invitation from/).click();
  await b.getByRole("button", { name: "Accept" }).click();
  await expect(messages(a).getByText(`${bob.name} joined`)).toBeVisible();

  await say(a, "**done**: the `kiln` log is at https://example.org/kiln (see page 2).");
  await expect(messages(b).locator("strong", { hasText: "done" })).toBeVisible();
  await expect(messages(b).locator("code", { hasText: "kiln" })).toBeVisible();
  const formattedLink = messages(b).getByRole("link", { name: "https://example.org/kiln" });
  await expect(formattedLink).toHaveAttribute("href", "https://example.org/kiln");
  await expect(formattedLink).toHaveAttribute("target", "_blank");
  await expect(formattedLink).toHaveAttribute("rel", "noopener noreferrer");

  // What stands by itself keeps Element's distances: 16px under a paragraph, none under
  // the last thing in a message, a quarter of the letters' size between the things of a
  // list (15px, in the Inter that conversations come in).
  await say(a, "first of two\n\nsecond of two\n\n- **one** thing\n- another thing");
  const gaps = (selector: string, text: string) =>
    messages(b)
      .locator(selector, { hasText: text })
      .last()
      .evaluate((el) => [getComputedStyle(el).marginTop, getComputedStyle(el).marginBottom]);
  await expect(messages(b).locator(".formatted li", { hasText: "another thing" })).toBeVisible();
  expect(await gaps(".formatted p", "first of two")).toEqual(["0px", "16px"]);
  expect(await gaps(".formatted p", "second of two")).toEqual(["0px", "16px"]);
  expect(await gaps(".formatted ul", "another thing")).toEqual(["0px", "0px"]);
  expect(await gaps(".formatted li", "another thing")).toEqual(["3.75px", "0px"]);

  // Without any formatting, addresses are links all the same; the full stop is not part of one.
  await say(a, "plain words, and https://example.org/plain.");
  const plainLink = messages(b).getByRole("link", { name: "https://example.org/plain" });
  await expect(plainLink).toHaveAttribute("href", "https://example.org/plain");
  await expect(plainLink).toHaveAttribute("rel", "noopener noreferrer");
  // An address written from www. on is a link too, to https (as other clients show it).
  await say(a, "lunch spot: www.example.org/lunch.");
  const spotLink = messages(b).getByRole("link", { name: "www.example.org/lunch" });
  await expect(spotLink).toHaveAttribute("href", "https://www.example.org/lunch");

  // What another client could send: every way of running a script that HTML knows.
  const token = await apiToken(alice);
  const [room] = await joinedRooms(token);
  await sendRaw(token, room!, {
    msgtype: "m.text",
    body: "from another client",
    format: "org.matrix.custom.html",
    formatted_body:
      '<b onclick="window.harmed = 1">from another client</b>' +
      "<script>window.harmed = 1</script>" +
      '<img src="x" onerror="window.harmed = 1">' +
      '<a href="javascript:window.harmed = 1">tempting</a>' +
      '<iframe src="javascript:parent.harmed = 1"></iframe>' +
      '<svg onload="window.harmed = 1"></svg>',
  });
  const hostile = messages(b).getByRole("listitem").filter({ hasText: "from another client" });
  await expect(hostile.locator("b", { hasText: "from another client" })).toBeVisible();
  await hostile.getByText("tempting").click();
  await hostile.locator("b").click();
  // The drawings on the buttons beside a message are the page's own.
  expect(await hostile.locator("script, img, iframe, svg:not(.icon), [onclick], [onerror], [onload], a[href^='javascript']").count()).toBe(0);
  expect(await b.evaluate(() => (window as unknown as { harmed?: number }).harmed)).toBeUndefined();
});

// What anyone in a room may send with the name of something every object in JavaScript has
// ("valueOf", "constructor", "__proto__"), as a message or as a kind of state: words, in the
// conversation and in the list of rooms, and the page goes on. (Looked up as is among the
// words the page has for the core's, such a message took the whole page down, at every load.)
test("a message or state named like what every object has is only words", async ({ browser }) => {
  const run = runId();
  const ria = await register(`ria${run}`);
  const sol = await register(`sol${run}`);
  const solToken = await apiToken(sol);
  const roomId = await createPlainRoom(solToken, `Proto ${run}`, [ria]);
  for (const type of ["valueOf", "constructor", "__proto__", "toString"]) await sendState(solToken, roomId, type, "", { said: true });
  const bodies = ["valueOf", "constructor", "__proto__", "hasOwnProperty"];
  await sendRaw(solToken, roomId, { msgtype: "m.text", body: "hello" });
  const a = await openPage(browser);
  await signIn(a, ria);
  await expandSection(a, "Invites");
  await row(a, /Invitation from/).click();
  await a.getByRole("button", { name: "Accept" }).click();
  await expect(messages(a).locator("li.message").filter({ hasText: "hello" })).toBeVisible();
  // (Sent after she joined: the last of them is what the list of rooms says of the room.)
  for (const body of bodies) await sendRaw(solToken, roomId, { msgtype: "m.text", body });
  for (const body of bodies) await expect(messages(a).locator("li.message").filter({ hasText: body })).toBeVisible();
  await expect(row(a, `Proto ${run}`)).toContainText("hasOwnProperty");
  // A kind of state the page has no words for is not drawn; least of all as "[object Object]".
  await expect(messages(a).getByText("[object Object]")).toHaveCount(0);
});

/** Gives `user` the display name `name`, as another client could. */
async function nameAs(token: string, user: User, name: string): Promise<void> {
  const answer = await fetch(`${LAB}/_matrix/client/v3/profile/${encodeURIComponent(user.userId)}/displayname`, {
    method: "PUT",
    headers: { "Content-Type": "application/json", Authorization: `Bearer ${token}` },
    body: JSON.stringify({ displayname: name }),
  });
  expect(answer.ok).toBe(true);
}

// A name that runs right to left, or that leaves a direction open (an override, RLO), stays
// in a place of its own in the sentences the app makes of it: isolated, between FSI and PDI,
// and without what it opens and never closes (the core takes that out). A name in Hebrew made
// "joined" read before it, and an override reversed the app's words after the name; in a
// file's name it hid the ending ("photo<RLO>gnp.apk" read "photokpa.png"). Two people of the
// same name are told apart by their Matrix IDs beside it (the SDK's word that they share it).
test("names that run the other way stay in their place, and two of the same name are told apart", async ({ browser }) => {
  const run = runId();
  const ria = await register(`ria${run}`);
  const sol = await register(`sol${run}`);
  const tom = await register(`tom${run}`);
  const uma = await register(`uma${run}`);
  const riaToken = await apiToken(ria);
  const solToken = await apiToken(sol);
  const tomToken = await apiToken(tom);
  const umaToken = await apiToken(uma);
  await nameAs(solToken, sol, "שרה‮");
  await nameAs(tomToken, tom, `Twin ${run}`);
  await nameAs(umaToken, uma, `Twin ${run}`);
  const roomId = await createPlainRoom(riaToken, `Names ${run}`, [sol, tom, uma]);
  for (const token of [solToken, tomToken, umaToken]) await joinRoom(token, roomId);
  await sendRaw(solToken, roomId, { msgtype: "m.file", body: "photo‮gnp.apk", url: "mxc://example.org/nothing" });
  await sendRaw(tomToken, roomId, { msgtype: "m.text", body: "hello from the first twin" });
  await sendRaw(umaToken, roomId, { msgtype: "m.text", body: "hello from the second twin" });
  const a = await openPage(browser);
  await signIn(a, ria);
  await row(a, `Names ${run}`).click();
  await expect(messages(a).getByText("hello from the second twin")).toBeVisible();

  // Isolated, and without the override.
  await expect(messages(a).locator("li.narration").filter({ hasText: "⁨שרה⁩ joined" })).toBeVisible();
  await expect(messages(a).locator("li.narration").filter({ hasText: "‮" })).toHaveCount(0);
  await expect(messages(a).getByRole("button", { name: /photognp\.apk/ })).toBeVisible();
  await expect(messages(a).getByText("‮")).toHaveCount(0);

  // Who is who, where two have the same name.
  const first = messages(a).locator("li.message").filter({ hasText: "hello from the first twin" });
  const second = messages(a).locator("li.message").filter({ hasText: "hello from the second twin" });
  await expect(first.locator(".sender-name")).toHaveText(`Twin ${run} (${tom.userId})`);
  await expect(second.locator(".sender-name")).toHaveText(`Twin ${run} (${uma.userId})`);
});

// A link's preview card says where the link really leads beside what the page calls itself
// (which a page chooses as it likes), and it is the preview of the link the message shows:
// a formatted message whose words name one page and whose link leads to another gets the
// preview of where the link leads, as the card leads there too.
test("a link's preview names its host, and is of the link the message shows", async ({ browser }) => {
  const run = runId();
  const ann = await register(`ann${run}`);
  const bob = await register(`bob${run}`);
  const annToken = await apiToken(ann);
  const bobToken = await apiToken(bob);
  const roomId = await createPlainRoom(bobToken, `Links ${run}`, [ann]);
  await joinRoom(annToken, roomId);
  const a = await openPage(browser);
  const asked: string[] = [];
  await a.context().route(/\/media\/preview_url/, (route) => {
    asked.push(route.request().url());
    return route.fulfill({ json: { "og:title": "Your bank", "og:site_name": "Glass Bank" } });
  });
  await sendRaw(bobToken, roomId, {
    msgtype: "m.text",
    body: "pay at https://glass.example.org/pay",
    format: "org.matrix.custom.html",
    formatted_body: 'pay at <a href="https://kiln.example.net/pay">https://glass.example.org/pay</a>',
  });
  await signIn(a, ann);
  await row(a, `Links ${run}`).click();
  const card = messages(a).getByRole("link", { name: "Preview: Your bank" });
  await expect(card).toBeVisible();
  await expect(card).toHaveAttribute("href", "https://kiln.example.net/pay");
  await expect(card).toContainText("Glass Bank · kiln.example.net");
  expect(asked.every((url) => url.includes(encodeURIComponent("https://kiln.example.net/pay")))).toBe(true);
});

// A file from someone else that the browser could show as a page of this site (a web page,
// an SVG picture, which can hold scripts) is only ever bytes to be saved: the app gives it no
// type a browser would show. Pictures made of dots, videos and sounds keep the type they came
// with.
test("a file from someone else is shown only as a picture, a video or a sound", async ({ browser }) => {
  const run = runId();
  const ann = await register(`ann${run}`);
  const bob = await register(`bob${run}`);
  const annToken = await apiToken(ann);
  const bobToken = await apiToken(bob);
  const roomId = await createPlainRoom(bobToken, `Files ${run}`, [ann]);
  await joinRoom(annToken, roomId);
  const upload = async (bytes: Buffer, type: string) => {
    const answer = await fetch(`${LAB}/_matrix/media/v3/upload`, {
      method: "POST",
      headers: { "Content-Type": type, Authorization: `Bearer ${bobToken}` },
      body: new Uint8Array(bytes),
    });
    return ((await answer.json()) as { content_uri: string }).content_uri;
  };
  const page = await upload(Buffer.from("<script>parent.harmed = 1</script><p>hi</p>"), "text/html");
  const svg = await upload(Buffer.from('<svg xmlns="http://www.w3.org/2000/svg"><script>harmed = 1</script></svg>'), "image/svg+xml");
  const png = await upload(readFileSync(PICTURE), "image/png");
  await sendRaw(bobToken, roomId, { msgtype: "m.file", body: "page.html", url: page, info: { mimetype: "text/html" } });
  await sendRaw(bobToken, roomId, { msgtype: "m.file", body: "drawing.svg", url: svg, info: { mimetype: "image/svg+xml" } });
  await sendRaw(bobToken, roomId, { msgtype: "m.file", body: "picture.png", url: png, info: { mimetype: "image/png" } });
  const a = await openPage(browser);
  // Each blob the page makes, by its type.
  await a.addInitScript(() => {
    const made: string[] = [];
    (window as unknown as { blobTypes: string[] }).blobTypes = made;
    const original = URL.createObjectURL.bind(URL);
    URL.createObjectURL = (thing: Blob | MediaSource) => {
      if (thing instanceof Blob) made.push(thing.type);
      return original(thing);
    };
  });
  await signIn(a, ann);
  await row(a, `Files ${run}`).click();
  const typeOf = async (name: string) => {
    const before = await a.evaluate(() => (window as unknown as { blobTypes: string[] }).blobTypes.length);
    const [download] = await Promise.all([a.waitForEvent("download"), messages(a).getByRole("button", { name: new RegExp(name.replace(".", "\\.")) }).click()]);
    expect(download.suggestedFilename()).toBe(name);
    return a.evaluate((n) => (window as unknown as { blobTypes: string[] }).blobTypes[n], before);
  };
  expect(await typeOf("page.html")).toBe("application/octet-stream");
  expect(await typeOf("drawing.svg")).toBe("application/octet-stream");
  expect(await typeOf("picture.png")).toBe("image/png");
});

// An address that a server gives the app to open (its account page, where it asks to allow a
// reset of the identity, its sign-in page) is opened only as a page on the web: never as a
// `javascript:` address, which would run in the app's own page, nor as another scheme.
test("only a web page is opened of what a server gives to open", async ({ page }) => {
  await page.goto("/");
  const checked = await page.evaluate(async () => {
    const module = "/src/webAddress.ts";
    const { webAddress } = (await import(/* @vite-ignore */ module)) as { webAddress: (a: string) => string | undefined };
    return ["javascript:alert(1)", "JavaScript:alert(1)", "data:text/html,<script>1</script>", "intent://x#Intent;end", "", "https://example.org/account", "http://localhost:38010/account"].map(webAddress);
  });
  expect(checked).toEqual([undefined, undefined, undefined, undefined, undefined, "https://example.org/account", "http://localhost:38010/account"]);
});

// A block of code keeps the lines its writer wrote, and a line too long for the message is
// broken where it reaches the block's edge, rather than scrolled sideways (as in Slack). A button in the block's corner copies the block, and nothing
// else of the message, and covers none of its lines; on a touch screen it takes a touch
// 48 px each way. A long press (a right click) on it is the message's, as anywhere on it.
// Where a message holds exactly one block, its menu copies that too. On a device's screen.
test("a block of code breaks its long lines, and a button in it copies it alone", async ({ browser }) => {
  const run = runId();
  const ann = await register(`codeann${run}`);
  const ben = await register(`codeben${run}`);
  const benToken = await apiToken(ben);
  const roomId = await createPlainRoom(benToken, `Kiln code ${run}`, [ann]);
  await joinRoom(await apiToken(ann), roomId);
  const code =
    "fn fire(kiln: &mut Kiln) {\n" +
    "    let fired = kiln.fire(cone_six, reduction, glaze_blue, glaze_white, kept_for_hours, cooled_slowly);\n" +
    '    log("https://example.org/kilns/the-big-one/firings/2026-11-27/cone-six-reduction-glaze-blue-and-white");\n' +
    "}";
  const escaped = (text: string) => text.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");
  await sendRaw(benToken, roomId, {
    msgtype: "m.text",
    body: `The firing, with cone_six:\n\n\`\`\`rust\n${code}\n\`\`\``,
    format: "org.matrix.custom.html",
    formatted_body: `<p>The firing, with <code>cone_six</code>:</p>\n<pre><code class="language-rust">${escaped(code)}\n</code></pre>\n`,
  });
  await sendRaw(benToken, roomId, {
    msgtype: "m.text",
    body: "Two blocks: first(1); and second(2);",
    format: "org.matrix.custom.html",
    formatted_body: "<p>Two blocks:</p>\n<pre><code>first(1);\n</code></pre>\n<p>and</p>\n<pre><code>second(2);\n</code></pre>\n",
  });
  const a = await openPage(browser, undefined, { hasTouch: true, isMobile: true, viewport: { width: 390, height: 844 } });
  await allowClipboard(a);
  await signIn(a, ann);
  await row(a, `Kiln code ${run}`).click();
  const message = messages(a).locator("li.message").filter({ hasText: "The firing, with" });
  const block = message.locator("pre");
  await expect(block).toBeVisible();
  await expect(messages(a).locator("li.message").filter({ hasText: "Two blocks" })).toBeVisible();

  // Nothing to scroll sideways: the block is as wide as the message's ground lets it be,
  // and no wider, and its words stay inside it; its lines are those that were written, the
  // long ones broken, more lines shown than written.
  const look = await block.evaluate((pre) => {
    const words = pre.querySelector("code")!;
    const range = document.createRange();
    range.selectNodeContents(words);
    const rects = [...range.getClientRects()];
    const box = pre.getBoundingClientRect();
    return {
      inside: rects.every((r) => r.left >= box.left && r.right <= box.right),
      whiteSpace: getComputedStyle(pre).whiteSpace,
      overflowX: getComputedStyle(pre).overflowX,
      text: words.textContent,
      lines: new Set(rects.map((r) => Math.round(r.top))).size,
      right: Math.max(...rects.map((r) => r.right)),
    };
  });
  expect(look.inside).toBe(true);
  expect(look.whiteSpace).toBe("pre-wrap");
  expect(look.overflowX).toBe("visible");
  expect(look.text).toBe(`${code}\n`);
  expect(look.lines).toBeGreaterThan(code.split("\n").length + 1);
  const ground = (await message.locator(".bubble").boundingBox())!;
  const blockBox = (await block.boundingBox())!;
  expect(blockBox.x + blockBox.width).toBeLessThanOrEqual(ground.x + ground.width);
  expect(ground.x + ground.width).toBeLessThanOrEqual(390);
  // Code among words is as it was: on a line of its own words, not kept apart.
  expect(await message.locator("p code").evaluate((el) => getComputedStyle(el).whiteSpace)).toBe("normal");

  // The button, in the block's top right corner, beside the lines rather than over them;
  // drawn 32 px, and taking a touch 48 px each way.
  const button = block.getByRole("button", { name: "Copy code" });
  await expect(button).toBeVisible();
  const at = (await button.boundingBox())!;
  expect(Math.round(at.width)).toBe(32);
  expect(Math.round(at.height)).toBe(32);
  expect(Math.abs(blockBox.x + blockBox.width - (at.x + at.width) - 2)).toBeLessThan(1.01);
  expect(Math.abs(at.y - blockBox.y - 2)).toBeLessThan(1.01);
  expect(look.right).toBeLessThanOrEqual(at.x);
  const missed = await button.evaluate((e) => {
    const box = e.getBoundingClientRect();
    const [x, y] = [box.left + box.width / 2, box.top + box.height / 2];
    const off: string[] = [];
    for (const dx of [-23, 0, 23])
      for (const dy of [-23, 0, 23]) {
        const there = document.elementFromPoint(x + dx, y + dy);
        if (!there || !(there === e || e.contains(there))) off.push(`${dx},${dy}: ${there?.outerHTML.slice(0, 60)}`);
      }
    return off;
  });
  expect(missed).toEqual([]);

  // A touch on it copies the block's words as they were written, and nothing else; the
  // toast says so. It is no touch on the message: that would mark it, and bring its
  // actions up and keep them (the button has the focus, as anything touched in a message).
  await a.evaluate(() => navigator.clipboard.writeText("before"));
  await button.tap();
  await expect(toast(a)).toHaveText("Code copied.");
  expect(await a.evaluate(async () => JSON.stringify(await navigator.clipboard.readText()))).toBe(JSON.stringify(code));
  await expect(message).not.toHaveAttribute("data-touched");
  await expect(a.getByRole("menu")).toHaveCount(0);
  // Copied out of a selection of the whole message, the button adds nothing.
  await message.locator(".text.formatted").evaluate((el) => {
    const range = document.createRange();
    range.selectNodeContents(el);
    getSelection()!.removeAllRanges();
    getSelection()!.addRange(range);
  });
  const selected = await a.evaluate(() => getSelection()!.toString());
  expect(selected.replace(/\s+/g, " ").trim()).toBe(`The firing, with cone_six: ${code}`.replace(/\s+/g, " "));
  await a.evaluate(() => getSelection()!.removeAllRanges());

  // A long press on the button is the message's: its menu, which copies the one block too.
  const menu = a.getByRole("menu", { name: "Message actions" });
  await a.evaluate(() => navigator.clipboard.writeText("before"));
  await button.click({ button: "right" });
  await expect(menu).toBeVisible();
  await expect(menu.getByRole("menuitem", { name: "Copy text", exact: true })).toBeVisible();
  await menu.getByRole("menuitem", { name: "Copy code", exact: true }).click();
  await expect(menu).toHaveCount(0);
  expect(await a.evaluate(async () => JSON.stringify(await navigator.clipboard.readText()))).toBe(JSON.stringify(code));

  // Of two blocks, each button copies its own, and the menu offers neither.
  const two = messages(a).locator("li.message").filter({ hasText: "Two blocks" });
  const buttons = two.getByRole("button", { name: "Copy code" });
  await expect(buttons).toHaveCount(2);
  for (const [n, words] of ["first(1);", "second(2);"].entries()) {
    await buttons.nth(n).tap();
    await expect.poll(() => a.evaluate(() => navigator.clipboard.readText())).toBe(words);
  }
  await two.locator("p", { hasText: "Two blocks" }).click({ button: "right" });
  await expect(menu.getByRole("menuitem", { name: "Copy text", exact: true })).toBeVisible();
  await expect(menu.getByRole("menuitem", { name: "Copy code", exact: true })).toHaveCount(0);
  await a.keyboard.press("Escape");
});

// Code among words copies itself, as there is no room for a button beside it in a sentence:
// a click copies its words as written and the toast says so, but a
// click that ends a selection (a drag over them) only selects. Under a mouse the pointer of
// copying and a lit ground say that it copies. To the keys and a screen reader it is a
// button by its words, described as "Copy code": a stop of the Tab key, as a link in the
// words is, which Enter copies. Code in a link stays a link.
test("code among words is copied by a click or Enter, and a drag over it only selects", async ({ browser }) => {
  const run = runId();
  const ann = await register(`inlineann${run}`);
  const ben = await register(`inlineben${run}`);
  const benToken = await apiToken(ben);
  const roomId = await createPlainRoom(benToken, `Kiln words ${run}`, [ann]);
  await joinRoom(await apiToken(ann), roomId);
  const glazed = "glaze <blue> & white";
  await sendRaw(benToken, roomId, {
    msgtype: "m.text",
    body: `Fire it at \`cone_six\` with \`${glazed}\`, as [\`the_kiln\`](https://example.org/kiln) says.`,
    format: "org.matrix.custom.html",
    formatted_body:
      '<p>Fire it at <code>cone_six</code> with <code>glaze &lt;blue&gt; &amp; white</code>, as <a href="https://example.org/kiln"><code>the_kiln</code></a> says.</p>',
  });
  const a = await openPage(browser);
  await allowClipboard(a);
  await signIn(a, ann);
  await row(a, `Kiln words ${run}`).click();
  const message = messages(a).locator("li.message").filter({ hasText: "Fire it at" });
  const six = message.getByRole("button", { name: "cone_six", exact: true });
  const glaze = message.getByRole("button", { name: glazed, exact: true });
  await expect(six).toBeVisible();
  await expect(six).toHaveAccessibleDescription("Copy code");
  await expect(glaze).toHaveAccessibleDescription("Copy code");
  // The one in a link is the link's, and nothing else.
  await expect(message.getByRole("link", { name: "the_kiln" })).toBeVisible();
  await expect(message.getByRole("button", { name: "the_kiln" })).toHaveCount(0);
  const clipboard = () => a.evaluate(async () => JSON.stringify(await navigator.clipboard.readText()));
  await a.evaluate(() => navigator.clipboard.writeText("before"));

  // A drag over part of it selects that part, and copies nothing.
  const box = (await glaze.boundingBox())!;
  await a.mouse.move(box.x + 3, box.y + box.height / 2);
  await a.mouse.down();
  await a.mouse.move(box.x + box.width / 2, box.y + box.height / 2, { steps: 8 });
  await a.mouse.up();
  const selected = await a.evaluate(() => getSelection()!.toString());
  expect(selected.length).toBeGreaterThan(2);
  expect(glazed.startsWith(selected.trimStart())).toBe(true);
  // (Long enough for a copy that was going to happen.)
  await a.waitForTimeout(500);
  expect(await clipboard()).toBe(JSON.stringify("before"));
  await expect(toast(a)).toHaveCount(0);
  await a.evaluate(() => getSelection()!.removeAllRanges());

  // Under the mouse: the pointer of copying, and its ground lit by the hover state.
  await a.mouse.move(0, 0);
  const ground = await six.evaluate((e) => getComputedStyle(e).backgroundColor);
  await six.hover();
  await expect.poll(() => six.evaluate((e) => getComputedStyle(e).backgroundColor)).not.toBe(ground);
  expect(await six.evaluate((e) => getComputedStyle(e).cursor)).toBe("copy");

  // A click copies it as written, and the toast says so; the message's menu does not come.
  await six.click();
  await expect(toast(a)).toHaveText("Code copied.");
  expect(await clipboard()).toBe(JSON.stringify("cone_six"));
  await expect(a.getByRole("menu")).toHaveCount(0);

  // The keys: from the first, Tab goes to the second, and Enter copies it, as written; Tab
  // goes on to the link, not to the code in it.
  await a.evaluate(() => navigator.clipboard.writeText("before"));
  await six.focus();
  await a.keyboard.press("Tab");
  await expect(glaze).toBeFocused();
  await a.keyboard.press("Enter");
  await expect.poll(clipboard).toBe(JSON.stringify(glazed));
  await expect(toast(a)).toHaveText("Code copied.");
  await a.keyboard.press("Tab");
  await expect(message.getByRole("link", { name: "the_kiln" })).toBeFocused();
});

test("naming someone: an @ completes their name, and the message stands out for them", async ({ browser }) => {
  const run = runId();
  const pim = await register(`pim${run}`);
  const quinn = await register(`quinn${run}`);
  const p = await openPage(browser);
  const q = await openPage(browser);
  await signIn(p, pim);
  await signIn(q, quinn);
  await startNew(p, "Chat with someone");
  await p.getByLabel("Who do you want to talk to?").fill(quinn.userId);
  await p.getByRole("button", { name: quinn.userId }).click();
  await expandSection(q, "Invites");
  await row(q, /Invitation from/).click();
  await q.getByRole("button", { name: "Accept" }).click();
  await expect(messages(p).getByText(`${quinn.name} joined`)).toBeVisible();

  // An @ offers the other people in the room. Escape puts the list away and keeps what
  // was typed; typing on brings it back.
  const people = p.getByRole("listbox", { name: "People to mention" });
  await composer(p).pressSequentially("for @qu");
  await expect(people.getByRole("option", { name: new RegExp(quinn.name) })).toBeVisible();
  await expect(people.getByRole("option")).toHaveCount(1);
  await composer(p).press("Escape");
  await expect(people).toHaveCount(0);
  await expect(composer(p)).toHaveValue("for @qu");
  await composer(p).pressSequentially("i");
  await expect(people.getByRole("option")).toHaveCount(1);

  // Enter takes the name; the message goes on after it.
  await composer(p).press("Enter");
  await expect(people).toHaveCount(0);
  await expect(composer(p)).toHaveValue(new RegExp(`^for @${quinn.name}\\S* $`));
  // In the box the name is a pill already, as in the message (and as in Element): the same
  // words on a layer behind the box's own, which are clear over them, each where the other is.
  await expect(p.locator(".composer .field-pills .pill")).toHaveText(new RegExp(`^@${quinn.name}\\S*$`));
  const inBox = await composer(p).evaluate((field: HTMLTextAreaElement) => {
    const layer = field.parentElement!.querySelector(".field-pills")!;
    const before = document.createRange();
    before.selectNodeContents(layer.firstChild!);
    const style = getComputedStyle(field);
    return {
      words: layer.textContent,
      written: field.value + "\u200b",
      from: before.getBoundingClientRect().left,
      fieldFrom: field.getBoundingClientRect().left + parseFloat(style.paddingLeft),
      letters: style.color,
    };
  });
  expect(inBox.words).toBe(inBox.written);
  expect(Math.abs(inBox.from - inBox.fieldFrom)).toBeLessThan(1);
  expect(inBox.letters).toBe("rgba(0, 0, 0, 0)");
  await composer(p).pressSequentially("the sheet is yours");
  await composer(p).press("Enter");
  await expect(p.locator(".composer .field-pills")).toHaveCount(0);

  // Quinn sees the name as a link to herself, and the message marked as meant for her;
  // Pim's own copy is not marked, nor is a message that names nobody.
  const toQuinn = messages(q).getByRole("listitem").filter({ hasText: "the sheet is yours" });
  await expect(toQuinn.getByRole("link")).toHaveAttribute("href", `https://matrix.to/#/${quinn.userId}`);
  await expect(toQuinn).toHaveClass(/highlighted/);
  const atPim = messages(p).getByRole("listitem").filter({ hasText: "the sheet is yours" });
  await expect(atPim).not.toHaveClass(/highlighted/);
  // As Element X lays a message out: each
  // on a ground of its own, the one that names the reader in another colour. Pim's, seen by
  // Quinn, is someone else's: on the left, his picture over the corner of its ground, the
  // words a little inside the picture's right edge and under it, his name past the picture,
  // off the ground. Pim's own copy stands on the right, without picture or name.
  const placed = (li: Element) => {
    const ground = li.querySelector(".bubble")!;
    const words = li.querySelector(".text")!.getBoundingClientRect();
    const picture = li.querySelector(".sender .avatar")?.getBoundingClientRect();
    const name = li.querySelector(".sender-name")?.getBoundingClientRect();
    const list = li.closest(".messages")!.getBoundingClientRect();
    const box = ground.getBoundingClientRect();
    return {
      ground: getComputedStyle(ground).backgroundColor,
      left: box.left - list.left,
      right: list.right - box.right,
      inside: picture ? picture.right - words.left : undefined,
      under: picture ? words.top - picture.bottom : undefined,
      nameAfter: picture && name ? name.left - picture.right : undefined,
      nameAbove: name ? box.top - name.bottom : undefined,
    };
  };
  const marked = await toQuinn.evaluate(placed);
  expect(marked.inside!).toBeGreaterThanOrEqual(0);
  expect(marked.inside!).toBeLessThanOrEqual(4);
  expect(marked.under!).toBeGreaterThan(-4);
  expect(marked.nameAfter!).toBeGreaterThanOrEqual(4);
  expect(marked.nameAbove!).toBeGreaterThanOrEqual(0);
  expect(marked.left).toBeLessThan(marked.right);
  const own = await atPim.evaluate(placed);
  expect(own.inside).toBeUndefined();
  expect(own.right).toBeLessThan(own.left);
  expect(own.ground).not.toBe(marked.ground);
  await say(p, "and one for everyone");
  const toAll = messages(q).getByRole("listitem").filter({ hasText: "and one for everyone" });
  await expect(toAll).toBeVisible();
  await expect(toAll).not.toHaveClass(/highlighted/);

  // A mention is drawn as Element draws it: the person's picture and the name they go by,
  // whatever words the writer's app put in the link (Element X puts the Matrix ID there).
  // On the screen of the one it names it has a colour of its own.
  await composer(p).fill(`ask [${quinn.userId}](https://matrix.to/#/${quinn.userId}) about the glaze`);
  await composer(p).press("Enter");
  for (const [page, theirs] of [[q, true], [p, false]] as const) {
    const pill = messages(page).getByRole("listitem").filter({ hasText: "about the glaze" }).getByRole("link");
    await expect(pill).toHaveAccessibleName(quinn.name);
    await expect(pill.locator(".avatar")).toHaveCount(1);
    if (theirs) await expect(pill).toHaveClass(/\bme\b/);
    else await expect(pill).not.toHaveClass(/\bme\b/);
    // Its name stands on the line of the words around it, also where it names the reader:
    // a style of the account's button reached that pill once, and lifted it above the line.
    const lifted = await pill.evaluate((link) => {
      const line = (inside: Element) => {
        const probe = document.createElement("span");
        probe.style.cssText = "display:inline-block;width:0;height:0;vertical-align:baseline";
        inside.appendChild(probe);
        const y = probe.getBoundingClientRect().top;
        probe.remove();
        return y;
      };
      return Math.abs(line(link) - line(link.parentElement!));
    });
    expect(lifted).toBeLessThan(0.5);
  }
  // A pill stands out from the ground of the message it is in, clearly: a pale tint of the
  // theme's colour could hardly be told from a message's grey.
  const contrast = (link: Element) => {
    const parts = (colour: string) => colour.match(/[\d.]+/g)!.slice(0, 3).map(Number);
    const luminance = (colour: string) => {
      const [r, g, b] = parts(colour).map((c) => {
        const v = c / 255;
        return v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4;
      });
      return 0.2126 * r! + 0.7152 * g! + 0.0722 * b!;
    };
    const pill = luminance(getComputedStyle(link).backgroundColor);
    const ground = luminance(getComputedStyle(link.closest(".bubble")!).backgroundColor);
    return (Math.max(pill, ground) + 0.05) / (Math.min(pill, ground) + 0.05);
  };
  for (const page of [p, q]) {
    const pill = messages(page).getByRole("listitem").filter({ hasText: "about the glaze" }).getByRole("link");
    expect(await pill.evaluate(contrast)).toBeGreaterThanOrEqual(3);
  }
  // The picture is as tall as the letters beside it: not the size of the small one it is
  // elsewhere, which came out at eleven pixels here.
  const sizes = await toQuinn.getByRole("link").evaluate((link) => ({
    picture: link.querySelector(".avatar")!.getBoundingClientRect().height,
    letters: parseFloat(getComputedStyle(link).fontSize),
  }));
  expect(sizes.picture).toBeGreaterThanOrEqual(sizes.letters);
  // The first one too, and a click on the picture in it still shows who it is.
  await expect(toQuinn.getByRole("link")).toHaveAccessibleName(quinn.name);
  await toQuinn.getByRole("link").locator(".avatar").click();
  await expect(q.getByRole("complementary", { name: `About ${quinn.name}` })).toBeVisible();
});

// Someone named in a message is pointed at, whether their name was chosen from those offered
// or typed out in full, and also after the box was away and came back. Checked in the events as the server has
// them: the person in `m.mentions`, a link to them in the formatting.
test("a name typed in full is a mention, and a chosen one stays one when the room is opened again", async ({ browser }) => {
  const run = runId();
  const pim = await register(`pim${run}`);
  const quinn = await register(`quinn${run}`);
  const pimToken = await apiToken(pim);
  const quinnToken = await apiToken(quinn);
  const kiln = `Kiln${run}`;
  await fetch(`${LAB}/_matrix/client/v3/profile/${encodeURIComponent(quinn.userId)}/displayname`, {
    method: "PUT",
    headers: { "Content-Type": "application/json", Authorization: `Bearer ${quinnToken}` },
    body: JSON.stringify({ displayname: kiln }),
  });
  const roomId = await createPlainRoom(pimToken, "Names", [quinn]);
  await joinRoom(quinnToken, roomId);
  const mentionIn = async (body: string) => {
    const sent = (await rawEvents(pimToken, roomId)).find((e) => e.type === "m.room.message" && e.content.body === body);
    if (!sent) return "not there yet";
    const linked = String(sent.content.formatted_body ?? "").includes(`href="https://matrix.to/#/${quinn.userId}"`);
    return JSON.stringify({ meant: (sent.content["m.mentions"] as { user_ids?: string[] } | undefined)?.user_ids ?? [], linked });
  };
  const pointsAtQuinn = JSON.stringify({ meant: [quinn.userId], linked: true });
  const p = await openPage(browser);
  await signIn(p, pim);
  await row(p, "Names").click();
  await expect(messages(p).getByText(`${kiln} joined`)).toBeVisible();
  const people = p.getByRole("listbox", { name: "People to mention" });

  // Typed out in full, the people offered left be: the space after the name puts them away.
  await composer(p).pressSequentially(`@${kiln}`);
  await expect(people.getByRole("option", { name: new RegExp(kiln) })).toBeVisible();
  await composer(p).pressSequentially(" hello");
  await expect(people).toHaveCount(0);
  await composer(p).press("Enter");
  await expect.poll(() => mentionIn(`@${kiln} hello`), { timeout: 30_000 }).toBe(pointsAtQuinn);

  // Chosen from those offered, then the page is loaded anew with the words still in the
  // box: the name is still a pill there, and the message still points at Quinn.
  await composer(p).pressSequentially("ask @Kil");
  await expect(people.getByRole("option", { name: new RegExp(kiln) })).toBeVisible();
  await composer(p).press("Enter");
  await composer(p).pressSequentially("about the glaze");
  await expect(p.locator(".composer .field-pills .pill")).toHaveText(`@${kiln}`);
  await p.reload();
  await expect(row(p, "Names")).toBeVisible({ timeout: 30_000 });
  await row(p, "Names").click();
  await expect(messages(p).getByRole("listitem").filter({ hasText: "hello" })).toBeVisible({ timeout: 30_000 });
  await expect(composer(p)).toHaveValue(`ask @${kiln} about the glaze`);
  await expect(p.locator(".composer .field-pills .pill")).toHaveText(`@${kiln}`);
  await composer(p).press("End");
  await composer(p).pressSequentially(" today");
  await composer(p).press("Enter");
  await expect.poll(() => mentionIn(`ask @${kiln} about the glaze today`), { timeout: 30_000 }).toBe(pointsAtQuinn);

  // Words under a picture name someone too, and are drawn as a message's are (they were
  // plain words before, 2026-12-02): the name in them is a pill, by the name Quinn goes by.
  await composer(p).fill(`@${kiln} look at this glaze`);
  await p.locator('.composer input[type="file"]').setInputFiles(PICTURE);
  await p.getByRole("button", { name: "Send", exact: true }).click();
  await expect.poll(() => mentionIn(`@${kiln} look at this glaze`), { timeout: 30_000 }).toBe(pointsAtQuinn);
  const captioned = messages(p).getByRole("listitem").filter({ hasText: "look at this glaze" });
  await expect(captioned.getByRole("button", { name: /^Show picture/ })).toBeVisible();
  await expect(captioned.getByRole("link", { name: kiln })).toHaveAttribute("href", `https://matrix.to/#/${quinn.userId}`);
});

// A name typed out in full is a pill in the box as soon as it is done, from the first time,
// the people offered left be. Here the room is opened fresh, in a new session, with nothing named in it before,
// and the name is not the first part of the ID: Quinn goes by another name. The message
// points at her, as the server has it.
test("a name typed out in full is a pill as soon as it is done, and a mention when it goes", async ({ browser }) => {
  const run = runId();
  const pim = await register(`pim${run}`);
  const quinn = await register(`quinn${run}`);
  const rae = await register(`rae${run}`);
  const pimToken = await apiToken(pim);
  const quinnToken = await apiToken(quinn);
  const kiln = `kiln${run}`;
  await fetch(`${LAB}/_matrix/client/v3/profile/${encodeURIComponent(quinn.userId)}/displayname`, {
    method: "PUT",
    headers: { "Content-Type": "application/json", Authorization: `Bearer ${quinnToken}` },
    body: JSON.stringify({ displayname: kiln }),
  });
  const roomId = await createPlainRoom(pimToken, "Typed names", [quinn, rae]);
  await joinRoom(quinnToken, roomId);
  await joinRoom(await apiToken(rae), roomId);
  const p = await openPage(browser);
  await signIn(p, pim);
  await row(p, "Typed names").click();
  await expect(messages(p).getByText(`${kiln} joined`)).toBeVisible();
  const pills = p.locator(".composer .field-pills .pill");

  // Still being written, the name is no pill: it might go on ("@kiln…fan").
  await composer(p).pressSequentially(`@${kiln}`);
  await expect(composer(p)).toHaveValue(`@${kiln}`);
  await expect(pills).toHaveCount(0);
  // The space after it makes it one; so does a stop, and so does a name in other capitals,
  // where it still stands for one person. Nothing is chosen from those offered.
  await composer(p).pressSequentially(` and again @${kiln.toUpperCase()}`);
  await expect(pills).toHaveText([`@${kiln}`]);
  await composer(p).pressSequentially(", see");
  await expect(pills).toHaveText([`@${kiln}`, `@${kiln.toUpperCase()}`]);
  // In code a name stays words, as the core leaves it; one's own name is no one else's.
  await composer(p).pressSequentially(` \`@${kiln}\` and @pim${run} `);
  await expect(pills).toHaveCount(2);

  // What is selected looks as in any field, pills or not: the browser's ground behind it.
  const chosen = await composer(p).evaluate((field: HTMLTextAreaElement) => {
    const selected = getComputedStyle(field, "::selection");
    return { ground: selected.backgroundColor, letters: selected.color };
  });
  expect(chosen.ground).not.toBe("rgba(0, 0, 0, 0)");
  expect(chosen.letters).not.toBe("rgba(0, 0, 0, 0)");
  const plainShot = await composer(p).screenshot();
  await composer(p).evaluate((field: HTMLTextAreaElement) => field.setSelectionRange(0, field.value.length));
  const selectedShot = await composer(p).screenshot();
  await composer(p).evaluate((field: HTMLTextAreaElement) => field.setSelectionRange(field.value.length, field.value.length));
  // A ground drawn behind every selected letter changes most of the line, not the letters only.
  const changed = await p.evaluate(
    async ([a, b]) => {
      const read = async (png: string) => {
        const picture = new Image();
        picture.src = `data:image/png;base64,${png}`;
        await picture.decode();
        const canvas = document.createElement("canvas");
        canvas.width = picture.width;
        canvas.height = picture.height;
        const drawn = canvas.getContext("2d")!;
        drawn.drawImage(picture, 0, 0);
        return drawn.getImageData(0, 0, picture.width, picture.height).data;
      };
      const [before, after] = [await read(a!), await read(b!)];
      let differ = 0;
      for (let i = 0; i < before.length; i += 4) if (Math.abs(before[i]! - after[i]!) + Math.abs(before[i + 2]! - after[i + 2]!) > 30) differ++;
      return differ / (before.length / 4);
    },
    [plainShot.toString("base64"), selectedShot.toString("base64")],
  );
  expect(changed).toBeGreaterThan(0.15);

  const body = `@${kiln} and again @${kiln.toUpperCase()}, see \`@${kiln}\` and @pim${run}`;
  await composer(p).press("Enter");
  await expect(pills).toHaveCount(0);
  await expect
    .poll(
      async () => {
        const sent = (await rawEvents(pimToken, roomId)).find((e) => e.type === "m.room.message" && e.content.body === body);
        if (!sent) return "not there yet";
        const formatted = String(sent.content.formatted_body ?? "");
        return JSON.stringify({
          meant: (sent.content["m.mentions"] as { user_ids?: string[] } | undefined)?.user_ids ?? [],
          links: formatted.split(`href="https://matrix.to/#/${quinn.userId}"`).length - 1,
        });
      },
      { timeout: 30_000 },
    )
    .toBe(JSON.stringify({ meant: [quinn.userId], links: 2 }));
});

// Pasting into the box brings words only: it is a plain text field, so what the clipboard
// holds besides (a page's HTML, with colours, grounds and fonts of its own) never comes in,
// and no formatting goes out that was not written. A text of a few kB, such as a test report,
// goes as one message, far under what a server takes; a message too large for the server is
// said to be that, in our words.
test("pasted words come in plain, a long text goes, and one too large says so", async ({ browser }) => {
  const run = runId();
  const pim = await register(`pim${run}`);
  const pimToken = await apiToken(pim);
  const plainRoom = await createPlainRoom(pimToken, "Pasted plainly");
  const secretRoom = await createEncryptedRoom(pimToken, "Pasted secretly", []);
  const p = await openPage(browser);
  await allowClipboard(p);
  await signIn(p, pim);
  // A test report, as it is copied from a terminal or a page: 2.5 kB of lines.
  const lines: string[] = [];
  for (let n = 1; lines.join("\n").length < 2500; n++) lines.push(`  ✓  ${n} [chromium] › e2e/chat.spec.ts:${1000 + n}:1 › test number ${n} passes (${n % 9}.${n % 7}s)`);
  const report = lines.join("\n");
  const html = `<div style="color: rgb(204, 204, 204); background-color: rgb(31, 31, 31); font-family: 'Droid Sans Mono'; white-space: pre;">${lines
    .map((line) => `<div><span style="color: #4ec9b0; font-weight: bold;">${line.slice(0, 6)}</span><span style="background: #264f78">${line.slice(6)}</span></div>`)
    .join("")}</div>`;
  const paste = async () => {
    await p.evaluate(
      async ([asHtml, asText]) =>
        navigator.clipboard.write([
          new ClipboardItem({ "text/html": new Blob([asHtml!], { type: "text/html" }), "text/plain": new Blob([asText!], { type: "text/plain" }) }),
        ]),
      [html, report],
    );
    await expect(composer(p)).toBeEnabled();
    await composer(p).focus();
    await composer(p).press("ControlOrMeta+V");
    await expect(composer(p)).toHaveValue(report);
    // Nothing but the field itself: no element of the page that was copied, no style of its.
    await expect(p.locator(".composer .field").locator("*:not(textarea)")).toHaveCount(0);
  };

  await row(p, "Pasted plainly").click();
  await paste();
  await composer(p).press("Enter");
  let plainSize = 0;
  await expect
    .poll(
      async () => {
        // (Without the spaces it begins with: what is sent is trimmed.)
        const sent = (await rawEvents(pimToken, plainRoom)).find((e) => e.type === "m.room.message" && e.content.body === report.trim());
        if (!sent) return "not there yet";
        plainSize = JSON.stringify(sent.content).length;
        const formatted = String(sent.content.formatted_body ?? "");
        return /style=|<span|<div|#4ec9b0|Droid/i.test(formatted) ? `foreign formatting: ${formatted.slice(0, 200)}` : "plain";
      },
      { timeout: 30_000 },
    )
    .toBe("plain");

  // In an encrypted room the same words grow by the encryption, and stay far under the
  // 60,000 bytes asaroton takes in an event (Synapse: 65,536 with all around it).
  await row(p, "Pasted secretly").click();
  await paste();
  await composer(p).press("Enter");
  await expect(messages(p).getByRole("listitem").filter({ hasText: "test number 1 passes" })).toBeVisible({ timeout: 30_000 });
  let secretSize = 0;
  await expect
    .poll(
      async () => {
        const sent = (await rawEvents(pimToken, secretRoom)).find((e) => e.type === "m.room.encrypted");
        secretSize = sent ? JSON.stringify(sent.content).length : 0;
        return secretSize;
      },
      { timeout: 30_000 },
    )
    .toBeGreaterThan(0);
  console.log(`a pasted report of ${report.length} characters: ${plainSize} bytes as it goes, ${secretSize} encrypted`);
  expect(secretSize).toBeLessThan(20_000);

  // Too large for any server: said so, in our words rather than the server's.
  await row(p, "Pasted plainly").click();
  // (Some 95 kB: more than either server takes even without formatting, which plain lines
  // like these go without.)
  const huge = Array.from({ length: 1500 }, (_, n) => `line ${n} of a very long text that nobody should send in one go`).join("\n");
  await composer(p).fill(huge);
  await composer(p).press("Enter");
  const refused = messages(p).getByRole("listitem").filter({ hasText: "line 1499 of a very long text" });
  await expect(refused.getByRole("alert")).toHaveText("this message is too large for the server to take: send it in parts", { timeout: 30_000 });
});

test("verifying another person: asked from the room's people, compared on both screens", async ({ browser }) => {
  const run = runId();
  const rosa = await register(`rosa${run}`);
  const sven = await register(`sven${run}`);
  const r = await openPage(browser);
  const s = await openPage(browser);
  await signIn(r, rosa);
  await signIn(s, sven);
  await startNew(r, "Chat with someone");
  await r.getByLabel("Who do you want to talk to?").fill(sven.userId);
  await r.getByRole("button", { name: sven.userId }).click();
  await expandSection(s, "Invites");
  await row(s, /Invitation from/).click();
  await s.getByRole("button", { name: "Accept" }).click();
  await expect(messages(r).getByText(`${sven.name} joined`)).toBeVisible();

  // Rosa asks from the room's people; Sven is told in his sidebar and responds.
  await roomInfo(r, "People");
  const svenEntry = r.getByRole("list", { name: "People" }).getByRole("listitem").filter({ hasText: sven.userId });
  await expect(svenEntry).not.toContainText("Verified");
  // (His row shows him, with "Verify" among what can be done about him, as on Android.)
  await svenEntry.click();
  await r.getByRole("complementary", { name: `About ${sven.name}` }).getByRole("button", { name: "Verify", exact: true }).click();
  const rDialog = r.getByRole("dialog", { name: `Verify ${sven.name}` });
  await expect(rDialog).toContainText(`Waiting for ${sven.name} to accept`);
  await expect(s.getByText(`${rosa.name} asks to verify with you.`)).toBeVisible();
  await s.getByRole("button", { name: "Respond" }).click();
  const sDialog = s.getByRole("dialog", { name: `Verify ${rosa.name}` });
  await expect(sDialog).toContainText("asks to verify with you");
  await sDialog.getByRole("button", { name: "Accept" }).click();

  // The same seven emoji on both screens.
  const emoji = (page: Page) => page.getByRole("list", { name: "Emoji to compare" }).getByRole("listitem");
  await expect(emoji(r)).toHaveCount(7);
  await expect(emoji(s)).toHaveCount(7);
  expect(await emoji(r).allTextContents()).toEqual(await emoji(s).allTextContents());
  await r.getByRole("button", { name: "They match" }).click();
  await expect(rDialog).toContainText(`Waiting for ${sven.name} to confirm`);
  await s.getByRole("button", { name: "They match" }).click();
  await expect(rDialog).toContainText(`you and ${sven.name} have verified each other`);
  await expect(sDialog).toContainText(`you and ${rosa.name} have verified each other`);
  await rDialog.getByRole("button", { name: "Continue" }).click();
  await sDialog.getByRole("button", { name: "Continue" }).click();
  await expect(rDialog).toHaveCount(0);

  // Each now lists the other as verified, with nothing left to ask.
  await r.getByRole("button", { name: "Close" }).click();
  await roomInfo(r, "People");
  await expect(svenEntry).toContainText("Verified");
  await expect(r.getByRole("button", { name: `Verify: ${sven.name}` })).toHaveCount(0);
  await r.getByRole("button", { name: "Close" }).click();
  await roomInfo(s, "People");
  await expect(s.getByRole("list", { name: "People" }).getByRole("listitem").filter({ hasText: rosa.userId })).toContainText("Verified");
});

// Whether a room is encrypted, as a browser's address bar says whether a page's connection is
// secure: a lock before the room's name, on its line and in its colour,
// not among the buttons at the bar's end; a button, named by what it says, whose panel says
// what that means. Encrypted: who can read it, who is verified, and the way to the people.
// Not encrypted: an open lock, the server can read it, and the way to the settings where it
// can be switched on, for whoever may (never from the panel itself). "Not encrypted" stands
// under the name, as "Not secure", in a conversation of two and in a private room; in a
// public room, where that is how it is meant, only the open lock. The panel is reached by the
// keyboard: Enter opens it, Tab goes into it, Escape puts it away.
test("the lock before a room's name says whether it is encrypted, and what that means", async ({ browser }) => {
  test.setTimeout(150_000);
  const run = runId();
  const ida = await register(`ida${run}`);
  const jon = await register(`jon${run}`);
  const idaToken = await apiToken(ida);
  const jonToken = await apiToken(jon);
  const kiln = `Kiln club ${run}`;
  const talk = `Ida and Jon ${run}`;
  const studio = `Open studio ${run}`;
  // Ida's encrypted room with Jon in it; a conversation of the two that is not encrypted
  // (made elsewhere: smaltino's own are); and her public room.
  await joinRoom(jonToken, await createEncryptedRoom(idaToken, kiln, [jon]));
  const made = await fetch(`${LAB}/_matrix/client/v3/createRoom`, {
    method: "POST",
    headers: { authorization: `Bearer ${idaToken}`, "content-type": "application/json" },
    body: JSON.stringify({ name: talk, preset: "trusted_private_chat", is_direct: true, invite: [jon.userId] }),
  });
  expect(made.ok).toBe(true);
  const direct = ((await made.json()) as { room_id: string }).room_id;
  await joinRoom(jonToken, direct);
  await setAccountData(idaToken, ida.userId, "m.direct", { [jon.userId]: [direct] });
  await createPublicRoom(idaToken, studio, `studio${run}`, "Wheels and kilns");
  // Jon signs in in the app too: his keys are then there to be verified, or not.
  const j = await openPage(browser);
  await signIn(j, jon);
  const i = await openPage(browser);
  await signIn(i, ida);
  const bar = i.locator(".room > header");
  const near = (a: number, b: number, what: string) => expect(Math.abs(a - b), `${what}: ${a}, not ${b}`).toBeLessThan(2);

  // Encrypted: the lock before the name, on its line, not among the buttons; no word under it.
  await openRow(i, kiln);
  const lock = bar.getByRole("button", { name: "Encrypted", exact: true });
  await expect(lock).toBeVisible();
  const drawn = (await lock.boundingBox())!;
  const name = (await bar.locator(".title-button").boundingBox())!;
  expect(drawn.x + drawn.width, "the lock before the name").toBeLessThanOrEqual(name.x);
  near(drawn.y + drawn.height / 2, name.y + name.height / 2, "the lock on the name's line");
  near(drawn.width, 16, "the lock's width");
  await expect(bar.locator(".actions").getByRole("button", { name: /encrypted/i })).toHaveCount(0);
  await expect(bar.locator(".room-about")).toHaveText("2 people");
  // In the name's colour.
  const colours = await lock.evaluate((button) => [getComputedStyle(button).color, getComputedStyle(document.querySelector(".room > header h2")!).color]);
  expect(colours[0]).toBe(colours[1]);
  // Its panel: who can read it, and that Jon is not verified (yet).
  await lock.click();
  const sealed = i.getByRole("dialog", { name: "Encrypted" });
  await expect(sealed).toBeVisible();
  await expect(lock).toHaveAttribute("aria-expanded", "true");
  await expect(sealed).toContainText("Only the people in this room can read its messages.");
  await expect(sealed).toContainText("1 person here is not verified.", { timeout: 30_000 });
  // (Under the bar, its start in line with the lock.)
  const panelAt = (await sealed.boundingBox())!;
  near(panelAt.x, drawn.x, "the panel's start");
  expect(panelAt.y).toBeGreaterThanOrEqual((await bar.boundingBox())!.y + (await bar.boundingBox())!.height);
  await themedShots(i, "lock-encrypted");
  // By the keyboard: Escape puts it away, Enter opens it again, Tab goes into it.
  await i.keyboard.press("Escape");
  await expect(sealed).toBeHidden();
  await lock.focus();
  await i.keyboard.press("Enter");
  await expect(sealed).toBeVisible();
  await i.keyboard.press("Tab");
  const people = sealed.getByRole("button", { name: "People" });
  await expect(people).toBeFocused();
  // It leads to the room's people, in its info; back from there, to the info.
  await i.keyboard.press("Enter");
  await expect(sealed).toBeHidden();
  const list = i.getByRole("complementary", { name: "People" });
  await expect(list.getByRole("listitem").filter({ hasText: jon.userId })).toBeVisible();
  await list.getByRole("button", { name: "Back to the room info" }).click();
  await expect(i.getByRole("complementary", { name: "Room info" })).toBeVisible();
  await i.getByRole("complementary", { name: "Room info" }).getByRole("button", { name: "Close" }).click();

  // A conversation of two that is not encrypted: the open lock, and "Not encrypted" under the
  // name; the panel leads to the settings, where encryption is switched on, not here.
  await openRow(i, talk);
  const open = bar.getByRole("button", { name: "Not encrypted", exact: true });
  await expect(open).toBeVisible();
  await expect(bar.locator(".room-about")).toHaveText(/^Not encrypted/);
  await themedShots(i, "lock-direct");
  await open.click();
  const plain = i.getByRole("dialog", { name: "Not encrypted" });
  await expect(plain).toContainText("The server can read these messages.");
  const settings = plain.getByRole("button", { name: "Room settings" });
  await expect(settings).toBeVisible();
  await expect(plain.getByRole("button", { name: /switch/i })).toHaveCount(0);
  await themedShots(i, "lock-direct-panel");
  await settings.click();
  const page = i.getByRole("complementary", { name: "Room settings" });
  await expect(page.getByRole("button", { name: "Switch encryption on…" })).toBeVisible();
  await expect(page).toContainText("Not encrypted.");
  await page.getByRole("button", { name: "Close" }).click();

  // A public room: the open lock, and no word; its panel says the same as any other's.
  await openRow(i, studio);
  const public_ = bar.getByRole("button", { name: "Not encrypted", exact: true });
  await expect(public_).toBeVisible();
  await expect(bar.locator(".room-about")).toHaveText(/^Only you/);
  await expect(bar.locator(".room-about")).not.toContainText("Not encrypted");
  await public_.click();
  await expect(i.getByRole("dialog", { name: "Not encrypted" })).toContainText("The server can read these messages.");
  await themedShots(i, "lock-public");
  await i.keyboard.press("Escape");
  // Its info says so in marks under its name, as Element X's: not encrypted, and open to
  // anyone; and under its name, the address it goes by.
  const studioInfo = await roomInfo(i);
  await expect(studioInfo.locator(".room-info-head .mark")).toHaveText(["Not encrypted", "Public room"]);
  await expect(studioInfo.locator(".room-info-address")).toHaveText(`#studio${run}:${ida.userId.split(":").slice(1).join(":")}`);
  await studioInfo.getByRole("button", { name: "Close" }).click();
  // The conversation of the two: not encrypted; under its name Jon's Matrix ID, and a row to
  // him first, as Element X's profile. It leads to him, in the info's place.
  await openRow(i, talk);
  const talkInfo = await roomInfo(i);
  await expect(talkInfo.locator(".room-info-head .mark")).toHaveText(["Not encrypted"]);
  await expect(talkInfo.locator(".room-info-address")).toHaveText(jon.userId);
  const him = talkInfo.getByRole("button", { name: `About ${jon.name}` });
  await expect(talkInfo.locator(".room-info-rows .list-row-headline").first()).toHaveText(`About ${jon.name}`);
  await him.click();
  await expect(i.getByRole("complementary", { name: `About ${jon.name}` }).getByText(jon.userId)).toBeVisible();
  await expect(talkInfo).toHaveCount(0);
});

// The local data belongs to one tab at a time. A second tab says so and can take over;
// the first one lets go and says the same.
test("only one tab uses the session at a time", async ({ browser }) => {
  const run = runId();
  const alice = await register(`alice${run}`);
  const bob = await register(`bob${run}`);
  const first = await openPage(browser);
  const b = await openPage(browser);
  await signIn(first, alice);
  await signIn(b, bob);
  await startNew(first, "Chat with someone");
  await first.getByLabel("Who do you want to talk to?").fill(bob.userId);
  await first.getByRole("button", { name: bob.userId }).click();
  await expandSection(b, "Invites");
  await row(b, /Invitation from/).click();
  await b.getByRole("button", { name: "Accept" }).click();
  await expect(messages(first).getByText(`${bob.name} joined`)).toBeVisible();
  await say(first, "from the first tab");
  await expect(messages(b).getByText("from the first tab")).toBeVisible();
  // The core's lock on the key store is written in the browser's database, where the
  // service worker finds it (it was never kept there before SDK #7580).
  await expect.poll(() => keyStoreLeases(first)).toContain("cross_process_lock");

  // A second tab of the same browser: it does not sign in, it explains.
  const second = await openPage(browser, first);
  await second.goto("/");
  await expect(second.getByText("smaltino is open in another tab or window")).toBeVisible();
  await expect(second.getByRole("navigation", { name: "Rooms" })).toHaveCount(0);
  await expect(first.getByRole("navigation", { name: "Rooms" })).toBeVisible();

  // Taking over: the session moves, with everything in it, and the first tab steps back.
  await second.getByRole("button", { name: "Use it here" }).click();
  await expect(second.getByRole("navigation", { name: "Rooms" })).toBeVisible();
  await expect(first.getByText("smaltino is open in another tab or window")).toBeVisible();
  await row(second, bob.name).click();
  await expect(messages(second).getByText("from the first tab")).toBeVisible();
  await say(second, "from the second tab");
  await expect(messages(b).getByText("from the second tab")).toBeVisible();

  // And back again. A reload of the tab that stepped back does not grab the session.
  await first.reload();
  await expect(first.getByText("smaltino is open in another tab or window")).toBeVisible();
  await first.getByRole("button", { name: "Use it here" }).click();
  await expect(first.getByRole("navigation", { name: "Rooms" })).toBeVisible();
  await expect(second.getByText("smaltino is open in another tab or window")).toBeVisible();
  await row(first, bob.name).click();
  await expect(messages(first).getByText("from the second tab")).toBeVisible();
});

/** Makes a page behave as if the user had gone to another window, or come back to it. */
async function attention(page: Page, here: boolean) {
  await page.evaluate((here) => {
    Object.defineProperty(document, "hasFocus", { value: () => here, configurable: true });
    window.dispatchEvent(new Event(here ? "focus" : "blur"));
  }, here);
}

/** The desktop notifications a page has shown, which `recordNotifications` made it keep. */
function shownNotifications(page: Page): Promise<{ title: string; body?: string }[]> {
  return page.evaluate(() => (window as unknown as { shownNotifications: { title: string; body?: string }[] }).shownNotifications);
}

/** The desktop notifications that stand on a page's desktop now (see `recordNotifications`). */
function standingNotifications(page: Page): Promise<{ title: string; body?: string; tag?: string }[]> {
  return page.evaluate(() =>
    (window as unknown as { standingNotifications: { title: string; options?: NotificationOptions }[] }).standingNotifications.map((one) => ({
      title: one.title,
      body: one.options?.body,
      tag: one.options?.tag,
    })),
  );
}

/**
 * Gives a page a stand-in for the browser's desktop notifications that asks nobody and
 * keeps a list of what was shown, and of what stands: one for each tag, as a browser keeps
 * them, until it is closed. The browser the tests run in refuses real ones.
 */
async function recordNotifications(page: Page) {
  await page.addInitScript(() => {
    const shown: { title: string; body?: string }[] = [];
    const standing: Recorded[] = [];
    class Recorded {
      static permission: NotificationPermission = "default";
      static async requestPermission(): Promise<NotificationPermission> {
        return (Recorded.permission = "granted");
      }
      onclick: (() => void) | null = null;
      onclose: (() => void) | null = null;
      title: string;
      options?: NotificationOptions;
      constructor(title: string, options?: NotificationOptions) {
        this.title = title;
        this.options = options;
        shown.push({ title, body: options?.body });
        // A newer one with the same tag takes the place of the older.
        const older = standing.findIndex((one) => options?.tag && one.options?.tag === options.tag);
        if (older >= 0) standing.splice(older, 1);
        standing.push(this);
      }
      close() {
        const at = standing.indexOf(this);
        if (at < 0) return;
        standing.splice(at, 1);
        this.onclose?.();
      }
    }
    Object.assign(window, { shownNotifications: shown, standingNotifications: standing, Notification: Recorded });
  });
}

/** A notification as a homeserver posts it to a push gateway (as smaltino's settings do for a test). */
type Knock = Record<string, unknown> & { event_id?: string; devices?: { app_id: string; pushkey: string; data?: Record<string, unknown> }[] };

/**
 * A stand-in for the push gateway, where the lab homeserver can reach it (not 127.0.0.1, which
 * a homeserver refuses to call for a user): its key for browsers, and the knocks it gets. Open
 * to pages of other sites, as the gateway is (crates/smaltino-push, `open_to_browsers`). What
 * it would hand a browser's push service it hands to `forward`, where a test gives one; with
 * `refuse`, it answers that the push service no longer knows the subscription.
 */
async function standInGateway(): Promise<{
  address: string;
  knocks: Knock[];
  holdKey: () => () => void;
  forward: { to?: (told: Record<string, unknown>) => Promise<void>; refuse?: boolean };
  close: () => void;
}> {
  const knocks: Knock[] = [];
  const forward: { to?: (told: Record<string, unknown>) => Promise<void>; refuse?: boolean } = {};
  // Answers about its key held back until let go: a test keeps a start of Web Push under way.
  let held: (() => void)[] | undefined;
  const server = createServer((asked, answer) => {
    if (asked.url === "/_smaltino/push/vapid") {
      const give = () => {
        answer.writeHead(200, { "content-type": "application/json", "access-control-allow-origin": "*" });
        // A public key as a gateway has one: 65 bytes, uncompressed.
        answer.end(JSON.stringify({ key: Buffer.from([4, ...Array(64).fill(7)]).toString("base64url") }));
      };
      if (held) held.push(give);
      else give();
      return;
    }
    if (asked.method === "OPTIONS") {
      answer.writeHead(204, {
        "access-control-allow-origin": "*",
        "access-control-allow-methods": "POST",
        "access-control-allow-headers": "content-type",
      });
      answer.end();
      return;
    }
    let body = "";
    asked.on("data", (part: Buffer) => (body += part.toString()));
    asked.on("end", () => {
      const knock = (JSON.parse(body || "{}") as { notification: Knock }).notification;
      knocks.push(knock);
      const rejected: string[] = [];
      const handedOn = (knock.devices ?? []).map(async (device) => {
        if (forward.refuse) {
          rejected.push(device.pushkey);
          return;
        }
        // What the gateway hands a browser, encrypted for it alone: names, never what was said.
        if (device.app_id === "net.oele.smaltino.web" && forward.to) {
          await forward.to({
            room_id: knock.room_id ?? null,
            event_id: knock.event_id ?? null,
            room_name: knock.room_name ?? null,
            sender: knock.sender_display_name ?? null,
            kind: "message",
            unread: (knock.counts as { unread?: number } | undefined)?.unread ?? null,
          });
        }
      });
      void Promise.all(handedOn).then(() => {
        answer.writeHead(200, { "content-type": "application/json", "access-control-allow-origin": "*" });
        answer.end(JSON.stringify({ rejected }));
      });
    });
  });
  await new Promise<void>((done) => server.listen(0, "127.0.0.2", done));
  const { port } = server.address() as AddressInfo;
  return {
    address: `http://127.0.0.2:${port}/_matrix/push/v1/notify`,
    knocks,
    holdKey: () => {
      const waiting: (() => void)[] = [];
      held = waiting;
      return () => {
        held = undefined;
        waiting.forEach((give) => give());
      };
    },
    forward,
    close: () => server.close(),
  };
}

/**
 * Has a page's browser subscribe at a stand-in for its push service: the browser the tests
 * run in would ask Google's. The subscription is kept in the page's storage, as a browser
 * keeps its own; the app is told to use `gateway` (which a test build allows).
 */
async function standInPushService(page: Page, gateway: string) {
  await page.addInitScript(({ gateway, p256dh }) => {
    // (Not on a page of no site, which has no storage.)
    if (location.origin === "null") return;
    localStorage.setItem("smaltino.test-push-gateway", gateway);
    const KEPT = "test-push-subscription";
    const bytes = (text: string) => Uint8Array.from(atob(text.replace(/-/g, "+").replace(/_/g, "/")), (c) => c.charCodeAt(0)).buffer;
    const text = (buffer: ArrayBuffer) => btoa(String.fromCharCode(...new Uint8Array(buffer))).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
    const subscription = () => {
      const kept = JSON.parse(localStorage.getItem(KEPT) ?? "null") as { key: string } | null;
      if (!kept) return null;
      return {
        endpoint: "https://push.example/send/bens-browser",
        options: { applicationServerKey: bytes(kept.key), userVisibleOnly: true },
        getKey: (name: string) => bytes(name === "p256dh" ? p256dh : "AAECAwQFBgcICQoLDA0ODw"),
        unsubscribe: async () => {
          localStorage.removeItem(KEPT);
          return true;
        },
      };
    };
    PushManager.prototype.getSubscription = async function () {
      return subscription() as unknown as PushSubscription;
    };
    PushManager.prototype.subscribe = async function (options?: PushSubscriptionOptionsInit) {
      localStorage.setItem(KEPT, JSON.stringify({ key: text(options!.applicationServerKey as ArrayBuffer) }));
      return subscription() as unknown as PushSubscription;
    };
  }, { gateway, p256dh: TEST_P256DH });
}

/** The public key of the stand-in browser's subscription: 65 bytes, as a browser's. */
const TEST_P256DH = "BAEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQE";

/** The pushers the homeserver keeps for an account. */
async function pushersOf(token: string): Promise<{ app_id: string; pushkey: string; data: Record<string, unknown> }[]> {
  const answer = await fetch(`${LAB}/_matrix/client/v3/pushers`, { headers: { Authorization: `Bearer ${token}` } });
  return ((await answer.json()) as { pushers: { app_id: string; pushkey: string; data: Record<string, unknown> }[] }).pushers;
}

test("with notifications on, the homeserver wakes the browser with no tab open (Web Push)", async ({ browserName, launchOptions }) => {
  test.skip(browserName !== "chromium", "a push is handed to the service worker through Chromium's DevTools");
  const run = runId();
  const ann = await register(`pushann${run}`);
  const ben = await register(`pushben${run}`);
  const gateway = await standInGateway();
  // The whole of Chromium, headless: the smaller build the other tests run in refuses
  // notifications, also to a service worker.
  // (With the other tests' switches: sound through stand-ins, see playwright.config.ts.)
  const chrome = await chromium.launch({ ...launchOptions, channel: "chromium" });
  try {
    const b = await openPage(chrome, undefined, { permissions: ["notifications"] });
    await standInPushService(b, gateway.address);
    await signIn(b, ben);
    await b.getByTitle("Account", { exact: true }).click();
    await b.getByRole("tab", { name: "Settings" }).click();
    await b.getByRole("switch", { name: "Notifications" }).check();
    await expect(b.getByText("also when smaltino is closed")).toBeVisible();
    // The homeserver keeps the subscription, to pass on with each knock at the gateway.
    const token = await apiToken(ben);
    const key = TEST_P256DH;
    await expect.poll(() => pushersOf(token)).toEqual([
      expect.objectContaining({
        app_id: "net.oele.smaltino.web",
        pushkey: key,
        data: expect.objectContaining({ url: gateway.address, endpoint: "https://push.example/send/bens-browser", auth: "AAECAwQFBgcICQoLDA0ODw" }),
      }),
    ]);

    // Ann writes in a room he is in: the gateway is told where, for the browser to say, and
    // to which browser.
    const annToken = await apiToken(ann);
    const garden = await createPublicRoom(annToken, "Garden", `garden-${run}`, "Beans");
    const joined = await fetch(`${LAB}/_matrix/client/v3/join/${encodeURIComponent(garden)}`, {
      method: "POST",
      headers: { authorization: `Bearer ${token}`, "content-type": "application/json" },
      body: "{}",
    });
    expect(joined.ok).toBe(true);
    await sendRaw(annToken, garden, { msgtype: "m.text", body: "the beans are up" });
    if (!knownIssue("lab-server-cannot-reach-this-machine")) {
      await expect
        .poll(() => gateway.knocks.find((knock) => knock.room_id === garden && knock.type === "m.room.message"), { timeout: 30_000 })
        .toEqual(
          expect.objectContaining({
            room_name: "Garden",
            devices: [expect.objectContaining({ pushkey: key, data: expect.objectContaining({ endpoint: "https://push.example/send/bens-browser" }) })],
          }),
        );
    }

    // What the gateway hands on, the service worker shows while no tab of smaltino is looked at
    // (pushed through Chromium's DevTools, as the push service would).
    const app = new URL(b.url()).origin;
    if (browserName === "chromium") {
      const devtools = await b.context().newCDPSession(b);
      const registration = new Promise<string>((found) =>
        devtools.on("ServiceWorker.workerRegistrationUpdated", ({ registrations }) => {
          const ours = registrations.find((r) => r.scopeURL.startsWith(app) && !r.isDeleted);
          if (ours) found(ours.registrationId);
        }),
      );
      await devtools.send("ServiceWorker.enable");
      const registrationId = await registration;
      await b.goto("about:blank");
      await devtools.send("ServiceWorker.deliverPushMessage", {
        origin: app,
        registrationId,
        data: JSON.stringify({ room_id: garden, event_id: "$invite", room_name: "Garden", sender: ann.name, kind: "invitation", unread: 1 }),
      });
      await devtools.send("ServiceWorker.deliverPushMessage", {
        origin: app,
        registrationId,
        data: JSON.stringify({ room_id: "!other:example.org", event_id: "$said", room_name: "Kiln", sender: ann.name, kind: "message", unread: 2 }),
      });
      await b.goto(`${app}/oauth.html`);
      const shown = () =>
        b.evaluate(async () =>
          (await (await navigator.serviceWorker.ready).getNotifications())
            .map((n) => ({ title: n.title, body: n.body, tag: n.tag }))
            .sort((x, y) => x.tag.localeCompare(y.tag)),
        );
      await expect.poll(shown).toEqual(
        [
          { title: `${ann.name} invited you`, body: "to Garden", tag: garden },
          { title: `${ann.name} in Kiln`, body: "New message", tag: "!other:example.org" },
        ].sort((x, y) => x.tag.localeCompare(y.tag)),
      );
      // All read elsewhere: what is shown goes.
      await b.goto("about:blank");
      await devtools.send("ServiceWorker.deliverPushMessage", { origin: app, registrationId, data: JSON.stringify({ unread: 0 }) });
      await b.goto(`${app}/oauth.html`);
      await expect.poll(shown).toEqual([]);
    }

    // A click on a notification that opens smaltino leads to its room.
    await b.goto(`${app}/?room=${encodeURIComponent(garden)}`);
    await expect(messages(b).getByText("the beans are up")).toBeVisible();
    expect(b.url()).not.toContain("room=");

    // A tab of smaltino looked at, with the Garden on screen: the page decides, as in Element X.
    // Of a message in another room it says one notification itself, with what was said, and the
    // service worker shows nothing of the push; of one in the Garden, nothing at all.
    if (browserName === "chromium") {
      const devtools = await b.context().newCDPSession(b);
      const registration = new Promise<string>((found) =>
        devtools.on("ServiceWorker.workerRegistrationUpdated", ({ registrations }) => {
          const ours = registrations.find((r) => r.scopeURL.startsWith(app) && !r.isDeleted);
          if (ours) found(ours.registrationId);
        }),
      );
      await devtools.send("ServiceWorker.enable");
      const registrationId = await registration;
      await attention(b, true);
      const shed = await createPlainRoom(annToken, "Shed", [ben]);
      await joinRoom(token, shed);
      // What the notifications of the two rooms say, watched as they come and go.
      await b.evaluate(async (tags) => {
        const registered = await navigator.serviceWorker.ready;
        const seen: string[] = [];
        const watching = window as unknown as { seenLookedAt: string[]; doneLooking?: boolean };
        watching.seenLookedAt = seen;
        const look = async () => {
          for (const shown of await registered.getNotifications()) {
            const said = `${shown.tag}: ${shown.body}`;
            if (tags.includes(shown.tag) && !seen.includes(said)) seen.push(said);
          }
          if (!watching.doneLooking) setTimeout(look, 50);
        };
        void look();
      }, [garden, shed]);
      const seenLookedAt = () => b.evaluate(() => (window as unknown as { seenLookedAt: string[] }).seenLookedAt);
      const push = (room_id: string, event_id: string, room_name: string) =>
        devtools.send("ServiceWorker.deliverPushMessage", {
          origin: app,
          registrationId,
          data: JSON.stringify({ room_id, event_id, room_name, sender: ann.name, kind: "message", unread: 1 }),
        });
      await push(shed, await sendRaw(annToken, shed, { msgtype: "m.text", body: "the clay is in" }), "Shed");
      await push(garden, await sendRaw(annToken, garden, { msgtype: "m.text", body: "the beans need water" }), "Garden");
      await expect(messages(b).getByText("the beans need water")).toBeVisible();
      await expect.poll(seenLookedAt).toContain(`${shed}: the clay is in`);
      await b.waitForTimeout(1500);
      const seen = await seenLookedAt();
      await b.evaluate(() => ((window as unknown as { doneLooking: boolean }).doneLooking = true));
      expect(seen.filter((one) => one.startsWith(`${garden}:`))).toEqual([]);
      expect(seen.filter((one) => one.endsWith("New message"))).toEqual([]);
    }

    // A tab of smaltino open but not looked at: the page says what arrives itself, with what was
    // said, and the push of the same message waits for it. One notification comes, not the
    // push's at once taken over by the page's.
    if (browserName === "chromium") {
      const devtools = await b.context().newCDPSession(b);
      const registration = new Promise<string>((found) =>
        devtools.on("ServiceWorker.workerRegistrationUpdated", ({ registrations }) => {
          const ours = registrations.find((r) => r.scopeURL.startsWith(app) && !r.isDeleted);
          if (ours) found(ours.registrationId);
        }),
      );
      await devtools.send("ServiceWorker.enable");
      const registrationId = await registration;
      // The user is in another window: the page knows it by its focus, the service worker by
      // its clients' (which a headless browser keeps on the page either way).
      await attention(b, false);
      const worker = b.context().serviceWorkers().find((one) => one.url().startsWith(app)) ?? (await b.context().waitForEvent("serviceworker"));
      await worker.evaluate(() => {
        // (In the service worker, whose `self` the page's types do not know.)
        type Clients = { matchAll: (options?: unknown) => Promise<object[]> };
        const clients = (self as unknown as { clients: Clients }).clients;
        const all = clients.matchAll.bind(clients);
        clients.matchAll = async (options?: unknown) =>
          (await all(options)).map(
            (client: object) =>
              new Proxy(client, {
                get: (target, key) => {
                  if (key === "focused") return false;
                  const value = Reflect.get(target, key, target);
                  return typeof value === "function" ? value.bind(target) : value;
                },
              }),
          );
      });
      // What the room's notification says, watched as it comes and goes.
      await b.evaluate(async (tag) => {
        const registered = await navigator.serviceWorker.ready;
        for (const shown of await registered.getNotifications()) shown.close();
        const seen: string[] = [];
        (window as unknown as { seenBodies: string[] }).seenBodies = seen;
        const look = async () => {
          for (const shown of await registered.getNotifications({ tag })) if (!seen.includes(shown.body)) seen.push(shown.body);
          setTimeout(look, 50);
        };
        void look();
      }, garden);
      const seenBodies = () => b.evaluate(() => (window as unknown as { seenBodies: string[] }).seenBodies);
      const said = await sendRaw(annToken, garden, { msgtype: "m.text", body: "the peas are up too" });
      await devtools.send("ServiceWorker.deliverPushMessage", {
        origin: app,
        registrationId,
        data: JSON.stringify({ room_id: garden, event_id: said, room_name: "Garden", sender: ann.name, kind: "message", unread: 1 }),
      });
      // One, and once it is there, nothing after it: the page's, with what was said; or, where
      // the page says nothing in its time (a page asleep, a slow moment), the push's.
      await expect.poll(async () => (await seenBodies()).length).toBeGreaterThan(0);
      await b.waitForTimeout(1500);
      const seen = await seenBodies();
      expect(seen).toHaveLength(1);
      expect(["the peas are up too", "New message"]).toContain(seen[0]);
      await attention(b, true);
    }

    // Turned off, the homeserver no longer wakes this browser, which gives its subscription up:
    // also while the start of a page loaded a moment ago is still under way (here waiting for
    // the gateway's key), which used to put the pusher back once it got there.
    const letGo = gateway.holdKey();
    await b.reload();
    await b.getByTitle("Account", { exact: true }).click();
    await b.getByRole("tab", { name: "Settings" }).click();
    await b.getByRole("switch", { name: "Notifications" }).uncheck();
    letGo();
    await expect.poll(() => pushersOf(token)).toEqual([]);
    await expect.poll(() => b.evaluate(() => localStorage.getItem("test-push-subscription"))).toBeNull();
    // (And still so a moment later, the start having got wherever it got.)
    await b.waitForTimeout(3000);
    expect(await pushersOf(token)).toEqual([]);
    expect(await b.evaluate(() => localStorage.getItem("test-push-subscription"))).toBeNull();
  } finally {
    gateway.close();
    await chrome.close();
  }
});

/**
 * Hands pushes to the service worker of the app open in `page`, as the browser's push service
 * would: through Chromium's DevTools. Asked while the page is at the app; it works on after
 * the page has gone elsewhere.
 */
async function pushThroughDevtools(page: Page): Promise<(told: Record<string, unknown>) => Promise<void>> {
  const app = new URL(page.url()).origin;
  const devtools = await page.context().newCDPSession(page);
  const registration = new Promise<string>((found) =>
    devtools.on("ServiceWorker.workerRegistrationUpdated", ({ registrations }) => {
      const ours = registrations.find((r) => r.scopeURL.startsWith(app) && !r.isDeleted);
      if (ours) found(ours.registrationId);
    }),
  );
  await devtools.send("ServiceWorker.enable");
  const registrationId = await registration;
  return async (told) => {
    await devtools.send("ServiceWorker.deliverPushMessage", { origin: app, registrationId, data: JSON.stringify(told) });
  };
}

/** The notifications the app's service worker shows, read from a page of the app that runs nothing (oauth.html). */
async function shownByWorker(page: Page, app: string): Promise<{ title: string; body: string; tag: string }[]> {
  if (page.url() !== `${app}/oauth.html`) await page.goto(`${app}/oauth.html`);
  return page.evaluate(async () =>
    (await (await navigator.serviceWorker.ready).getNotifications())
      .map((n) => ({ title: n.title, body: n.body, tag: n.tag }))
      .sort((x, y) => x.tag.localeCompare(y.tag)),
  );
}

test("with no tab open, the service worker reads a pushed message, also an encrypted one, and says who wrote and what", async ({
  browser,
  browserName,
  launchOptions,
}) => {
  test.skip(browserName !== "chromium", "a push is handed to the service worker through Chromium's DevTools");
  const run = runId();
  const ann = await register(`wokenann${run}`);
  const ben = await register(`wokenben${run}`);
  const gateway = await standInGateway();
  // The whole of Chromium, headless, for Ben: the smaller build refuses notifications (see
  // the test before). Ann writes from a browser of her own.
  const chrome = await chromium.launch({ ...launchOptions, channel: "chromium" });
  try {
    const a = await openPage(browser);
    const b = await openPage(chrome, undefined, { permissions: ["notifications"] });
    await standInPushService(b, gateway.address);
    await signIn(a, ann);
    await signIn(b, ben);
    await b.getByTitle("Account", { exact: true }).click();
    await b.getByRole("tab", { name: "Settings" }).click();
    await b.getByRole("switch", { name: "Notifications" }).check();
    await expect(b.getByText("also when smaltino is closed")).toBeVisible();
    const benToken = await apiToken(ben);
    await expect.poll(() => pushersOf(benToken)).toEqual([expect.objectContaining({ app_id: "net.oele.smaltino.web" })]);

    // An encrypted room of Ann's, which Ben joins; nothing has been said in it yet.
    const annToken = await apiToken(ann);
    const room = await createEncryptedRoom(annToken, "Greenhouse", [ben]);
    await b.goto("/");
    await expandSection(b, "Invites");
    await row(b, "Greenhouse").click();
    await b.getByRole("button", { name: "Accept" }).click();
    await expect(composer(b)).toBeEnabled();
    await row(a, "Greenhouse").click();
    await expect(messages(a).getByText(`${ben.name} joined`)).toBeVisible();

    // Ben closes smaltino. Ann writes: the key to her message is on its way to his device, and
    // has not come yet.
    const app = new URL(b.url()).origin;
    const push = await pushThroughDevtools(b);
    await b.goto("about:blank");
    await say(a, "the tomatoes are red");
    await expect(messages(a).getByRole("listitem").filter({ hasText: "the tomatoes are red" }).getByRole("img", { name: "Sent" })).toBeVisible();
    // Its ID, once the server lists it: Synapse's /messages reads up to where all its writes
    // are done, which on a busy machine can be short of a message whose sending was answered
    // a moment ago (it left out Ann's, 0.4 s after the answer, 8 December 2026).
    const sent = async () =>
      ((await rawEvents(annToken, room)) as unknown as { type: string; event_id: string; sender: string }[]).find(
        (event) => event.type === "m.room.encrypted" && event.sender === ann.userId,
      )?.event_id;
    await expect.poll(sent, { message: "the server lists Ann's message" }).toBeDefined();
    const said = (await sent())!;

    // The push says no more than the gateway knows: which event, the names. The service worker
    // reads the event with the core, fetching its key, and says what was written.
    await push({ room_id: room, event_id: said, room_name: "Greenhouse", sender: ann.name, kind: "message", unread: 1 });
    await expect
      .poll(() => shownByWorker(b, app), { timeout: 45_000 })
      .toEqual([{ title: `${ann.name} in Greenhouse`, body: "the tomatoes are red", tag: room }]);

    // What it cannot find (here an event of no room of his), it says in the push's words, as before.
    await b.goto("about:blank");
    await push({ room_id: "!nowhere:example.org", event_id: "$nothing", room_name: "Kiln", sender: ann.name, kind: "message", unread: 2 });
    await expect
      .poll(async () => (await shownByWorker(b, app)).find((shown) => shown.tag === "!nowhere:example.org"), { timeout: 45_000 })
      .toEqual({ title: `${ann.name} in Kiln`, body: "New message", tag: "!nowhere:example.org" });

    // Smaltino opened again: the page has the stores once the service worker is done with
    // them, and finds them whole. The key that came there opens the message here too, what
    // Ann writes now is read, and what Ben writes she reads.
    await b.goto("/");
    await row(b, "Greenhouse").click();
    await expect(messages(b).getByText("the tomatoes are red")).toBeVisible();
    await say(a, "and the beans are up");
    await expect(messages(b).getByText("and the beans are up")).toBeVisible();
    await say(b, "lovely");
    await expect(messages(a).getByText("lovely")).toBeVisible();
    await expect(messages(b).getByText("Waiting for the key to this message…")).toHaveCount(0);
  } finally {
    gateway.close();
    await chrome.close();
  }
});

/** Chooses, in the settings of the account on `page`, what a notification shows, and closes them again. */
async function chooseNotificationShows(page: Page, name: "Everything" | "Name only" | "Nothing", means: string) {
  await page.getByTitle("Account", { exact: true }).click();
  await page.getByRole("tab", { name: "Settings" }).click();
  const choice = page.getByRole("radiogroup", { name: "Show in notifications" });
  await choice.getByRole("radio", { name }).click();
  await expect(choice.getByRole("radio", { name })).toHaveAttribute("aria-checked", "true");
  await expect(page.getByText(means)).toBeVisible();
  await page.getByRole("button", { name: "Close" }).click();
}

test("what a notification shows is chosen for this browser: everything, name only, or nothing", async ({ browser }) => {
  test.setTimeout(180_000);
  const run = runId();
  const ann = await register(`showann${run}`);
  const ben = await register(`showben${run}`);
  const b = await openPage(browser);
  await recordNotifications(b);
  await signIn(b, ben);
  await b.getByRole("button", { name: "Turn on" }).click();
  const annToken = await apiToken(ann);
  const benToken = await apiToken(ben);
  // Ben looks at a room of his own; what comes in Ann's is announced.
  await createPlainRoom(benToken, "Shed");
  await row(b, "Shed").click();
  const wheel = await createPlainRoom(annToken, "Wheel", [ben]);
  await joinRoom(benToken, wheel);
  await expect(row(b, "Wheel")).toBeVisible();
  const since = async (count: number) => (await shownNotifications(b)).slice(count);

  // As it comes, until chosen otherwise: who, where and what.
  await b.getByTitle("Account", { exact: true }).click();
  await b.getByRole("tab", { name: "Settings" }).click();
  await expect(b.getByRole("radiogroup", { name: "Show in notifications" }).getByRole("radio", { name: "Everything" })).toHaveAttribute(
    "aria-checked",
    "true",
  );
  await expect(b.getByText("Notifications in this browser say who wrote, where, and what.")).toBeVisible();
  await b.getByRole("button", { name: "Close" }).click();
  let before = (await shownNotifications(b)).length;
  await sendRaw(annToken, wheel, { msgtype: "m.text", body: "the wheel is free" });
  await expect.poll(() => since(before)).toEqual([{ title: `${ann.name} in Wheel`, body: "the wheel is free" }]);

  // Names only: who and where, and "New message" in the words' place. An invitation says who
  // invited, and where to, as ever: nobody wrote anything in it.
  await chooseNotificationShows(b, "Name only", "Notifications in this browser say who wrote and where, but not what.");
  before = (await shownNotifications(b)).length;
  await sendRaw(annToken, wheel, { msgtype: "m.text", body: "the clay is wedged" });
  await expect.poll(() => since(before)).toEqual([{ title: `${ann.name} in Wheel`, body: "New message" }]);
  await createPlainRoom(annToken, "Kiln", [ben]);
  await expect.poll(() => since(before)).toContainEqual({ title: `${ann.name} invited you`, body: "to Kiln" });

  // Nothing: "New message", for a message and an invitation alike.
  await chooseNotificationShows(b, "Nothing", "Notifications in this browser say only “New message” or “Incoming call”.");
  before = (await shownNotifications(b)).length;
  await sendRaw(annToken, wheel, { msgtype: "m.text", body: "cone six" });
  await expect.poll(() => since(before)).toEqual([{ title: "New message", body: "" }]);
  await createPlainRoom(annToken, "Glaze", [ben]);
  await expect.poll(() => since(before)).toEqual([
    { title: "New message", body: "" },
    { title: "New message", body: "" },
  ]);
  // A ring while he looks elsewhere: "Incoming call". Given up, a missed call, without who.
  await attention(b, false);
  await ringFor(annToken, wheel, ben);
  await expect.poll(() => since(before), { timeout: 30_000 }).toContainEqual({ title: "Incoming call", body: undefined });
  const missed = async () =>
    (await standingNotifications(b)).filter((one) => one.tag === `missed ${wheel}`).map(({ title, body }) => ({ title, body }));
  await expect.poll(missed, { timeout: 30_000 }).toEqual([{ title: "Missed call", body: "" }]);
  const said = JSON.stringify(await since(before));
  for (const hidden of [ann.name, "Wheel", "Glaze", "cone six", "invited"]) expect(said).not.toContain(hidden);
});

test("with no tab open, the service worker's notifications show as much as is chosen for this browser", async ({
  browserName,
  launchOptions,
}) => {
  test.skip(browserName !== "chromium", "a push is handed to the service worker through Chromium's DevTools");
  test.setTimeout(180_000);
  const run = runId();
  const ann = await register(`swshowann${run}`);
  const ben = await register(`swshowben${run}`);
  const gateway = await standInGateway();
  // The whole of Chromium, headless: the smaller build refuses notifications (see the tests of Web Push).
  const chrome = await chromium.launch({ ...launchOptions, channel: "chromium" });
  try {
    const b = await openPage(chrome, undefined, { permissions: ["notifications"] });
    await standInPushService(b, gateway.address);
    await signIn(b, ben);
    await b.getByTitle("Account", { exact: true }).click();
    await b.getByRole("tab", { name: "Settings" }).click();
    await b.getByRole("switch", { name: "Notifications" }).check();
    await expect(b.getByText("also when smaltino is closed")).toBeVisible();
    await b.getByRole("button", { name: "Close" }).click();
    const benToken = await apiToken(ben);
    await expect.poll(() => pushersOf(benToken)).toEqual([expect.objectContaining({ app_id: "net.oele.smaltino.web" })]);
    const annToken = await apiToken(ann);
    const room = await createPlainRoom(annToken, "Greenhouse", [ben]);
    await joinRoom(benToken, room);
    await expect(row(b, "Greenhouse")).toBeVisible();
    // Names only, chosen while Web Push works: the service worker reads the choice where the
    // page keeps it for it.
    await chooseNotificationShows(b, "Name only", "Notifications in this browser say who wrote and where, but not what.");
    const app = new URL(b.url()).origin;
    const push = await pushThroughDevtools(b);

    // Ben closes smaltino; Ann writes. The service worker reads her message with the core, and
    // says who and where only.
    await b.goto("about:blank");
    const said = await sendRaw(annToken, room, { msgtype: "m.text", body: "the tomatoes are red" });
    await push({ room_id: room, event_id: said, room_name: "Greenhouse", sender: ann.name, kind: "message", unread: 1 });
    await expect
      .poll(() => shownByWorker(b, app), { timeout: 45_000 })
      .toEqual([{ title: `${ann.name} in Greenhouse`, body: "New message", tag: room }]);

    // Nothing: what it reads, and what it says from the push alone (an event of no room of
    // his), says "New message"; a call it says from the push alone, "Incoming call".
    await b.goto("/");
    await chooseNotificationShows(b, "Nothing", "Notifications in this browser say only “New message” or “Incoming call”.");
    await b.goto("about:blank");
    const again = await sendRaw(annToken, room, { msgtype: "m.text", body: "and the beans are up" });
    await push({ room_id: room, event_id: again, room_name: "Greenhouse", sender: ann.name, kind: "message", unread: 2 });
    await push({ room_id: "!nowhere:example.org", event_id: "$nothing", room_name: "Kiln", sender: ann.name, kind: "message", unread: 3 });
    await push({ room_id: "!elsewhere:example.org", event_id: "$ringing", room_name: "Shed", sender: ann.name, kind: "call", unread: 3 });
    // (One after another: each is read with the core first, which finds nothing of the two last.)
    await expect
      .poll(() => shownByWorker(b, app), { timeout: 90_000 })
      .toEqual(
        [
          { title: "New message", body: "", tag: room },
          { title: "New message", body: "", tag: "!nowhere:example.org" },
          { title: "Incoming call", body: "", tag: "!elsewhere:example.org" },
        ].sort((x, y) => x.tag.localeCompare(y.tag)),
      );
  } finally {
    gateway.close();
    await chrome.close();
  }
});

/** Signs in on the lab with an authentication service, at its own page, as the user `name` it has. */
async function signInAtMas(page: Page, name: string, password: string) {
  await openSignInForm(page);
  await page.getByLabel("Server").fill(MAS!);
  await page.getByLabel("Server").blur();
  const start = page.getByRole("button", { name: `Sign in at ${MAS}` });
  await expect(start).toBeVisible({ timeout: 30_000 });
  const [popup] = await Promise.all([page.waitForEvent("popup"), start.click()]);
  await popup.locator('input[name="username"]').fill(name);
  await popup.locator('input[name="password"]').fill(password);
  await popup.locator('button[type="submit"]').first().click();
  await popup.getByRole("button", { name: "Continue" }).click();
  await expect(page.getByRole("navigation", { name: "Rooms" })).toBeVisible({ timeout: 60_000 });
}

/** The session a page keeps for the account it shows (core/accounts.ts), as the core wrote it. */
function keptSession(page: Page): Promise<{ user_id: string; device_id: string; store: string; access_token: string; renewals?: number }> {
  return page.evaluate(() => {
    const sessions = JSON.parse(localStorage.getItem("smaltino.sessions") ?? "{}") as Record<string, string>;
    const active = localStorage.getItem("smaltino.active");
    return JSON.parse((active && sessions[active]) || Object.values(sessions)[0]!);
  });
}

test("with no tab open, a session whose token ran out is renewed by the service worker, and the page goes on with it", async ({
  browser,
  browserName,
  launchOptions,
}) => {
  test.skip(browserName !== "chromium", "a push is handed to the service worker through Chromium's DevTools");
  test.skip(!MAS, "no lab server with an authentication service");
  // The tokens of the lab with the authentication service last a minute; this waits for that twice.
  test.setTimeout(300_000);
  const run = runId();
  const [annName, benName] = [`renewann${run}`, `renewben${run}`];
  for (const name of [annName, benName]) {
    const made = spawnSync(resolve("../scripts/lab-mas.sh"), ["user", name, `${name}-pw`], { encoding: "utf8" });
    expect(made.status, made.stderr).toBe(0);
  }
  const gateway = await standInGateway();
  const chrome = await chromium.launch({ ...launchOptions, channel: "chromium" });
  try {
    const a = await openPage(browser);
    const b = await openPage(chrome, undefined, { permissions: ["notifications"] });
    await standInPushService(b, gateway.address);
    await signInAtMas(a, annName, `${annName}-pw`);
    await signInAtMas(b, benName, `${benName}-pw`);
    await b.getByTitle("Account", { exact: true }).click();
    await b.getByRole("tab", { name: "Settings" }).click();
    await b.getByRole("switch", { name: "Notifications" }).check();
    await expect(b.getByText("also when smaltino is closed")).toBeVisible();
    const signedIn = await keptSession(b);
    expect(signedIn.renewals ?? 0).toBe(0);

    // Ann starts a conversation with Ben (encrypted, as every one of two is), and he joins.
    await startNew(a, "Chat with someone");
    await a.getByLabel("Who do you want to talk to?").fill(signedIn.user_id);
    await a.getByRole("button", { name: signedIn.user_id }).click();
    await b.goto("/");
    await expandSection(b, "Invites");
    await row(b, /Invitation from/).click();
    await b.getByRole("button", { name: "Accept" }).click();
    await expect(messages(a).getByText(`${benName} joined`)).toBeVisible();

    // Ben closes smaltino, for longer than his token lasts. Then Ann writes.
    const app = new URL(b.url()).origin;
    const push = await pushThroughDevtools(b);
    await b.goto("about:blank");
    await a.waitForTimeout(65_000);
    await say(a, "the shed is painted");
    await expect(messages(a).getByRole("listitem").filter({ hasText: "the shed is painted" }).getByRole("img", { name: "Sent" })).toBeVisible();
    const annToken = (await keptSession(a)).access_token;
    const asAnn = { headers: { Authorization: `Bearer ${annToken}` } };
    const [room] = ((await (await fetch(`${MAS}/_matrix/client/v3/joined_rooms`, asAnn)).json()) as { joined_rooms: string[] }).joined_rooms;
    const written = (await (await fetch(`${MAS}/_matrix/client/v3/rooms/${encodeURIComponent(room!)}/messages?dir=b&limit=20`, asAnn)).json()) as {
      chunk: { type: string; event_id: string; sender: string }[];
    };
    const said = written.chunk.find((event) => event.type === "m.room.encrypted")!.event_id;

    // The service worker finds the token run out: it renews it, keeps the renewed session, and
    // reads the message with that.
    await push({ room_id: room, event_id: said, room_name: annName, sender: annName, kind: "message", unread: 1 });
    await expect.poll(() => shownByWorker(b, app), { timeout: 45_000 }).toEqual([{ title: annName, body: "the shed is painted", tag: room }]);

    // Smaltino opened again takes up what the service worker renewed (the token the page kept
    // last would be refused now), goes on with it, and renews it itself in time.
    await b.goto("/");
    await row(b, annName).click();
    await expect(messages(b).getByText("the shed is painted")).toBeVisible();
    const takenUp = await keptSession(b);
    expect(takenUp.renewals).toBe(1);
    expect(takenUp.access_token).not.toBe(signedIn.access_token);
    await expect.poll(async () => (await keptSession(b)).access_token, { timeout: 120_000, intervals: [5_000] }).not.toBe(takenUp.access_token);
    await say(b, "it looks good");
    await expect(messages(a).getByText("it looks good")).toBeVisible();
  } finally {
    gateway.close();
    await chrome.close();
  }
});

test("the settings say whether push works, and a test notification comes back through the gateway and the push service", async ({
  browserName,
  launchOptions,
}) => {
  test.skip(browserName !== "chromium", "a push is handed to the service worker through Chromium's DevTools");
  const run = runId();
  const cy = await register(`pushcy${run}`);
  const gateway = await standInGateway();
  // The whole of Chromium, headless, as for the test above: its service worker shows notifications.
  const chrome = await chromium.launch({ ...launchOptions, channel: "chromium" });
  try {
    const page = await openPage(chrome, undefined, { permissions: ["notifications"] });
    await standInPushService(page, gateway.address);
    await signIn(page, cy);
    await page.getByTitle("Account", { exact: true }).click();
    await page.getByRole("tab", { name: "Settings" }).click();
    const push = page.getByRole("group", { name: "Push" });
    const testButton = push.getByRole("button", { name: "Send a test notification" });
    const result = push.getByRole("status");

    // With notifications off the homeserver is not asked to wake this browser, and there is
    // nothing to test.
    await expect(push).toContainText("Notifications are off, so the homeserver does not wake this browser.");
    await expect(testButton).toHaveCount(0);

    // On: the homeserver is asked whether it lists this browser's pusher, and it does.
    await page.getByRole("switch", { name: "Notifications" }).check();
    await expect(push).toContainText(
      "Push works: the homeserver wakes this browser through its push service when something arrives, also while smaltino is closed.",
    );
    const token = await apiToken(cy);
    const listed = await pushersOf(token);
    expect(listed).toEqual([expect.objectContaining({ app_id: "net.oele.smaltino.web", pushkey: TEST_P256DH })]);

    // What the gateway hands the browser's push service comes to the service worker (through
    // Chromium's DevTools, as the push service would bring it).
    const app = new URL(page.url()).origin;
    const devtools = await page.context().newCDPSession(page);
    const registration = new Promise<string>((found) =>
      devtools.on("ServiceWorker.workerRegistrationUpdated", ({ registrations }) => {
        const ours = registrations.find((r) => r.scopeURL.startsWith(app) && !r.isDeleted);
        if (ours) found(ours.registrationId);
      }),
    );
    await devtools.send("ServiceWorker.enable");
    const registrationId = await registration;
    gateway.forward.to = async (told) => {
      await devtools.send("ServiceWorker.deliverPushMessage", { origin: app, registrationId, data: JSON.stringify(told) });
    };

    // The test: posted to the gateway as the homeserver posts a notification, for the
    // subscription the homeserver keeps; back through the push service, with how long it took.
    await testButton.click();
    await expect(result).toHaveText(/^It arrived after \d+\.\d s: push works in this browser\.$/);
    const knock = gateway.knocks.find((one) => one.event_id?.startsWith("$smaltino-push-test-"));
    expect(knock?.devices).toEqual([
      {
        app_id: "net.oele.smaltino.web",
        pushkey: TEST_P256DH,
        data: { endpoint: listed[0]?.data.endpoint, auth: listed[0]?.data.auth },
      },
    ]);
    expect(listed[0]?.data.endpoint).toBe("https://push.example/send/bens-browser");
    // And shown, as Android shows its test: that the browser shows what arrives is part of it.
    const shown = () =>
      page.evaluate(async () =>
        (await (await navigator.serviceWorker.ready).getNotifications({ tag: "smaltino-push-test" })).map((n) => ({ title: n.title, body: n.body })),
      );
    await expect.poll(shown).toEqual([{ title: "Test notification", body: "Push works: this came through this browser's push service." }]);

    // The push service no longer knows the subscription: the gateway says so, and a new one is
    // made, which the homeserver is told of and the next test reaches.
    gateway.forward.refuse = true;
    await testButton.click();
    await expect(result).toHaveText(
      "The push gateway refused this browser's subscription: its push service no longer knows it. smaltino has made a new one; try again in a moment.",
    );
    gateway.forward.refuse = false;
    await expect(push).toContainText("Push works: the homeserver wakes this browser");
    await expect.poll(() => pushersOf(token)).toEqual([expect.objectContaining({ app_id: "net.oele.smaltino.web", pushkey: TEST_P256DH })]);
    const tests = gateway.knocks.length;
    await testButton.click();
    await expect(result).toHaveText(/^It arrived after \d+\.\d s: push works in this browser\.$/);
    expect(gateway.knocks.length).toBe(tests + 1);

    // A gateway that cannot be reached is said so.
    gateway.close();
    await testButton.click();
    await expect(result).toContainText("The push gateway could not be reached:");

    // Off again: no pusher, nothing to test.
    await page.getByRole("switch", { name: "Notifications" }).uncheck();
    await expect(push).toContainText("Notifications are off, so the homeserver does not wake this browser.");
    await expect(testButton).toHaveCount(0);
    await expect(result).toHaveCount(0);
    await expect.poll(() => pushersOf(token)).toEqual([]);
  } finally {
    gateway.close();
    await chrome.close();
  }
});

test("typing, how far the other has read, and notifications", async ({ browser }) => {
  const run = runId();
  const ann = await register(`ann${run}`);
  const ben = await register(`ben${run}`);
  const a = await openPage(browser);
  const b = await openPage(browser);
  await recordNotifications(b);
  await signIn(a, ann);
  await signIn(b, ben);

  await startNew(a, "Chat with someone");
  await a.getByLabel("Who do you want to talk to?").fill(ben.userId);
  await a.getByRole("button", { name: ben.userId }).click();
  await expect(composer(a)).toBeEnabled();
  // The list in sections, as in Element: the invitation under its own heading, in bold.
  await expandSection(b, "Invites");
  const invitation = b.getByRole("region", { name: "Invites" }).getByRole("button", { name: /Invitation from/ });
  await expect(invitation.locator(".list-row-headline")).toHaveCSS("font-weight", "600");
  await invitation.click();
  await b.getByRole("button", { name: "Accept" }).click();
  await expect(composer(b)).toBeEnabled();
  // Once joined, the conversation is with a person, and nothing in it waits to be read. (Its
  // row by the name it goes by, not by its place: the list goes by what was said last, and
  // Kiln shed, made further on, comes above it there.)
  const conversation = b.getByRole("region", { name: "Conversations" }).locator(".room-row")
    .filter({ has: b.locator(".list-row-headline").getByText(ann.name, { exact: true }) });
  await expect(conversation).toBeVisible();
  await expect(b.getByRole("region", { name: "Invites" })).toHaveCount(0);
  await expect(conversation.locator(".list-row-headline")).toHaveCSS("font-weight", "400");

  // Ben sees that Ann is writing, and that she stopped without sending.
  await composer(a).pressSequentially("hel");
  await expect(b.getByText(`${ann.name} is typing`)).toBeVisible();
  // In the conversation's quiet role at full strength, as on Android and iOS: its grey, not a
  // fainter black.
  await expect(b.locator(".typing")).toHaveCSS("color", "rgb(94, 94, 94)");
  await expect(b.locator(".typing > span")).toHaveCSS("opacity", "1");
  await composer(a).fill("");
  await expect(b.getByText(`${ann.name} is typing`)).toHaveCount(0);

  // Ben has the conversation in front of him: Ann sees that he has read her message.
  await say(a, "one");
  await expect(messages(b).getByText("one")).toBeVisible();
  const readMark = messages(a).getByRole("button", { name: `Read by ${ben.name}` });
  await expect(messages(a).getByRole("listitem").filter({ hasText: "one" }).getByRole("button", { name: `Read by ${ben.name}` })).toBeVisible();

  // He asks for notifications and turns to something else.
  await b.getByTitle("Account", { exact: true }).click();
  await b.getByRole("tab", { name: "Settings" }).click();
  await b.getByRole("switch", { name: "Notifications" }).check();
  await expect(b.getByText("This browser notifies you of new messages")).toBeVisible();
  // Unless he chooses otherwise conversations are set in Inter, as Element sets it (a size
  // smaller than Material's body, on closer lines, its letters a trace closer together),
  // and the interface in Roboto.
  const family = (page: Page, of: string) => page.locator(of).first().evaluate((el) => getComputedStyle(el).fontFamily);
  const measures = (page: Page) =>
    page.locator(".messages .line").first().evaluate((el) => {
      const set = getComputedStyle(el);
      return [set.fontSize, set.lineHeight, set.letterSpacing];
    });
  expect(await family(b, ".messages")).toContain("Inter Variable");
  expect(await family(b, ".composer textarea")).toContain("Inter Variable");
  expect(await family(b, ".room > header h2")).toContain("Roboto Variable");
  expect(await measures(b)).toEqual(["15px", "22px", "-0.132px"]);
  // A typeface of his choice for conversations, and another for the interface: put to
  // use at once, each where it belongs. Another typeface is set in Material's measures.
  await b.getByLabel("Typeface of conversations").selectOption({ label: "Fixedsys Excelsior" });
  await b.getByLabel("Typeface of the interface").selectOption({ label: "Inter" });
  expect(await family(b, ".messages")).toContain("Fixedsys Excelsior");
  expect(await family(b, ".composer textarea")).toContain("Fixedsys Excelsior");
  expect(await family(b, ".room > header h2")).toContain("Inter Variable");
  expect(await family(b, ".messages")).not.toContain("Inter Variable");
  await expect.poll(() => b.evaluate(() => document.fonts.check('16px "Fixedsys Excelsior"'))).toBe(true);
  expect(await measures(b)).toEqual(["16px", "24px", "normal"]);
  await b.getByLabel("Typeface of conversations").selectOption({ label: "Roboto" });
  expect(await family(b, ".messages")).toContain("Roboto Variable");
  expect(await measures(b)).toEqual(["16px", "24px", "normal"]);
  // And back to what comes without choosing.
  await b.getByLabel("Typeface of conversations").selectOption({ label: "Inter" });
  await b.getByLabel("Typeface of the interface").selectOption({ label: "Roboto" });
  expect(await family(b, ".messages")).toContain("Inter Variable");
  expect(await family(b, ".room > header h2")).toContain("Roboto Variable");
  expect(await measures(b)).toEqual(["15px", "22px", "-0.132px"]);
  await b.getByRole("button", { name: "Close" }).click();
  // The conversation and what is written are black on white, and white on black in dark mode,
  // the box a filled field a step off that ground (its surface-container-high); the rest keeps
  // the theme's grey ground (not white, not black).
  const colours = async (page: Page) => ({
    conversation: await page.locator(".messages").evaluate((el) => getComputedStyle(el).backgroundColor),
    said: await messages(page).getByText("one", { exact: true }).evaluate((el) => getComputedStyle(el).color),
    box: await page.locator(".composer .box").evaluate((el) => getComputedStyle(el).backgroundColor),
    written: await composer(page).evaluate((el) => getComputedStyle(el).color),
    rest: await page.locator("body").evaluate((el) => getComputedStyle(el).backgroundColor),
  });
  const white = "rgb(255, 255, 255)";
  const black = "rgb(0, 0, 0)";
  expect(await colours(b)).toEqual({ conversation: white, said: black, box: "rgb(236, 236, 236)", written: black, rest: "rgb(249, 249, 249)" });
  await b.emulateMedia({ colorScheme: "dark" });
  expect(await colours(b)).toEqual({ conversation: black, said: white, box: "rgb(36, 36, 36)", written: white, rest: "rgb(19, 19, 19)" });
  await b.emulateMedia({ colorScheme: "light" });
  await attention(b, false);

  // What Ann writes now is announced on his desktop and counted in the tab. Nobody has
  // read it yet.
  await say(a, "two");
  await expect(b).toHaveTitle("(1) smaltino");
  // Unread, so its name is in bold.
  await expect(conversation.locator(".list-row-headline")).toHaveCSS("font-weight", "600");
  // The tab's icon carries the count too, drawn over the plain icon.
  const iconHref = () => b.evaluate(() => document.querySelector('link[rel="icon"]')?.getAttribute("href") ?? "");
  await expect.poll(iconHref).toMatch(/^data:image\/png/);
  // In the bottom right corner, and large: red beside the figure and under it, and none
  // of it at the top, where it used to be too small to read.
  const red = (x: number, y: number) =>
    b.evaluate(async ([x, y]) => {
      const image = new Image();
      image.src = document.querySelector<HTMLLinkElement>('link[rel="icon"]')!.href;
      await image.decode();
      const canvas = document.createElement("canvas");
      canvas.width = image.width;
      canvas.height = image.height;
      const ctx = canvas.getContext("2d")!;
      ctx.drawImage(image, 0, 0);
      const [r, g, blue] = ctx.getImageData(x!, y!, 1, 1).data;
      return r! > 180 && g! < 90 && blue! < 90;
    }, [x, y]);
  expect(await red(44, 60)).toBe(true);
  expect(await red(29, 44)).toBe(true);
  expect(await red(54, 8)).toBe(false);
  await expect.poll(() => shownNotifications(b)).toEqual([{ title: ann.name, body: "two" }]);
  await expect(messages(a).getByText("two")).toBeVisible();
  await expect(messages(a).getByRole("listitem").filter({ hasText: "one" }).getByRole("button", { name: `Read by ${ben.name}` })).toBeVisible();
  // What she does see is that the server has it: the mark on her latest message.
  const sentMark = messages(a).getByRole("img", { name: "Sent" });
  await expect(messages(a).getByRole("listitem").filter({ hasText: "two" }).getByRole("img", { name: "Sent" })).toBeVisible();
  await expect(sentMark).toHaveCount(1);

  // He comes back: it is read, and Ann sees that.
  await attention(b, true);
  await expect(b).toHaveTitle("smaltino");
  await expect(conversation.locator(".list-row-headline")).toHaveCSS("font-weight", "400");
  await expect.poll(iconHref).toBe("/favicon.ico");
  await expect(messages(a).getByRole("listitem").filter({ hasText: "two" }).getByRole("button", { name: `Read by ${ben.name}` })).toBeVisible();
  await expect(readMark).toHaveCount(1);
  await expect(sentMark).toHaveCount(0);

  // While he is looking, a message in the conversation on screen is not announced: he sees it
  // there.
  await say(a, "three");
  await expect(messages(b).getByText("three")).toBeVisible();
  await expect(messages(a).getByRole("listitem").filter({ hasText: "three" }).getByRole("button", { name: `Read by ${ben.name}` })).toBeVisible();
  // A click on who has read it lists them, and a name in the list leads to who it is.
  await messages(a).getByRole("button", { name: `Read by ${ben.name}` }).click();
  await a.getByRole("dialog", { name: "Read by" }).getByRole("button").filter({ hasText: ben.userId }).click();
  await expect(a.getByRole("dialog", { name: "Read by" })).toHaveCount(0);
  await expect(a.getByRole("complementary", { name: `About ${ben.name}` })).toBeVisible();
  expect(await shownNotifications(b)).toHaveLength(1);

  // What comes for another room is announced while he looks, as in Element X: an invitation to
  // it, and what is said there once he is in.
  const annToken = await apiToken(ann);
  const shed = await createPlainRoom(annToken, "Kiln shed", [ben]);
  await expect.poll(() => shownNotifications(b)).toContainEqual({ title: `${ann.name} invited you`, body: "to Kiln shed" });
  await joinRoom(await apiToken(ben), shed);
  await sendRaw(annToken, shed, { msgtype: "m.text", body: "the shed is open" });
  await expect.poll(() => shownNotifications(b)).toContainEqual({ title: `${ann.name} in Kiln shed`, body: "the shed is open" });
  expect(await shownNotifications(b)).toHaveLength(3);
  await expect(messages(b).getByText("three")).toBeVisible();
  // A click on it leads to that room.
  const standsFor = (tag: string) => standingNotifications(b).then((all) => all.some((one) => one.tag === tag));
  expect(await standsFor(shed)).toBe(true);
  await b.evaluate((tag) => {
    type Standing = { options?: NotificationOptions; onclick: (() => void) | null };
    (window as unknown as { standingNotifications: Standing[] }).standingNotifications.find((one) => one.options?.tag === tag)?.onclick?.();
  }, shed);
  await expect(b.locator(".room > header h2")).toHaveText("Kiln shed");
  await expect(messages(b).getByText("the shed is open")).toBeVisible();
  expect(await standsFor(shed)).toBe(false);
  // Back in Ann's conversation, what comes in the shed is announced; opened from the list, the
  // shed's notification goes.
  await conversation.click();
  await expect(b.locator(".room > header h2")).toHaveText(ann.name);
  await expect(messages(b).getByText("three")).toBeVisible();
  await sendRaw(annToken, shed, { msgtype: "m.text", body: "the shed is warm" });
  await expect.poll(() => shownNotifications(b)).toContainEqual({ title: `${ann.name} in Kiln shed`, body: "the shed is warm" });
  expect(await standsFor(shed)).toBe(true);
  await row(b, "Kiln shed").click();
  await expect(messages(b).getByText("the shed is warm")).toBeVisible();
  await expect.poll(() => standsFor(shed)).toBe(false);
  expect(await shownNotifications(b)).toHaveLength(4);
});

test("light or dark as chosen in the settings, whatever the browser says", async ({ browser }) => {
  const run = runId();
  const cas = await register(`cas${run}`);
  await createEncryptedRoom(await apiToken(cas), "Glaze notes", []);
  const page = await openPage(browser);
  await page.emulateMedia({ colorScheme: "light" });
  await signIn(page, cas);
  await row(page, "Glaze notes").click();
  await expect(composer(page)).toBeEnabled();
  // The conversation's ground, the rest of the page's, and the colours the browser draws
  // its own parts in (scroll bars, fields).
  const looks = () =>
    page.evaluate(() => ({
      conversation: getComputedStyle(document.querySelector(".messages")!).backgroundColor,
      rest: getComputedStyle(document.body).backgroundColor,
      own: getComputedStyle(document.documentElement).colorScheme,
    }));
  const light = { conversation: "rgb(255, 255, 255)", rest: "rgb(249, 249, 249)" };
  const dark = { conversation: "rgb(0, 0, 0)", rest: "rgb(19, 19, 19)" };
  const settings = async () => {
    await page.getByTitle("Account", { exact: true }).click();
    await page.getByRole("tab", { name: "Settings" }).click();
  };
  const appearance = page.getByRole("radiogroup", { name: "Appearance" });
  const choose = async (name: string) => {
    await appearance.getByRole("radio", { name }).click();
    await expect(appearance.getByRole("radio", { name })).toHaveAttribute("aria-checked", "true");
  };
  // Unless something is chosen, as the browser is set.
  await settings();
  await expect(appearance.getByRole("radio", { name: "System" })).toHaveAttribute("aria-checked", "true");
  expect(await looks()).toEqual({ ...light, own: "light dark" });
  await page.emulateMedia({ colorScheme: "dark" });
  expect(await looks()).toEqual({ ...dark, own: "light dark" });
  // Light in a dark browser, and dark in a light one: at once.
  await choose("Light");
  expect(await looks()).toEqual({ ...light, own: "light" });
  await page.emulateMedia({ colorScheme: "light" });
  await choose("Dark");
  expect(await looks()).toEqual({ ...dark, own: "dark" });
  // Kept when the page is loaded again.
  await page.reload();
  await expect(composer(page)).toBeEnabled();
  expect(await looks()).toEqual({ ...dark, own: "dark" });
  await settings();
  await expect(appearance.getByRole("radio", { name: "Dark" })).toHaveAttribute("aria-checked", "true");
  // Black: dark, and the rest of the page as black as the conversation, kept as well.
  await choose("Black");
  expect(await looks()).toEqual({ conversation: "rgb(0, 0, 0)", rest: "rgb(0, 0, 0)", own: "dark" });
  await page.reload();
  await expect(composer(page)).toBeEnabled();
  expect(await looks()).toEqual({ conversation: "rgb(0, 0, 0)", rest: "rgb(0, 0, 0)", own: "dark" });
  await settings();
  // And as the browser has it again.
  await choose("System");
  expect(await looks()).toEqual({ ...light, own: "light dark" });
  await page.emulateMedia({ colorScheme: "dark" });
  expect(await looks()).toEqual({ ...dark, own: "light dark" });
  expect(await page.evaluate(() => localStorage.getItem("smaltino.appearance"))).toBeNull();

  // Larger text, everywhere: what everything is measured against grows, and is kept.
  const textSize = page.getByRole("radiogroup", { name: "Text size" });
  const measure = () => page.evaluate(() => parseFloat(getComputedStyle(document.documentElement).fontSize));
  const normal = await measure();
  await textSize.getByRole("radio", { name: "Largest" }).click();
  expect(await measure()).toBeCloseTo(normal * 1.25, 1);
  await page.reload();
  await expect(composer(page)).toBeEnabled();
  expect(await measure()).toBeCloseTo(normal * 1.25, 1);
  await settings();
  await textSize.getByRole("radio", { name: "Normal" }).click();
  expect(await measure()).toBeCloseTo(normal, 1);
});

// The browser's own size of text is the page's as it comes, as Android and iOS take the system's
// (textSize.ts): a browser set to 24 px shows the page's text at 24, which is an accessibility
// size (1.5 times the usual 16), with "Normal" chosen; the app's own sizes go on top of it.
// (It was fixed at 16 px, and such a browser showed the page as small as ever.)
test("the browser's own size of text is the page's as it comes, the app's own on top, and lays the window out", async ({ browser, browserName }) => {
  test.skip(browserName !== "chromium", "the browser's size of text is set through Chromium's DevTools");
  const run = runId();
  const ida = await register(`ida${run}`);
  await createPlainRoom(await apiToken(ida), "Tile sizes", []);
  const page = await openPage(browser, undefined, { viewport: { width: 1200, height: 760 } });
  // (As the browser's settings set it, chrome://settings/fonts: its size of text for the page.)
  const devtools = await page.context().newCDPSession(page);
  await devtools.send("Page.setFontSizes", { fontSizes: { standard: 24 } });
  await signIn(page, ida);
  const root = () => page.evaluate(() => parseFloat(getComputedStyle(document.documentElement).fontSize));
  expect(await root()).toBe(24);
  await expect(page.locator("html")).toHaveAttribute("data-large-text", "");
  await page.getByTitle("Account", { exact: true }).click();
  await page.getByRole("tab", { name: "Settings" }).click();
  const textSize = page.getByRole("radiogroup", { name: "Text size" });
  await expect(textSize.getByRole("radio", { name: "Normal" })).toHaveAttribute("aria-checked", "true");
  await textSize.getByRole("radio", { name: "Larger" }).click();
  expect(await root()).toBe(27);
  await textSize.getByRole("radio", { name: "Normal" }).click();
  expect(await root()).toBe(24);
  await expect(page.locator("html")).toHaveAttribute("data-large-text", "");

  // The layout goes by the window's width in the page's own size of text (styles.css, `container:
  // window`): one pane at a time below 44rem. At 24 px a window of 1200 is 50rem, the list beside
  // the conversation; with Largest, 30 px, it is 40rem, one pane at a time, as a window of 960 is
  // at the usual size. (A media query's rem is the browser's 24 px alone: by that the list stayed
  // beside a conversation of a few words to a line.)
  const list = page.getByRole("navigation", { name: "Rooms" });
  const back = page.getByRole("button", { name: "Back to rooms" });
  await page.getByRole("dialog").getByRole("button", { name: "Close" }).click();
  await row(page, "Tile sizes").click();
  await expect(composer(page)).toBeVisible();
  await expect(list).toBeVisible();
  await expect(back).toBeHidden();
  await page.getByTitle("Account", { exact: true }).click();
  await page.getByRole("tab", { name: "Settings" }).click();
  await textSize.getByRole("radio", { name: "Largest" }).click();
  expect(await root()).toBe(30);
  await page.getByRole("dialog").getByRole("button", { name: "Close" }).click();
  await expect(composer(page)).toBeVisible();
  await expect(list).toBeHidden();
  await expect(back).toBeVisible();
  // And back: the list beside the conversation again.
  await back.click();
  await page.getByTitle("Account", { exact: true }).click();
  await page.getByRole("tab", { name: "Settings" }).click();
  await textSize.getByRole("radio", { name: "Normal" }).click();
  await page.getByRole("dialog").getByRole("button", { name: "Close" }).click();
  await row(page, "Tile sizes").click();
  await expect(composer(page)).toBeVisible();
  await expect(list).toBeVisible();
  await expect(back).toBeHidden();

  // And with the text at twice its size from the page's start, as a zoom of the text alone has it:
  // a window of 1200 is one pane at a time from the first. (Chromium measured the layout's widths
  // by the 16 px the page began with, as the sign-in form has none of them in use: styles.css.)
  const zoomed = await openPage(browser, undefined, { viewport: { width: 1200, height: 760 } });
  await zoomed.addInitScript(() =>
    document.addEventListener("DOMContentLoaded", () => {
      const twice = document.createElement("style");
      twice.textContent = ":root { font-size: 200% !important; }";
      document.head.append(twice);
    }),
  );
  await signIn(zoomed, ida);
  await row(zoomed, "Tile sizes").click();
  await expect(composer(zoomed)).toBeVisible();
  await expect(zoomed.getByRole("navigation", { name: "Rooms" })).toBeHidden();
  await expect(zoomed.getByRole("button", { name: "Back to rooms" })).toBeVisible();
});

// The theme is the account's (the design lead, 2026-11-28): smaltino's own with one of its
// accents, or one of the known colour schemes, each in its own ground and accent, the
// conversation in its colours too; chosen on one device, shown on every other.
test("themes: each in its own ground and accent, and the same on another device of the account", async ({ browser }) => {
  const run = runId();
  const tilde = await register(`tilde${run}`);
  const token = await apiToken(tilde);
  await createPlainRoom(token, "Swatches");
  const page = await openPage(browser);
  await page.emulateMedia({ colorScheme: "light" });
  await signIn(page, tilde);
  await row(page, "Swatches").click();
  await expect(composer(page)).toBeEnabled();
  const rgb = (hex: string) => `rgb(${[1, 3, 5].map((at) => parseInt(hex.slice(at, at + 2), 16)).join(", ")})`;
  // The page's ground, the conversation's, and an accent: the header over the themes.
  const looks = (on: Page) =>
    on.evaluate(() => ({
      ground: getComputedStyle(document.body).backgroundColor,
      conversation: getComputedStyle(document.querySelector(".messages")!).backgroundColor,
      accent: getComputedStyle(document.querySelector(".theme-choice .section-header") ?? document.body).color,
    }));
  await page.getByTitle("Account", { exact: true }).click();
  await page.getByRole("tab", { name: "Settings" }).click();
  const themes = page.getByRole("radiogroup", { name: "Theme" });
  await expect(themes.getByRole("radio")).toHaveCount(THEMES.length);
  // smaltino's own as it comes: the gold on grey, the conversation white.
  await expect(themes.getByRole("radio", { name: "smaltino" })).toBeChecked();
  const gold = THEMES[0]!.sample;
  expect(await looks(page)).toEqual({ ground: rgb(gold.light!.ground), conversation: "rgb(255, 255, 255)", accent: rgb(gold.light!.accent) });
  const appearance = page.getByRole("radiogroup", { name: "Appearance" });
  for (const theme of THEMES.slice(1)) {
    await themes.getByRole("radio", { name: theme.name }).click();
    await expect(themes.getByRole("radio", { name: theme.name })).toBeChecked();
    await expect(page.locator("html")).toHaveAttribute("data-palette", theme.id);
    // In a known scheme the conversation is in its ground too; no accent of smaltino's, no black.
    await expect(page.getByRole("radiogroup", { name: "Accent colour" })).toHaveCount(0);
    if (theme.light) {
      await expect(appearance.getByRole("radio")).toHaveCount(3);
      await page.emulateMedia({ colorScheme: "light" });
      const light = theme.sample.light!;
      await expect.poll(() => looks(page), `${theme.name} in light`).toEqual({ ground: rgb(light.ground), conversation: rgb(light.ground), accent: rgb(light.accent) });
    } else {
      // Dark only, as the browser is light: no choice of light or dark, and it says why.
      await expect(appearance).toHaveCount(0);
      await expect(page.getByText(`${theme.name} comes in dark only.`)).toBeVisible();
      await expect(page.locator("html")).toHaveAttribute("data-theme", "dark");
    }
    await page.emulateMedia({ colorScheme: theme.light ? "dark" : "light" });
    const dark = theme.sample.dark;
    await expect.poll(() => looks(page), `${theme.name} in dark`).toEqual({ ground: rgb(dark.ground), conversation: rgb(dark.ground), accent: rgb(dark.accent) });
    await page.emulateMedia({ colorScheme: "light" });
  }
  // The account keeps the last.
  const last = THEMES[THEMES.length - 1]!;
  await expect.poll(() => accountData(token, tilde.userId, "net.oele.smaltino.theme")).toEqual({ theme: last.id, accent: "gold" });

  // smaltino's again, with teal: only the accent changes, and the conversation is white again.
  await themes.getByRole("radio", { name: "smaltino" }).click();
  await expect(page.locator("html")).not.toHaveAttribute("data-palette");
  const accents = page.getByRole("radiogroup", { name: "Accent colour" });
  await expect(accents.getByRole("radio")).toHaveCount(ACCENTS.length);
  await expect(accents.getByRole("radio", { name: "Gold" })).toHaveAttribute("aria-checked", "true");
  await accents.getByRole("radio", { name: "Teal" }).click();
  await expect(accents.getByRole("radio", { name: "Teal" })).toHaveAttribute("aria-checked", "true");
  const teal = ACCENTS.find((accent) => accent.id === "teal")!.sample;
  await expect.poll(() => looks(page)).toEqual({ ground: rgb(gold.light!.ground), conversation: "rgb(255, 255, 255)", accent: rgb(teal.light.accent) });
  await expect(appearance.getByRole("radio")).toHaveCount(4);
  await expect.poll(() => accountData(token, tilde.userId, "net.oele.smaltino.theme")).toEqual({ theme: "smaltino", accent: "teal" });

  // Another device of the account starts in it.
  const other = await openPage(browser);
  await other.emulateMedia({ colorScheme: "light" });
  await signIn(other, tilde);
  await expect(other.locator("html")).toHaveAttribute("data-accent", "teal");
  await row(other, "Swatches").click();
  await expect(composer(other)).toBeEnabled();
  await expect.poll(() => looks(other)).toMatchObject({ ground: rgb(gold.light!.ground), conversation: "rgb(255, 255, 255)" });
  // And follows what is chosen on the first, as it is chosen.
  await themes.getByRole("radio", { name: "Solarized" }).click();
  await expect(other.locator("html")).toHaveAttribute("data-palette", "solarized");
  const solarized = THEMES.find((theme) => theme.id === "solarized")!.sample.light!;
  await expect.poll(() => looks(other)).toMatchObject({ ground: rgb(solarized.ground), conversation: rgb(solarized.ground) });
  // Kept here for the next start, before the account is there again.
  await other.reload();
  await expect(other.locator("html")).toHaveAttribute("data-palette", "solarized");
});

test("room details: its name and topic, and the people in it", async ({ browser }) => {
  const run = runId();
  const hana = await register(`hana${run}`);
  const igor = await register(`igor${run}`);
  const juno = await register(`juno${run}`);
  // (For what Hana does over the API further on: taken before her sign-in on the page.)
  const hanaToken = await apiToken(hana);
  const h = await openPage(browser);
  const i = await openPage(browser);
  await signIn(h, hana);
  await signIn(i, igor);

  const roomName = `Studio ${run}`;
  await startNew(h, "New room");
  await h.getByLabel("Room name").fill(roomName);
  await h.getByLabel("Invite someone (optional)").fill(igor.userId);
  await h.getByRole("button", { name: igor.userId }).click();
  await h.getByRole("button", { name: "Create room" }).click();
  await expect(h.getByRole("heading", { name: roomName })).toBeVisible();
  // Named rooms appear in the Rooms filter and stay out of DMs.
  await chooseFilter(h, "Rooms");
  await expect(row(h, roomName)).toBeVisible();
  await chooseFilter(h, "DMs");
  await expect(row(h, roomName)).toHaveCount(0);
  await chooseFilter(h, "All conversations");

  // The one who made the room sees both people, Igor as invited: the room's name leads to
  // its info, and its people are a row there.
  await h.getByRole("heading", { name: roomName }).getByRole("button").click();
  await h.getByRole("complementary", { name: "Room info" }).getByRole("button", { name: /^People/ }).click();
  await expect(h.getByRole("complementary", { name: "People" })).toBeVisible();
  const people = h.getByRole("list", { name: "People" });
  const entry = (user: User) => people.getByRole("listitem").filter({ hasText: user.userId });
  await expect(entry(hana)).toContainText("You");
  await expect(entry(igor)).toContainText("Invited");

  // Igor joins, which shows while the details are open.
  await expandSection(i, "Invites");
  await row(i, roomName).click();
  await i.getByRole("button", { name: "Accept" }).click();
  await expect(composer(i)).toBeEnabled();
  await expect(entry(igor)).not.toContainText("Invited");
  // They stand in groups by what they may do, and the list can be searched.
  await expect(people.getByRole("heading", { name: "Admins (1)" })).toBeVisible();
  await expect(people.getByRole("heading", { name: "Members (1)" })).toBeVisible();
  await expect(people.getByRole("heading", { name: /Invited/ })).toHaveCount(0);
  await h.getByLabel("Find someone in this room").fill(igor.name.slice(0, 6).toUpperCase());
  await expect(entry(igor)).toBeVisible();
  await expect(entry(hana)).toHaveCount(0);
  await h.getByLabel("Find someone in this room").fill("nobody at all");
  await expect(h.getByText("Nobody here by that name.")).toBeVisible();
  await h.getByLabel("Find someone in this room").fill("");
  await expect(entry(hana)).toBeVisible();

  // A new name and a topic reach Igor: in the room's header and in his list. They are
  // changed from the room's info, with "Edit", as on Android.
  await h.getByRole("button", { name: "Back to the room info" }).click();
  const hanasInfo = h.getByRole("complementary", { name: "Room info" });
  await hanasInfo.getByRole("button", { name: "Edit" }).click();
  const editing = h.getByRole("dialog", { name: "Name and topic" });
  const newName = `Workshop ${run}`;
  await editing.getByLabel("Room name").fill(newName);
  await editing.getByLabel("Topic").fill("Glass and grout");
  await editing.getByRole("button", { name: "Save" }).click();
  await expect(editing).toHaveCount(0);
  await expect(i.getByRole("heading", { name: newName })).toBeVisible();
  await expect(i.getByText("2 people · Glass and grout")).toBeVisible();
  await expect(row(i, newName)).toBeVisible();
  // And a picture, which shows in Igor's list.
  await hanasInfo.locator('input[type="file"]').setInputFiles(PICTURE);
  await expect(row(i, newName).locator("img.avatar")).toBeVisible();

  // Igor can look, and has nothing to change or to remove anyone with.
  const igorsInfo = await roomInfo(i);
  await expect(igorsInfo.getByText("Glass and grout")).toBeVisible();
  // Under the room's name, in marks as Element X's, what kind of room it is: encrypted, and
  // not open to anyone. It has no address yet, and so no line for one.
  await expect(igorsInfo.locator(".room-info-head .mark")).toHaveText(["End-to-end encrypted"]);
  await expect(igorsInfo.locator(".room-info-address")).toHaveCount(0);
  // Hana gives it an address (here from another of her devices): it shows under the room's
  // name, as in Element X, between the name and the topic.
  const [studio] = await joinedRooms(hanaToken);
  const address = await setRoomAddress(hanaToken, hana.userId, studio!, `studio-${run}`);
  await expect(igorsInfo.locator(".room-info-address")).toHaveText(address);
  const top = async (at: Locator) => (await at.boundingBox())!.y;
  expect(await top(igorsInfo.getByRole("heading", { name: newName }))).toBeLessThan(await top(igorsInfo.locator(".room-info-address")));
  expect(await top(igorsInfo.locator(".room-info-address"))).toBeLessThan(await top(igorsInfo.getByText("Glass and grout")));
  await expect(igorsInfo.getByRole("button", { name: "Edit" })).toHaveCount(0);
  await expect(igorsInfo.getByRole("button", { name: "Change picture" })).toHaveCount(0);
  // A click on the room's picture shows it by itself, whole; two steps in and one drag
  // later it is larger and elsewhere, and Escape closes only that view.
  await i.getByRole("button", { name: `Show picture of ${newName}` }).click();
  const roomPicture = i.getByRole("dialog", { name: newName, exact: true }).getByRole("img", { name: newName });
  await expect.poll(() => roomPicture.evaluate((img: HTMLImageElement) => img.naturalWidth)).toBe(64);
  const before = (await roomPicture.boundingBox())!;
  // The wheel zooms towards the pointer: the corner under it stays where it is.
  await i.mouse.move(before.x + 1, before.y + 1);
  await i.mouse.wheel(0, -100);
  await expect.poll(async () => Math.round((await roomPicture.boundingBox())!.width)).toBe(Math.round(before.width * 1.25));
  const after = (await roomPicture.boundingBox())!;
  expect(after.x).toBeCloseTo(before.x - 0.25, 0);
  expect(after.y).toBeCloseTo(before.y - 0.25, 0);
  await i.keyboard.press("Escape");
  await expect(roomPicture).toHaveCount(0);
  await expect(igorsInfo.getByText("Glass and grout")).toBeVisible();
  await igorsInfo.getByRole("button", { name: /^People/ }).click();
  await expect(i.getByRole("list", { name: "People" })).toBeVisible();
  await i.getByRole("button", { name: "Close" }).click();
  // The room's name is one button to its info, as in Element X, WhatsApp and Signal, which says where it leads; there is no "i" of its own. The picture
  // beside the name and the line under it lead there as well; each closes it again. Its
  // people are a page of the info, and back from there leads to the info.
  const title = i.locator(".room > header").getByRole("button", { name: newName });
  await expect(title).toHaveAccessibleDescription("Show the room info");
  await expect(i.getByRole("button", { name: "Room info", exact: true })).toHaveCount(0);
  // (Clicked where they are drawn: the button's area lies over them.)
  await i.locator(".room > header .avatar").click({ force: true });
  await expect(igorsInfo.getByText("Glass and grout")).toBeVisible();
  await expect(title).toHaveAttribute("aria-expanded", "true");
  await i.locator(".room > header .avatar").click({ force: true });
  await expect(igorsInfo).toHaveCount(0);
  await i.locator(".room > header .room-about").click({ force: true });
  await expect(igorsInfo.getByText("Glass and grout")).toBeVisible();
  await title.click();
  await expect(igorsInfo).toHaveCount(0);
  await expect(title).toHaveAttribute("aria-expanded", "false");
  await title.click();
  await igorsInfo.getByRole("button", { name: /^People/ }).click();
  const igorsPeople = i.getByRole("complementary", { name: "People" });
  await expect(igorsPeople.getByRole("list", { name: "People" })).toBeVisible();
  await i.getByRole("button", { name: "Back to the room info" }).click();
  await expect(igorsInfo.getByText("Glass and grout")).toBeVisible();
  await i.getByRole("button", { name: "Close" }).click();

  // Hana names Igor in a message. A click on the name shows who that is, beside the
  // conversation, with what she may do about him; it leads to no other site.
  await h.getByRole("button", { name: "Close" }).click();
  await composer(h).pressSequentially("@ig");
  await expect(h.getByRole("listbox", { name: "People to mention" }).getByRole("option")).toHaveCount(1);
  await composer(h).press("Enter");
  await composer(h).pressSequentially("is the kiln free?");
  await composer(h).press("Enter");
  const named = messages(h).getByRole("listitem").filter({ hasText: "is the kiln free?" }).getByRole("link");
  await named.click();
  const about = h.getByRole("complementary", { name: `About ${igor.name}` });
  await expect(about.getByText(igor.userId)).toBeVisible();
  await expect(about.getByRole("button", { name: "Remove from room" })).toBeVisible();
  expect(h.context().pages()).toHaveLength(1);
  await about.getByRole("button", { name: "Close" }).click();
  await expect(about).toHaveCount(0);
  // The picture beside someone else's message and the name over it show who wrote it, the
  // one as the other.
  await expect(messages(i).getByText("is the kiln free?")).toBeVisible();
  const sender = messages(i).getByRole("button", { name: `About ${hana.name}` }).first();
  const herself = i.getByRole("complementary", { name: `About ${hana.name}` });
  for (const part of [".avatar", ".sender-name"]) {
    await sender.locator(part).click();
    await expect(herself.getByText(hana.userId)).toBeVisible();
    await herself.getByRole("button", { name: "Close" }).click();
    await expect(herself).toHaveCount(0);
  }

  // What Hana does to someone else's place in the room (here from another of her devices)
  // is said with her name and why: to Igor as hers, to her
  // as what she did. As one line, whatever the reason's lines; never as markup.
  await inviteToRoom(hanaToken, studio!, juno);
  await expect(messages(i).getByText(`${hana.name} invited ${juno.name}`)).toBeVisible();
  await expect(messages(h).getByText(`You invited ${juno.name}`)).toBeVisible();
  await joinRoom(await apiToken(juno), studio!);
  await expect(messages(i).getByText(`${juno.name} joined`)).toBeVisible();
  await banFromRoom(hanaToken, studio!, juno, "glaze in\nthe <b>sink</b>");
  await expect(messages(i).getByText(`${hana.name} removed and banned ${juno.name}: glaze in the <b>sink</b>`)).toBeVisible();
  await expect(messages(h).getByText(`You removed and banned ${juno.name}: glaze in the <b>sink</b>`)).toBeVisible();
  await unbanFromRoom(hanaToken, studio!, juno);
  await expect(messages(i).getByText(`${hana.name} unbanned ${juno.name}`)).toBeVisible();

  // Hana takes Igor out, from his row among the room's people, which shows him as his
  // name does (as on Android): the room leaves his list.
  await roomInfo(h, "People");
  await entry(igor).click();
  await about.getByRole("button", { name: "Remove from room" }).click();
  await about.getByRole("alertdialog").getByRole("button", { name: "Remove" }).click();
  await expect(row(i, newName)).toHaveCount(0);
  await expect(about.getByText("Not in this room.")).toBeVisible();
  // And he leaves her list of the room's people.
  await roomInfo(h, "People");
  await expect(entry(hana)).toBeVisible();
  await expect(entry(igor)).toHaveCount(0);
  await h.getByRole("button", { name: "Close" }).click();
  await expect(h.getByText("Only you")).toBeVisible();

  // His name in her message still leads to him, as someone who is not here, and from
  // there to a conversation with him.
  await named.click();
  await expect(about.getByText("Not in this room.")).toBeVisible();
  await about.getByRole("button", { name: "Close" }).click();
  // So does the line that says he was removed. Gone from the room, he can still be
  // banned from it, and the ban lifted.
  await messages(h).getByRole("button", { name: `You removed ${igor.name}` }).click();
  await expect(about.getByText("Not in this room.")).toBeVisible();
  await expect(about.getByRole("button", { name: "Remove from room" })).toHaveCount(0);
  await about.getByRole("button", { name: "Ban from room" }).click();
  await about.getByRole("alertdialog").getByLabel("Reason (optional)").fill("left the kiln on");
  await about.getByRole("alertdialog").getByRole("button", { name: "Ban" }).click();
  await expect(about.getByText("Banned from this room. Reason: left the kiln on")).toBeVisible();
  await expect(messages(h).getByText(`You banned ${igor.name}: left the kiln on`)).toBeVisible();
  await expect(about.getByRole("button", { name: "Ban from room" })).toHaveCount(0);
  await expect(about.getByRole("button", { name: "Unban" })).toBeVisible();
  // The room's people list him among the banned, with the reason; his row leads to him,
  // where the ban is lifted. (The room's info takes the place of his panel.)
  await roomInfo(h, "People");
  await expect(about).toHaveCount(0);
  await expect(people.getByRole("heading", { name: "Banned (1)" })).toBeVisible();
  await expect(entry(igor)).toContainText("left the kiln on");
  await entry(igor).click();
  await about.getByRole("button", { name: "Unban" }).click();
  await expect(about.getByRole("button", { name: "Ban from room" })).toBeVisible();
  await expect(about.getByText("Not in this room.")).toBeVisible();
  await about.getByRole("button", { name: "Message" }).click();
  await expect(h.locator(".room > header").getByRole("heading", { name: igor.name })).toBeVisible();
  await expect(about).toHaveCount(0);
});

/**
 * What on the page can be scrolled by a few pixels only: a box that is a hair too small for
 * what is in it, and shows a scroll bar that nobody meant. Each is named with by how much.
 */
function strayScrollBars(page: Page): Promise<string[]> {
  return page.evaluate(() => {
    const found: string[] = [];
    for (const element of document.querySelectorAll<HTMLElement>("*")) {
      const style = getComputedStyle(element);
      const name = `${element.tagName.toLowerCase()}${element.className && typeof element.className === "string" ? `.${element.className.trim().replace(/\s+/g, ".")}` : ""}`;
      const axes: [string, string, number, number][] = [
        ["high", style.overflowY, element.scrollHeight, element.clientHeight],
        ["wide", style.overflowX, element.scrollWidth, element.clientWidth],
      ];
      for (const [way, overflow, needed, room] of axes) {
        if ((overflow !== "auto" && overflow !== "scroll") || room === 0) continue;
        const by = needed - room;
        // More than this is a list or a text that is meant to scroll.
        if (by > 0 && by <= 12) found.push(`${name} is ${by}px too ${way} for its box`);
      }
    }
    return found;
  });
}

// What can be done with someone else's long message comes up beside it, and with the room's
// info open beside the conversation there was no room for it there: it went past the
// conversation's edge, and a scroll bar across came and went with the pointer. Where the conversation is narrow it stands over the message, inside.
test("a message's actions stay inside a conversation narrowed by the room's info", async ({ browser }) => {
  const run = runId();
  const ada = await register(`ada${run}`);
  const grace = await register(`grace${run}`);
  await createEncryptedRoom(await apiToken(ada), "Glaze notes", [grace]);
  const a = await openPage(browser);
  const g = await openPage(browser);
  await signIn(a, ada);
  await signIn(g, grace);
  await expandSection(g, "Invites");
  await row(g, "Glaze notes").click();
  await g.getByRole("button", { name: "Accept" }).click();
  await expect(composer(g)).toBeEnabled();
  const long = "a sentence about the glaze that goes on and on, ".repeat(10).trim();
  await say(g, long);
  await row(a, "Glaze notes").click();
  const told = messages(a).locator("li.message", { hasText: long });
  await expect(told).toBeVisible();
  for (const width of [1600, 1280]) {
    await a.setViewportSize({ width, height: 900 });
    for (const withInfo of [false, true]) {
      if (withInfo) await roomInfo(a);
      await told.hover();
      const actions = told.locator(".message-actions");
      await expect(actions).toBeVisible();
      const [box, room] = [await actions.boundingBox(), await messages(a).boundingBox()];
      expect(box!.x + box!.width, `the actions' right edge, ${width} wide${withInfo ? ", with the room's info" : ""}`).toBeLessThanOrEqual(room!.x + room!.width);
      expect(await messages(a).evaluate((list) => list.scrollWidth - list.clientWidth), "nothing to scroll to sideways").toBeLessThanOrEqual(0);
      if (withInfo) await a.getByRole("complementary", { name: "Room info" }).getByRole("button", { name: "Close" }).click();
    }
  }
});

// The three apps look alike: where the web was found to be off beside Android and
// iOS (2026-11-24), it is measured against Android's measures and colours. At a device's
// width a message's ground takes up to 78% of the screen, as on Android (GROUND_SHARE in
// Room.kt), not the half it took with room kept beside it for what can be done with it;
// the unread badges in the list are in the accent, red where the reader was named
// (UnreadBadge in Rooms.kt); reactions are pills, one's own filled with the secondary
// container, the others on the conversation's ground, all edged with its outline variant.
test("as on Android: a message's ground at a device's width, the list's badges, reactions", async ({ browser }) => {
  const run = runId();
  const ada = await register(`lkada${run}`);
  const bo = await register(`lkbo${run}`);
  const hers = await apiToken(ada);
  const his = await apiToken(bo);
  const roomName = `Tea ${run}`;
  const roomId = await createPublicRoom(his, roomName, `tea${run}`, "glazes");
  const joined = await fetch(`${LAB}/_matrix/client/v3/join/${encodeURIComponent(roomId)}`, {
    method: "POST",
    headers: { authorization: `Bearer ${hers}`, "content-type": "application/json" },
    body: "{}",
  });
  expect(joined.ok).toBe(true);
  const a = await openPage(browser, undefined, { viewport: { width: 402, height: 874 } });
  await signIn(a, ada);
  const light = { primary: "rgb(126, 87, 15)", onPrimary: "rgb(255, 255, 255)", error: "rgb(186, 26, 26)", onError: "rgb(255, 255, 255)" };
  const dark = { primary: "rgb(243, 189, 110)", onPrimary: "rgb(68, 43, 0)", error: "rgb(255, 180, 171)", onError: "rgb(105, 0, 5)" };
  const painted = (el: Element) => {
    const style = getComputedStyle(el);
    const box = el.getBoundingClientRect();
    return {
      fill: style.backgroundColor,
      ink: style.color,
      edge: style.borderTopWidth === "0px" ? "none" : style.borderTopColor,
      round: parseFloat(style.borderTopLeftRadius) >= box.height / 2,
      weight: style.fontWeight,
      high: box.height,
    };
  };

  // Bo writes: a badge in the accent. He names Ada: red.
  const long = "Hello from Bo, the kiln is at 800 degrees and the glaze on the blue bowls is running down their sides";
  const hello = await sendRaw(his, roomId, { msgtype: "m.text", body: long });
  const badge = row(a, roomName).locator(".badge");
  await expect(badge).toHaveText("1");
  for (const [scheme, colours] of [["dark", dark], ["light", light]] as const) {
    await a.emulateMedia({ colorScheme: scheme });
    expect(await badge.evaluate(painted), `the badge, ${scheme}`).toMatchObject({ fill: colours.primary, ink: colours.onPrimary, edge: "none", round: true, weight: "600", high: 20 });
  }
  await sendRaw(his, roomId, { msgtype: "m.text", body: `${ada.name}: tea at four?`, "m.mentions": { user_ids: [ada.userId] } });
  await expect(badge).toHaveText("2");
  await expect(badge).toHaveClass(/\bmention\b/);
  for (const [scheme, colours] of [["dark", dark], ["light", light]] as const) {
    await a.emulateMedia({ colorScheme: scheme });
    expect(await badge.evaluate(painted), `the badge where Ada is named, ${scheme}`).toMatchObject({ fill: colours.error, ink: colours.onError, round: true });
  }

  // Bo reacts to his message twice, from another app; Ada's own long message, and a
  // picture of hers, from another of her devices.
  const react = async (key: string) => {
    const reacted = await fetch(`${LAB}/_matrix/client/v3/rooms/${encodeURIComponent(roomId)}/send/m.reaction/r-${runId()}`, {
      method: "PUT",
      headers: { authorization: `Bearer ${his}`, "content-type": "application/json" },
      body: JSON.stringify({ "m.relates_to": { rel_type: "m.annotation", event_id: hello, key } }),
    });
    expect(reacted.ok).toBe(true);
  };
  await react("👍");
  await react("🎉");
  const mine = "Hi Bo, from Ada: too hot for the blue, let it cool before you open the door";
  await sendRaw(hers, roomId, { msgtype: "m.text", body: mine });
  const uploaded = await fetch(`${LAB}/_matrix/media/v3/upload?filename=wall.png`, {
    method: "POST",
    headers: { authorization: `Bearer ${hers}`, "content-type": "image/png" },
    body: readFileSync(WALL),
  });
  expect(uploaded.ok).toBe(true);
  const { content_uri } = (await uploaded.json()) as { content_uri: string };
  await sendRaw(hers, roomId, { msgtype: "m.image", body: "wall.png", url: content_uri, info: { mimetype: "image/png", w: 64, h: 48 } });

  await row(a, roomName).click();
  const bos = messages(a).locator("li.message", { hasText: long });
  const adas = messages(a).locator("li.message", { hasText: mine });
  const wall = messages(a).getByRole("button", { name: "Show picture: wall.png" });
  await expect(bos.getByRole("button", { name: "🎉, 1" })).toBeVisible();
  await bos.getByRole("button", { name: "👍, 1" }).click();
  const own = bos.getByRole("button", { name: "👍, 2" });
  await expect(own).toHaveAttribute("aria-pressed", "true");
  const others = bos.getByRole("button", { name: "🎉, 1" });
  await expect(wall).toBeVisible();

  // A ground, someone else's or one's own, and a picture by itself, take 78% of the page.
  const across = a.viewportSize()!.width;
  for (const [what, ground] of [
    ["Bo's ground", bos.locator(".bubble")],
    ["Ada's own ground", adas.locator(".bubble")],
    ["the picture", wall],
  ] as const) {
    expect(Math.abs((await ground.boundingBox())!.width - 0.78 * across), `${what}, ${across} wide`).toBeLessThanOrEqual(1);
  }

  // The reactions: pills, 8 pixels apart (as on Android and iOS), in Android's colours, light and dark.
  const inChat = {
    light: { own: "rgb(250, 222, 188)", onOwn: "rgb(86, 68, 42)", ground: "rgb(255, 255, 255)", onGround: "rgb(0, 0, 0)", edge: "rgb(212, 212, 212)" },
    dark: { own: "rgb(86, 68, 42)", onOwn: "rgb(250, 222, 188)", ground: "rgb(0, 0, 0)", onGround: "rgb(255, 255, 255)", edge: "rgb(58, 58, 58)" },
  };
  // (Not under the pointer, where a reaction has the hover's layer over its colour.)
  await a.mouse.move(0, 0);
  for (const scheme of ["dark", "light"] as const) {
    await a.emulateMedia({ colorScheme: scheme });
    const colours = inChat[scheme];
    expect(await own.evaluate(painted), `one's own reaction, ${scheme}`).toMatchObject({ fill: colours.own, ink: colours.onOwn, edge: colours.edge, round: true, weight: "500" });
    expect(await others.evaluate(painted), `someone else's reaction, ${scheme}`).toMatchObject({ fill: colours.ground, ink: colours.onGround, edge: colours.edge, round: true, weight: "500" });
  }
  const pills = await bos.locator(".reactions.given .reaction").evaluateAll((all) => all.map((pill) => pill.getBoundingClientRect()));
  expect(pills).toHaveLength(2);
  expect(Math.round(pills[1]!.left - pills[0]!.right)).toBe(8);

  // A wide window keeps the room beside a ground for what can be done with it, as before.
  await a.setViewportSize({ width: 1280, height: 900 });
  await expect(a.getByRole("navigation", { name: "Rooms" })).toBeVisible();
  const conversation = await messages(a).evaluate((list) => {
    const holder = list.closest(".messages")!;
    const style = getComputedStyle(holder);
    return holder.clientWidth - parseFloat(style.paddingLeft) - parseFloat(style.paddingRight);
  });
  const widest = Math.min(0.78 * conversation, conversation - 14 * 16 - 29);
  expect(Math.abs((await bos.locator(".bubble").boundingBox())!.width - widest), "Bo's ground, 1280 wide").toBeLessThanOrEqual(1);
  expect(Math.abs((await wall.boundingBox())!.width - Math.min(0.78 * conversation, 400)), "the picture, 1280 wide").toBeLessThanOrEqual(1);
});

// A box a pixel too small for what is in it shows a scroll bar of its own: under the
// account's tabs once, beside the box to write in before that. The screens are walked
// through, wide and narrow, and nothing on them may scroll by a few pixels.
test("nothing shows a scroll bar that was not meant", async ({ browser }) => {
  const run = runId();
  const rik = await register(`rik${run}`);
  const page = await openPage(browser);
  await signIn(page, rik);
  await startNew(page, "New room");
  await page.getByLabel("Room name").fill(`Glaze room ${run}`);
  const wide = page.viewportSize()!;
  const look = async (where: string) => {
    for (const size of [wide, { width: 390, height: 780 }]) {
      await page.setViewportSize(size);
      await expect.poll(() => strayScrollBars(page), { message: `${where}, ${size.width} wide` }).toEqual([]);
    }
    await page.setViewportSize(wide);
  };
  await look("the new chat dialog");
  await page.getByRole("button", { name: "Create room" }).click();
  await expect(composer(page)).toBeEnabled();
  await look("an empty conversation");
  await say(page, "one line");
  await composer(page).fill("a line that waits in the box");
  await look("a conversation, with words in the box");
  await composer(page).fill("two\nlines");
  await look("two lines in the box");
  await composer(page).fill("");

  // An answer to a long message: what is being answered stands above the box cut short,
  // not as one line as long as the message, and the button that takes the answer back
  // stays within reach. (Long enough that the conversation, on a device's width, is a list
  // that scrolls by far more than a few pixels: at twelve times, with the line kept for who
  // is typing, it was 6 pixels higher than its box, which looks like a box a hair too small.)
  const long = "a sentence that goes on and on, ".repeat(20).trim();
  await say(page, long);
  const told = messages(page).locator("li.message", { hasText: long });
  await told.hover();
  await told.getByRole("button", { name: "Reply" }).click();
  const takeBack = page.locator(".drafting").getByRole("button", { name: "Cancel" });
  await expect(takeBack).toBeVisible();
  for (const size of [wide, { width: 390, height: 780 }]) {
    await page.setViewportSize(size);
    await expect(takeBack, `the way back from an answer, ${size.width} wide`).toBeInViewport({ ratio: 1 });
  }
  await page.setViewportSize(wide);
  await look("an answer to a long message");
  await takeBack.click();
  await expect(page.locator(".drafting")).toHaveCount(0);

  await page.getByRole("button", { name: "Emoji", exact: true }).click();
  await expect(page.getByRole("dialog", { name: "Emoji" }).getByRole("button", { name: "grinning face", exact: true })).toBeVisible();
  // The emoji themselves are a list that scrolls, by far more than a few pixels.
  await look("the emoji picker");
  await page.keyboard.press("Escape");

  await composer(page).fill("/help");
  await composer(page).press("Enter");
  await expect(page.getByRole("dialog", { name: "Commands" })).toBeVisible();
  await look("the list of commands");
  await page.getByRole("dialog", { name: "Commands" }).getByRole("button", { name: "Close" }).click();

  // The long message once more: the conversation narrowed by the room's info is then a list
  // that scrolls by far more than a few pixels too, wide as narrow, whatever the engine's lines
  // (in WebKit, 1280 wide, it was 9 pixels higher than its box with the message once).
  await say(page, long);
  await expect(messages(page).locator("li.message", { hasText: long })).toHaveCount(2);
  await roomInfo(page);
  await look("the room's info");
  await page.getByRole("complementary", { name: "Room info" }).getByRole("button", { name: /^People/ }).click();
  await expect(page.getByRole("list", { name: "People" })).toBeVisible();
  await look("the room's people");
  await page.getByRole("complementary", { name: "People" }).getByRole("button", { name: "Close" }).click();

  await page.getByTitle("Account", { exact: true }).click();
  for (const tab of ["Profile", "Settings", "Security", "Devices"]) {
    await page.getByRole("tab", { name: tab }).click();
    await expect(page.getByRole("tab", { name: tab })).toHaveAttribute("aria-selected", "true");
    await look(`the account, under ${tab}`);
  }
});

// What one does about a room for oneself, from the dots on its row in the list; and what
// those who keep order may do in it.
test("keeping a room: favourites, unread, how much to hear; a moderator deletes; @room; spoilers", async ({ browser }) => {
  // Long, and longer for waiting until a timeline emptied by an ignore is filled again.
  test.setTimeout(90_000);
  const run = runId();
  const uma = await register(`uma${run}`);
  const vic = await register(`vic${run}`);
  const u = await openPage(browser);
  const v = await openPage(browser);
  await signIn(u, uma);
  await signIn(v, vic);
  const roomName = `Shelf ${run}`;
  await startNew(u, "New room");
  await u.getByLabel("Room name").fill(roomName);
  await u.getByLabel("Invite someone (optional)").fill(vic.userId);
  await u.getByRole("button", { name: vic.userId }).click();
  await u.getByRole("button", { name: "Create room" }).click();
  await expect(u.getByRole("heading", { name: roomName })).toBeVisible();
  await expandSection(v, "Invites");
  await row(v, roomName).click();
  await v.getByRole("button", { name: "Accept" }).click();
  await expect(composer(v)).toBeEnabled();

  const menu = u.getByRole("menu", { name: roomName });
  const open = async () => {
    await row(u, roomName).hover();
    await u.getByRole("button", { name: `More about ${roomName}` }).click();
    await expect(menu.getByRole("menuitem").first()).toBeVisible();
  };
  // A favourite appears in its filter and keeps its place in the main list.
  await open();
  await menu.getByRole("menuitem", { name: "Add to favourites" }).click();
  await expect(menu).toHaveCount(0);
  await chooseFilter(u, "Favourites");
  await expect(row(u, roomName)).toBeVisible();
  await chooseFilter(u, "All conversations");

  // Marked as unread, its name is in bold until it is marked as read.
  await open();
  await menu.getByRole("menuitem", { name: "Mark as unread" }).click();
  await expect(row(u, roomName).locator(".list-row-headline")).toHaveCSS("font-weight", "600");
  await open();
  await menu.getByRole("menuitem", { name: "Mark as read" }).click();
  await expect(row(u, roomName).locator(".list-row-headline")).toHaveCSS("font-weight", "400");

  // How much to hear of it is kept by the server.
  await open();
  await expect(menu.getByRole("menuitemradio", { name: "All messages" })).toHaveAttribute("aria-checked", "true");
  await menu.getByRole("menuitemradio", { name: "Mute" }).click();
  await expect(menu).toHaveCount(0);
  await open();
  await expect(menu.getByRole("menuitemradio", { name: "Mute" })).toHaveAttribute("aria-checked", "true");
  await menu.getByRole("menuitemradio", { name: "All messages" }).click();
  // Put aside as of low priority: in a section of its own, last, and no favourite any more;
  // and back again.
  await open();
  await menu.getByRole("menuitem", { name: "Mark as low priority" }).click();
  await expandSection(u, "Low priority");
  await expect(u.getByRole("region", { name: "Low priority" }).locator(".room-row")).toContainText(roomName);
  const sections = await u.getByRole("navigation", { name: "Rooms" }).locator("section h2").allInnerTexts();
  expect(sections.at(-1)).toContain("Low priority");
  await open();
  await menu.getByRole("menuitem", { name: "Remove from low priority" }).click();
  await expect(u.getByRole("region", { name: "Conversations" }).locator(".room-row")).toContainText(roomName);
  await expect(u.getByRole("region", { name: "Low priority" })).toHaveCount(0);
  await open();
  await menu.getByRole("menuitem", { name: "Add to favourites" }).click();
  await chooseFilter(u, "Favourites");
  await expect(row(u, roomName)).toBeVisible();
  await open();
  await menu.getByRole("menuitem", { name: "Remove from favourites" }).click();
  await expect(row(u, roomName)).toHaveCount(0);
  await chooseFilter(u, "All conversations");
  await expect(u.getByRole("region", { name: "Conversations" }).locator(".room-row")).toContainText(roomName);

  // The one who made the room may delete what another wrote; that other may not delete hers.
  const line = (page: Page, text: string) => messages(page).getByRole("listitem").filter({ hasText: text });
  await say(v, "a careless word");
  await say(u, "a careful word");
  await expect(line(v, "a careful word")).toBeVisible();
  await line(v, "a careful word").hover();
  await expect(line(v, "a careful word").getByRole("button", { name: "Copy text" })).toBeVisible();
  await expect(line(v, "a careful word").getByRole("button", { name: "Delete" })).toHaveCount(0);
  await line(u, "a careless word").hover();
  await line(u, "a careless word").getByRole("button", { name: "Delete" }).click();
  await line(u, "a careless word").getByRole("button", { name: "Delete", exact: true }).last().click();
  await expect(messages(v).getByText("a careless word")).toHaveCount(0);

  // "@room" is meant for everyone: it stands out at the other.
  await say(u, "@room the kiln opens at nine");
  await expect(line(v, "the kiln opens at nine")).toHaveClass(/highlighted/);

  // What its writer hid is not read until it is clicked.
  await say(u, 'the ending: <span data-mx-spoiler>the pot survives</span>');
  const hidden = line(v, "the ending").locator("[data-mx-spoiler]");
  await expect(hidden).toBeVisible();
  await expect(hidden).not.toHaveClass(/shown/);
  expect(await hidden.evaluate((el) => getComputedStyle(el).color)).toBe("rgba(0, 0, 0, 0)");
  await hidden.click();
  await expect(hidden).toHaveClass(/shown/);

  // More to do with a message, from "More", the message's menu: a link to it, for others to open.
  await allowClipboard(u);
  const more = async (page: Page, text: string, what: string) => {
    await line(page, text).locator(".text").first().hover();
    await line(page, text).getByRole("button", { name: "More", exact: true }).click();
    await page.getByRole("menu", { name: "Message actions" }).getByRole("menuitem", { name: what, exact: true }).click();
  };
  await more(u, "a careful word", "Copy link to message");
  await expect(toast(u)).toHaveText("Link copied.");
  expect(await u.evaluate(() => navigator.clipboard.readText())).toMatch(/^https:\/\/matrix\.to\/#\/!.+\/\$/);

  // Sent on to another conversation, it is a message of one's own there.
  await composer(u).fill(`/msg ${vic.userId} first this`);
  await composer(u).press("Enter");
  await expect(u.locator(".room > header").getByRole("heading", { name: vic.name })).toBeVisible();
  await row(u, roomName).click();
  await more(u, "a careful word", "Forward");
  await forwardTo(u, vic.name);
  await expect(toast(u)).toContainText("Forwarded to");
  await row(u, vic.name).click();
  await expect(messages(u).getByText("a careful word")).toBeVisible();
  await row(u, roomName).click();

  // Reported to those who run the server, with a reason; only another's message can be.
  await line(u, "a careful word").locator(".text").first().hover();
  await line(u, "a careful word").getByRole("button", { name: "More", exact: true }).click();
  await expect(u.getByRole("menu", { name: "Message actions" }).getByRole("menuitem", { name: "Copy link to message" })).toBeVisible();
  await expect(u.getByRole("menu", { name: "Message actions" }).getByRole("menuitem", { name: "Report", exact: true })).toHaveCount(0);
  await u.keyboard.press("Escape");
  await expect(u.getByRole("menu", { name: "Message actions" })).toHaveCount(0);
  // (Asked in a dialog, in Android's words.)
  await more(v, "a careful word", "Report");
  const reporting = v.getByRole("alertdialog", { name: "Report this message?" });
  await expect(reporting.getByText("Nobody in the conversation is told.", { exact: false })).toBeVisible();
  await reporting.getByLabel("Reason (optional)").fill("too careful");
  await reporting.getByRole("button", { name: "Report", exact: true }).click();
  await expect(reporting).toHaveCount(0);
  await expect(toast(v)).toHaveText("Reported.");

  // Ignored, someone's messages are no longer shown; and shown again when that is undone.
  await line(v, "a careful word").getByRole("button", { name: uma.name }).first().click();
  const about = v.getByRole("complementary", { name: `About ${uma.name}` });
  await about.getByRole("button", { name: "Ignore", exact: true }).click();
  await expect(about.getByRole("button", { name: "Stop ignoring" })).toBeVisible();
  await expect(messages(v).getByText("a careful word")).toHaveCount(0);
  // Also once the timeline is filled again: the SDK empties it when the list changes and
  // asks the server anew, which need not leave their messages out (asaroton, 2026-11-16).
  // Vic's own deleted message back means it was filled.
  await expect(messages(v).getByText("Message deleted")).toBeVisible({ timeout: 15_000 });
  await expect(messages(v).getByText("a careful word")).toHaveCount(0);
  await expect(about.getByRole("button", { name: "Stop ignoring" })).toBeVisible();
  await about.getByRole("button", { name: "Stop ignoring" }).click();
  await expect(about.getByRole("button", { name: "Ignore", exact: true })).toBeVisible();
  // And from the same place, the trout: said in the room, of the one looked at, by name.
  await about.getByRole("button", { name: "Slap" }).click();
  await expect(messages(u).getByText(/slaps .* around a bit with a large trout/)).toBeVisible();
  await expect(messages(u).getByText(new RegExp(`slaps .*${uma.name}.* around a bit`))).toBeVisible();
});

// How much to hear of a room is chosen in its info as well as from its menu in the list, as
// iOS has it in its info: three rows under "Notifications", the one that holds chosen. The
// server keeps what is chosen in either, and the other shows the same: the menu as it opens,
// the info open beside the list at once. Both follow a choice made on another device while
// they are open.
test("how much to hear of a room is chosen in its info, and its menu in the list says the same", async ({ browser }) => {
  const run = runId();
  const ida = await register(`ida${run}`);
  const token = await apiToken(ida);
  const roomName = `Bell ${run}`;
  const roomId = await createPlainRoom(token, roomName);
  /** What the server keeps for the room: its own rules, as the SDK writes them (mute an override, the others a room rule). */
  const kept = async () => {
    const response = await fetch(`${LAB}/_matrix/client/v3/pushrules/`, { headers: { authorization: `Bearer ${token}` } });
    const { global } = (await response.json()) as { global: Record<string, { rule_id: string; actions: unknown[] }[] | undefined> };
    if (global.override?.some((rule) => rule.rule_id === roomId)) return "mute";
    const own = global.room?.find((rule) => rule.rule_id === roomId);
    return !own || own.actions.includes("notify") ? "all" : "mentions";
  };
  const i = await openPage(browser);
  await signIn(i, ida);
  await row(i, roomName).click();
  await expect(composer(i)).toBeEnabled();

  const info = await roomInfo(i);
  await expect(info.getByRole("heading", { name: "Notifications" })).toBeVisible();
  const hearing = info.getByRole("radiogroup", { name: "Notifications" });
  const choice = (name: string) => hearing.getByRole("radio", { name, exact: true });
  await expect(hearing.getByRole("radio")).toHaveCount(3);
  await expect(choice("All messages")).toHaveAttribute("aria-checked", "true");
  await choice("Mentions only").click();
  await expect(choice("Mentions only")).toHaveAttribute("aria-checked", "true");
  await expect(hearing.getByRole("radio", { checked: true })).toHaveCount(1);
  await expect.poll(kept).toBe("mentions");

  // The menu of its row in the list says the same.
  const menu = i.getByRole("menu", { name: roomName });
  const openMenu = async () => {
    await row(i, roomName).hover();
    await i.getByRole("button", { name: `More about ${roomName}` }).click();
    await expect(menu.getByRole("menuitem").first()).toBeVisible();
  };
  await openMenu();
  await expect(menu.getByRole("menuitemradio", { name: "Mentions only" })).toHaveAttribute("aria-checked", "true");
  // Chosen there, the info beside it follows.
  await menu.getByRole("menuitemradio", { name: "Mute" }).click();
  await expect(menu).toHaveCount(0);
  await expect(choice("Mute")).toHaveAttribute("aria-checked", "true");
  await expect(hearing.getByRole("radio", { checked: true })).toHaveCount(1);
  await expect.poll(kept).toBe("mute");

  // And back to all of it, in the info: the server and the menu have that too.
  await choice("All messages").click();
  await expect(choice("All messages")).toHaveAttribute("aria-checked", "true");
  await expect.poll(kept).toBe("all");
  await openMenu();
  await expect(menu.getByRole("menuitemradio", { name: "All messages" })).toHaveAttribute("aria-checked", "true");
  await i.keyboard.press("Escape");
  await expect(menu).toHaveCount(0);
  // From the keyboard too: a choice is a row like the others, Enter chooses it.
  await choice("Mentions only").focus();
  await i.keyboard.press("Enter");
  await expect(choice("Mentions only")).toHaveAttribute("aria-checked", "true");
  await expect.poll(kept).toBe("mentions");
  // Opened anew, the info asks the core again: what the server keeps.
  await info.getByRole("button", { name: "Close" }).click();
  await expect(info).toHaveCount(0);
  const again = await roomInfo(i);
  const hearingAgain = again.getByRole("radiogroup", { name: "Notifications" });
  await expect(hearingAgain.getByRole("radio", { name: "Mentions only" })).toHaveAttribute("aria-checked", "true");

  // Muted on another device (as the SDK mutes: a rule of the room's own, before all the
  // others) while the menu is open: the menu shows it, and the info beside it.
  await openMenu();
  await expect(menu.getByRole("menuitemradio", { name: "Mentions only" })).toHaveAttribute("aria-checked", "true");
  const muted = await fetch(`${LAB}/_matrix/client/v3/pushrules/global/override/${encodeURIComponent(roomId)}`, {
    method: "PUT",
    headers: { authorization: `Bearer ${token}`, "content-type": "application/json" },
    body: JSON.stringify({ conditions: [{ kind: "event_match", key: "room_id", pattern: roomId }], actions: [] }),
  });
  expect(muted.ok).toBe(true);
  await expect(menu.getByRole("menuitemradio", { name: "Mute" })).toHaveAttribute("aria-checked", "true");
  await expect(menu.getByRole("menuitemradio", { checked: true })).toHaveCount(1);
  await expect(hearingAgain.getByRole("radio", { name: "Mute" })).toHaveAttribute("aria-checked", "true");
  await i.keyboard.press("Escape");
  await expect(menu).toHaveCount(0);
});

// A room marked as unread with nothing new in it has a dot where its count would stand, in
// the badge's colour and without a number, beside its name in bold (iOS's dot, as Mail has
// it); marked as read again, the dot goes, and so it does when the room is opened and read.
// (The core reads in the main thread, for which the SDK leaves the mark; the core takes it
// away itself.)
test("a room marked as unread has a dot in the list until it is marked as read", async ({ browser }) => {
  const run = runId();
  const jo = await register(`jo${run}`);
  const token = await apiToken(jo);
  const kettle = `Kettle ${run}`;
  const ladle = `Ladle ${run}`;
  await createPlainRoom(token, kettle);
  await createPlainRoom(token, ladle);
  const j = await openPage(browser);
  await signIn(j, jo);
  await openRow(j, ladle);
  await expect(composer(j)).toBeEnabled();
  const dot = row(j, kettle).getByRole("img", { name: "Marked as unread" });
  await expect(row(j, kettle)).toBeVisible();
  await expect(dot).toHaveCount(0);

  await row(j, kettle).click({ button: "right" });
  await j.getByRole("menu", { name: kettle }).getByRole("menuitem", { name: "Mark as unread" }).click();
  await expect(dot).toBeVisible();
  await expect(row(j, kettle).locator(".list-row-headline")).toHaveCSS("font-weight", "600");
  // No number: nothing new in it to count.
  await expect(row(j, kettle).locator(".badge")).toHaveCount(1);
  await expect(dot).toHaveText("");
  // Round, 10 px, in the badge's colour (the primary), at the row's end.
  const primary = await j.evaluate(() => {
    const probe = document.createElement("span");
    probe.style.backgroundColor = "var(--md-sys-color-primary)";
    document.body.append(probe);
    const colour = getComputedStyle(probe).backgroundColor;
    probe.remove();
    return colour;
  });
  expect(await dot.evaluate((el) => getComputedStyle(el).backgroundColor)).toBe(primary);
  const [seen, whole] = await Promise.all([dot.boundingBox(), row(j, kettle).boundingBox()]);
  expect(Math.abs(seen!.width - 10)).toBeLessThan(1.01);
  expect(Math.abs(seen!.height - 10)).toBeLessThan(1.01);
  expect(seen!.x + seen!.width).toBeGreaterThan(whole!.x + whole!.width - 24);
  // The room that is open has none.
  await expect(row(j, ladle).getByRole("img", { name: "Marked as unread" })).toHaveCount(0);

  // Marked as read: no dot, its name in weight 400 again.
  await row(j, kettle).click({ button: "right" });
  await j.getByRole("menu", { name: kettle }).getByRole("menuitem", { name: "Mark as read" }).click();
  await expect(dot).toHaveCount(0);
  await expect(row(j, kettle).locator(".badge")).toHaveCount(0);
  await expect(row(j, kettle).locator(".list-row-headline")).toHaveCSS("font-weight", "400");

  // Marked as unread again, then opened: being read takes the mark away too, and it stays
  // away when another room is opened.
  await row(j, kettle).click({ button: "right" });
  await j.getByRole("menu", { name: kettle }).getByRole("menuitem", { name: "Mark as unread" }).click();
  await expect(dot).toBeVisible();
  await openRow(j, kettle);
  await expect(composer(j)).toBeEnabled();
  await openRow(j, ladle);
  await expect(composer(j)).toBeEnabled();
  await expect(dot).toHaveCount(0);
  await expect(row(j, kettle).locator(".list-row-headline")).toHaveCSS("font-weight", "400");
});

// Rooms that are there to be joined: found among those the server lists, or by address.
// The room's info, beside the conversation as in Element: the files
// sent into the room, a link to it; and leaving a room from its row in the list.
test("a room's info lists its files and gives its link; a room is left from the list", async ({ browser }) => {
  // Thirty messages into an encrypted room, each written and sent: 18 seconds with the
  // machine to itself, over a minute on a busy one (1.1 minutes with nothing else of the
  // web's running, 2026-11-28), and two minutes beside the test of 720p videos, which makes
  // and re-encodes video in the browser.
  test.setTimeout(180_000);
  const run = runId();
  const wim = await register(`wim${run}`);
  const xia = await register(`xia${run}`);
  const w = await openPage(browser);
  const x = await openPage(browser);
  await signIn(w, wim);
  await signIn(x, xia);
  const roomName = `Glaze notes ${run}`;
  await startNew(w, "New room");
  await w.getByLabel("Room name").fill(roomName);
  await w.getByLabel("Invite someone (optional)").fill(xia.userId);
  await w.getByRole("button", { name: xia.userId }).click();
  await w.getByRole("button", { name: "Create room" }).click();
  await expect(w.getByRole("heading", { name: roomName })).toBeVisible();
  await expandSection(x, "Invites");
  await row(x, roomName).click();
  await x.getByRole("button", { name: "Accept" }).click();
  await expect(composer(x)).toBeEnabled();

  // The header has the way to the info, and no longer its own ways to invite and to leave.
  const header = w.locator(".room > header");
  await expect(header.getByRole("button", { name: "Invite", exact: true })).toHaveCount(0);
  await expect(header.getByRole("button", { name: "Leave", exact: true })).toHaveCount(0);

  // Nothing sent yet: nothing among the files.
  let files = await roomInfo(w, "Files");
  await expect(files.getByText("Nothing has been shared here yet.")).toBeVisible();
  await files.getByRole("button", { name: "Close" }).click();

  // A picture, some words, and a sound, in this encrypted room: the files are the picture
  // and the sound, latest first, each with who sent it.
  await x.locator('.composer input[type="file"]').setInputFiles(PICTURE);
  await x.getByRole("button", { name: "Send", exact: true }).click();
  await say(x, "the celadon crazed again");
  await x.locator('.composer input[type="file"]').setInputFiles(TONE);
  await x.getByRole("button", { name: "Send", exact: true }).click();
  await expect(messages(w).getByRole("button", { name: "Play sound: tone.ogg" })).toBeVisible();
  for (let n = 1; n <= 30; n += 1) await say(w, `a firing note ${n}`);
  await expect(messages(w).getByText("a firing note 30")).toBeVisible();
  files = await roomInfo(w, "Files");
  const listed = files.getByRole("list", { name: "Files" }).getByRole("listitem");
  await expect(listed).toHaveCount(2);
  await expect(listed.nth(0)).toContainText("tone.ogg");
  await expect(listed.nth(0)).toContainText(xia.name);
  await expect(listed.nth(1)).toContainText("picture.png");
  await expect(listed.nth(1).locator("img")).toBeVisible();
  // The picture is shown by itself; the way back leads to the room.
  await listed.nth(1).getByRole("button", { name: /^picture\.png/ }).click();
  const viewer = w.getByRole("dialog", { name: "picture.png" });
  await expect(viewer.getByRole("img", { name: "picture.png" })).toBeVisible();
  await expect(viewer.getByRole("button", { name: `Back to ${roomName}` })).toBeVisible();
  await w.keyboard.press("Escape");
  await expect(viewer).toHaveCount(0);
  // And its message is gone to in the conversation, scrolled far up by now.
  const pictureMessage = messages(w).locator("li.message").filter({ has: w.getByRole("button", { name: /Show picture/ }) });
  await messages(w).getByText("a firing note 30").scrollIntoViewIfNeeded();
  await expect(pictureMessage).not.toBeInViewport();
  await listed.nth(1).getByRole("button", { name: "Show in conversation" }).click();
  await expect(pictureMessage).toBeInViewport();
  await expect(pictureMessage).toHaveClass(/found/);

  // A link to the room, to give to others.
  await allowClipboard(w);
  await files.getByRole("button", { name: "Back to the room info" }).click();
  const info = w.getByRole("complementary", { name: "Room info" });
  await info.getByRole("button", { name: "Copy link" }).click();
  await expect(toast(w)).toHaveText("Link copied.");
  expect(await w.evaluate(() => navigator.clipboard.readText())).toMatch(/^https:\/\/matrix\.to\/#\/!.+\?via=/);

  // What lies ready to be sent there is kept in the browser (drafts.ts), until the room is left.
  await x.locator('.composer input[type="file"]').setInputFiles(WALL);
  await expect(x.getByRole("list", { name: "Files to send" }).getByRole("listitem")).toHaveCount(1);
  await expect.poll(() => laidReadyKept(x)).toEqual({ lists: [1], files: ["wall.png"] });

  // Leaving from the list: the dots on the room's row ask once more, and a "no" leaves all
  // as it was; a "yes" takes the room from the list and closes it.
  const menu = x.getByRole("menu", { name: roomName });
  await row(x, roomName).hover();
  await x.getByRole("button", { name: `More about ${roomName}` }).click();
  // (In a dialog, as on Android.)
  const asked = x.getByRole("alertdialog", { name: `Leave ${roomName}?` });
  await menu.getByRole("menuitem", { name: "Leave room" }).click();
  await expect(menu).toHaveCount(0);
  await expect(asked.getByText("You will stop receiving its messages.")).toBeVisible();
  await asked.getByRole("button", { name: "Cancel" }).click();
  await expect(asked).toHaveCount(0);
  await expect(row(x, roomName)).toBeVisible();
  await row(x, roomName).hover();
  await x.getByRole("button", { name: `More about ${roomName}` }).click();
  await menu.getByRole("menuitem", { name: "Leave room" }).click();
  await asked.getByRole("button", { name: "Leave", exact: true }).click();
  await expect(asked).toHaveCount(0);
  await expect(row(x, roomName)).toHaveCount(0);
  await expect(x.getByRole("heading", { name: roomName })).toHaveCount(0);
  await expect(messages(w).getByText(`${xia.name} left`)).toBeVisible();
  await expect.poll(() => laidReadyKept(x)).toEqual({ lists: [], files: [] });

  // Among the rooms left, at the list's end; forgotten, gone from there too.
  await x.getByRole("button", { name: "Rooms you left (1)" }).click();
  const leftList = x.getByRole("dialog", { name: "Rooms you left" });
  await expect(leftList.getByRole("list", { name: "Rooms you left" })).toContainText(roomName);
  await leftList.getByRole("button", { name: `Forget: ${roomName}` }).click();
  await expect(leftList.getByText("No rooms left.")).toBeVisible();
  await leftList.getByRole("button", { name: "Close" }).click();
  await expect(x.getByRole("button", { name: /^Rooms you left/ })).toHaveCount(0);
});

test("joining a public room: found in the server's list, or by its address", async ({ browser }) => {
  const run = runId();
  const wim = await register(`wim${run}`);
  const xan = await register(`xan${run}`);
  const token = await apiToken(wim);
  await createPublicRoom(token, `Glaze swap ${run}`, `glaze-swap-${run}`, "Buckets of leftover glaze");
  await createPublicRoom(token, `Kiln share ${run}`, `kiln-share-${run}`, "Who fires when");
  const server = wim.userId.split(":").slice(1).join(":");
  const x = await openPage(browser);
  await signIn(x, xan);

  const listed = x.getByRole("list", { name: "Public rooms" }).getByRole("listitem");
  const hasList = await listsPublicRoom(token, `Glaze swap ${run}`);
  if (hasList) {
    // Found by a word of its name, with what it is about, and joined from the list.
    await startNew(x, "Join a room");
    await x.getByLabel("Room name or address").fill(`Glaze swap ${run}`);
    await expect(listed).toHaveCount(1);
    await expect(listed).toContainText("Buckets of leftover glaze");
    await expect(listed).toContainText(`#glaze-swap-${run}:${server}`);
    await listed.getByRole("button", { name: `Join: Glaze swap ${run}` }).click();
    await expect(x.locator(".room > header").getByRole("heading", { name: `Glaze swap ${run}` })).toBeVisible();
    await expect(composer(x)).toBeEnabled();
  } else {
    // No list on this server: the room is joined by its address, like the next one.
    await startNew(x, "Join a room");
    await x.getByLabel("Room name or address").fill(`#glaze-swap-${run}:${server}`);
    await x.getByRole("button", { name: `Join #glaze-swap-${run}:${server}` }).click();
    await expect(x.locator(".room > header").getByRole("heading", { name: `Glaze swap ${run}` })).toBeVisible();
  }

  // By its address, which need not be in any list: what the room is shows first.
  await startNew(x, "Join a room");
  await x.getByLabel("Room name or address").fill(`#kiln-share-${run}:${server}`);
  const preview = x.getByRole("group", { name: `Kiln share ${run}` });
  await expect(preview).toContainText("Who fires when");
  await expect(preview).toContainText("1 person · Anyone can join.");
  await x.getByRole("button", { name: `Join #kiln-share-${run}:${server}` }).click();
  await expect(x.locator(".room > header").getByRole("heading", { name: `Kiln share ${run}` })).toBeVisible();

  // One that is joined already is opened, not joined again.
  if (!hasList) return;
  await startNew(x, "Join a room");
  await x.getByLabel("Room name or address").fill(`Glaze swap ${run}`);
  await listed.getByRole("button", { name: `Open: Glaze swap ${run}` }).click();
  await expect(x.locator(".room > header").getByRole("heading", { name: `Glaze swap ${run}` })).toBeVisible();
});

// A public room is offered an address made from its name, as Element X offers one: it
// follows the name until it is written over, the server's part said after it. One that
// another room has is said at the field, and the dialog stays.
test("a new public room is offered an address from its name, which can be changed", async ({ browser }) => {
  const run = runId();
  const ruth = await register(`ruth${run}`);
  const server = ruth.userId.split(":").slice(1).join(":");
  // An address another room has already.
  await createPublicRoom(await apiToken(ruth), `Taken ${run}`, `kiln-${run}`, "First");
  const r = await openPage(browser);
  await signIn(r, ruth);
  await startNew(r, "New room");
  const dialog = r.getByRole("dialog", { name: "New room" });
  const address = dialog.getByLabel("Address", { exact: true });
  await dialog.getByLabel("Room name", { exact: true }).fill(`Raku Firing ${run}`);
  // A private room has none to propose.
  await expect(address).toHaveCount(0);
  await dialog.getByRole("checkbox", { name: "Public room" }).check();
  await expect(address).toHaveValue(`raku-firing-${run}`);
  // The server's part is said after it, and not typed.
  await expect(dialog.getByText("#", { exact: true })).toBeVisible();
  await expect(dialog.getByText(`:${server}`, { exact: true })).toBeVisible();
  await expect(dialog.getByText("Others can join by this address. It can be left empty.")).toBeVisible();
  // It follows the name.
  await dialog.getByLabel("Room name", { exact: true }).fill(`Kiln ${run}`);
  await expect(address).toHaveValue(`kiln-${run}`);

  // Taken: said at the field, which is marked; what was filled in stays.
  await dialog.getByRole("button", { name: "Create room" }).click();
  await expect(dialog.getByText("Another room has this address. Choose another.")).toBeVisible();
  await expect(address).toHaveAttribute("aria-invalid", "true");
  await expect(dialog.getByLabel("Room name", { exact: true })).toHaveValue(`Kiln ${run}`);
  await expect(dialog.getByRole("checkbox", { name: "Public room" })).toBeChecked();

  // Written over, it is made an address as it is typed, and the name no longer leads it.
  await address.fill(`Kiln Room ${run}!`);
  await expect(address).toHaveValue(`kiln-room-${run}`);
  await expect(dialog.getByText("Another room has this address. Choose another.")).toHaveCount(0);
  await dialog.getByLabel("Room name", { exact: true }).fill(`Kiln room ${run}`);
  await expect(address).toHaveValue(`kiln-room-${run}`);
  await dialog.getByRole("button", { name: "Create room" }).click();
  await expect(r.locator(".room > header").getByRole("heading", { name: `Kiln room ${run}` })).toBeVisible();

  // Its settings: anyone may join, by that address.
  const settings = await roomInfo(r, "Settings");
  await expect(settings.getByLabel("Room address")).toHaveValue(`#kiln-room-${run}:${server}`);
  await expect(
    settings.getByRole("group", { name: "Who may join" }).getByRole("radio", { name: "Anyone who has the address or finds the room" }),
  ).toBeChecked();
});

// A space is a group of rooms: chosen above the list, it narrows the list down to its
// rooms and offers those the user is not in yet.
test("a space narrows the list down to its rooms, and offers the others to join", async ({ browser }) => {
  const run = runId();
  const yke = await register(`yke${run}`);
  const zoe = await register(`zoe${run}`);
  const token = await apiToken(yke);
  const wheel = await createPublicRoom(token, `Wheel room ${run}`, `wheel-room-${run}`, "Throwing");
  const glaze = await createPublicRoom(token, `Glaze room ${run}`, `glaze-room-${run}`, "Dipping");
  const server = yke.userId.split(":").slice(1).join(":");
  await createSpace(token, `Studio ${run}`, `studio-${run}`, [wheel, glaze], server);
  await createPublicRoom(token, `Elsewhere ${run}`, `elsewhere-${run}`, "Not of the studio");
  const z = await openPage(browser);
  await signIn(z, zoe);
  const join = async (alias: string) => {
    await startNew(z, "Join a room");
    await z.getByLabel("Room name or address").fill(`#${alias}:${server}`);
    await z.getByRole("button", { name: `Join #${alias}:${server}` }).click();
  };
  await join(`elsewhere-${run}`);
  await expect(z.locator(".room > header").getByRole("heading", { name: `Elsewhere ${run}` })).toBeVisible();
  await join(`wheel-room-${run}`);
  await expect(z.locator(".room > header").getByRole("heading", { name: `Wheel room ${run}` })).toBeVisible();

  // No space joined: nothing to choose from. Joined, the space is offered above the
  // list, and is not a row of the list itself.
  const spaces = z.getByRole("group", { name: "Spaces" });
  await expect(spaces).toHaveCount(0);
  await join(`studio-${run}`);
  await expect(spaces.getByRole("button", { name: `Studio ${run}` })).toBeVisible();
  await expect(row(z, `Studio ${run}`)).toHaveCount(0);
  await expect(row(z, `Elsewhere ${run}`)).toBeVisible();

  // Chosen, it leaves its own rooms in the list, and offers the one not joined yet. While the
  // server is asked for this hierarchy, a loading bar appears and rooms from outside the
  // chosen scope are no longer offered.
  let answer = () => {};
  const answered = new Promise<void>((done) => (answer = done));
  let asked = false;
  await z.context().route(/\/hierarchy/, async (route) => {
    asked = true;
    await Promise.race([answered, new Promise((done) => setTimeout(done, 30_000))]);
    await route.continue();
  });
  await spaces.getByRole("button", { name: `Studio ${run}` }).click();
  await expect.poll(() => asked).toBe(true);
  if (process.env.SHOTS) {
    // (A second after the choice: `SHOTS_TAG` before or after a change.)
    await z.waitForTimeout(1000);
    await z.screenshot({ path: `../.lab/design/shots/web/space-narrow-${process.env.SHOTS_TAG ?? "after"}.png` });
  }
  const waiting = z.getByRole("progressbar", { name: "Loading your conversations…" });
  await expect(waiting).toBeVisible();
  await expect(row(z, `Elsewhere ${run}`)).toHaveCount(0);
  await expect(row(z, `Wheel room ${run}`)).toHaveCount(0);
  await expect(z.locator(".loading-rows")).toHaveCount(0);
  // The answer: the list narrows to the space's rooms, and the bar goes.
  answer();
  await expect(row(z, `Wheel room ${run}`)).toBeVisible();
  await expect(row(z, `Elsewhere ${run}`)).toHaveCount(0);
  await expect(waiting).toHaveCount(0);
  await z.context().unroute(/\/hierarchy/);
  const offered = z.getByRole("list", { name: "Rooms of this space to join" }).getByRole("listitem");
  await expect(offered).toHaveCount(1);
  await expect(offered).toContainText(`Glaze room ${run}`);
  await offered.getByRole("button", { name: `Join: Glaze room ${run}` }).click();
  await expect(z.locator(".room > header").getByRole("heading", { name: `Glaze room ${run}` })).toBeVisible();
  await expect(row(z, `Glaze room ${run}`)).toBeVisible();
  await expect(offered).toHaveCount(0);

  // "All" brings the whole list back.
  await spaces.getByRole("button", { name: "All spaces", exact: true }).click();
  await expect(row(z, `Elsewhere ${run}`)).toBeVisible();

  // The space's rooms that cannot be had: what went wrong, said where its rooms would be,
  // with "Try again"; not the whole list as if it were the space's, nor "none of its rooms".
  await z.context().route(/\/hierarchy/, (route) =>
    route.fulfill({ status: 403, headers: { "access-control-allow-origin": "*" }, json: { errcode: "M_FORBIDDEN", error: "Not now." } }),
  );
  await spaces.getByRole("button", { name: `Studio ${run}` }).click();
  const nav = z.getByRole("navigation", { name: "Rooms" });
  const failed = nav.locator(".error-text").filter({ hasText: "Not now." });
  await expect(failed).toBeVisible();
  await expect(row(z, `Elsewhere ${run}`)).toHaveCount(0);
  await expect(row(z, `Wheel room ${run}`)).toHaveCount(0);
  await expect(nav.getByText("You are in none of this space's rooms yet.")).toHaveCount(0);
  await expect(waiting).toHaveCount(0);
  // Asked again, with the bar back at once: the space's rooms.
  await z.context().unroute(/\/hierarchy/);
  await nav.getByRole("button", { name: "Try again" }).click();
  await expect(failed).toHaveCount(0);
  await expect(row(z, `Wheel room ${run}`)).toBeVisible();
  await expect(row(z, `Glaze room ${run}`)).toBeVisible();
  await expect(row(z, `Elsewhere ${run}`)).toHaveCount(0);
  await expect(waiting).toHaveCount(0);
});

// The list's "+" starts all there is to start, as in Element X: a
// space among them, and a room in it, which the space's members may join uninvited.
test("the list's + makes a space, and a room in it that the space's members may join", async ({ browser }) => {
  const run = runId();
  const abe = await register(`abe${run}`);
  const bea = await register(`bea${run}`);
  const a = await openPage(browser);
  await signIn(a, abe);
  // A large button in the corner of the list, with a menu of what it starts.
  const plus = a.getByRole("button", { name: "New chat, room or space" });
  await plus.click();
  const menu = a.getByRole("menu", { name: "New chat, room or space" });
  await expect(menu.getByRole("menuitem")).toHaveText(["Chat with someone", "New room", "New space", "Join a room"]);
  await a.keyboard.press("Escape");
  await expect(menu).toHaveCount(0);

  // A space, with Bea invited: chosen above the list once it is made, and empty.
  await startNew(a, "New space");
  const dialog = a.getByRole("dialog", { name: "New space" });
  await dialog.getByLabel("Space name").fill(`Pottery club ${run}`);
  await dialog.getByLabel("Invite someone (optional)").fill(bea.userId);
  await dialog.getByRole("button", { name: bea.userId }).click();
  await dialog.getByRole("button", { name: "Create space" }).click();
  await expect(dialog).toHaveCount(0);
  const spaces = a.getByRole("group", { name: "Spaces" });
  await expect(spaces.getByRole("button", { name: `Pottery club ${run}` })).toHaveAttribute("aria-pressed", "true");
  await expect(a.getByText("You are in none of this space's rooms yet.")).toBeVisible();

  // A room made now goes into the chosen space unless that is changed.
  await startNew(a, "New room");
  const making = a.getByRole("dialog", { name: "New room" });
  await expect(making.getByLabel("In space").locator("option:checked")).toHaveText(`Pottery club ${run}`);
  await expect(making.getByText("Members of the space can join it without being invited.")).toBeVisible();
  await making.getByLabel("Room name").fill(`Wheel ${run}`);
  await making.getByRole("button", { name: "Create room" }).click();
  await expect(a.locator(".room > header").getByRole("heading", { name: `Wheel ${run}` })).toBeVisible();
  await expect(row(a, `Wheel ${run}`)).toBeVisible();

  // Bea takes the invitation to the space, and finds the room in it, which she joins
  // without having been invited to it.
  const b = await openPage(browser);
  await signIn(b, bea);
  await expandSection(b, "Invites");
  await b.getByRole("region", { name: "Invites" }).getByRole("button", { name: new RegExp(`Pottery club ${run}`) }).click();
  await b.getByRole("button", { name: "Accept" }).click();
  const hers = b.getByRole("group", { name: "Spaces" });
  await hers.getByRole("button", { name: `Pottery club ${run}` }).click();
  const offered = b.getByRole("list", { name: "Rooms of this space to join" }).getByRole("listitem");
  await expect(offered).toContainText(`Wheel ${run}`);
  await offered.getByRole("button", { name: `Join: Wheel ${run}` }).click();
  await expect(b.locator(".room > header").getByRole("heading", { name: `Wheel ${run}` })).toBeVisible();
  await expect(composer(b)).toBeEnabled();
});

// A room taken out of a space, as other clients and bridges do it: its link to the space
// sent again without content, which the SDK cannot read (matrix-org/matrix-rust-sdk#7532).
// That leaves nothing in the conversation, as the link itself does not: no "Unsupported
// message", one for every space the room has left.
test("a room taken out of a space shows no unsupported message", async ({ browser }) => {
  const run = runId();
  const ann = await register(`ann${run}`);
  const token = await apiToken(ann);
  const server = ann.userId.split(":").slice(1).join(":");
  const room = await createPlainRoom(token, `Wheel ${run}`);
  const space = await createSpace(token, `Studio ${run}`, `studio-${run}`, [room], server);
  const parent = async (content: Record<string, unknown>) => {
    const put = await fetch(`${LAB}/_matrix/client/v3/rooms/${encodeURIComponent(room)}/state/m.space.parent/${encodeURIComponent(space)}`, {
      method: "PUT",
      headers: { authorization: `Bearer ${token}`, "content-type": "application/json" },
      body: JSON.stringify(content),
    });
    expect(put.ok, `m.space.parent: ${put.status}`).toBe(true);
  };
  await sendRaw(token, room, { msgtype: "m.text", body: "in the studio" });
  await parent({ via: [server] });
  await parent({});
  await sendRaw(token, room, { msgtype: "m.text", body: "out of the studio" });

  const a = await openPage(browser);
  await signIn(a, ann);
  await row(a, `Wheel ${run}`).click();
  await expect(messages(a).getByText("out of the studio")).toBeVisible();
  await expect(messages(a).getByText("in the studio", { exact: true })).toBeVisible();
  await expect(messages(a).getByText("Unsupported message")).toHaveCount(0);
});

// An effect over the conversation, as Element has them: asked for by an
// emoji in a message, by Element's own kind of message for it, or by a command; played as
// the message arrives, not for what was there before; and not when switched off, or where
// the browser asks for less motion.
test("a message plays its effect over the conversation as it arrives", async ({ browser }) => {
  test.setTimeout(120_000);
  const run = runId();
  const ann = await register(`ann${run}`);
  const ben = await register(`ben${run}`);
  const token = await apiToken(ann);
  const server = ann.userId.split(":").slice(1).join(":");
  const roomId = await createPublicRoom(token, `Party ${run}`, `party-${run}`, "Celebrations");
  await sendRaw(token, roomId, { msgtype: "m.text", body: "an old 🎉 from before" });
  const b = await openPage(browser);
  // (The tests' pages ask for less motion, which has no effects: this one does not.)
  await b.emulateMedia({ reducedMotion: "no-preference" });
  await signIn(b, ben);
  await startNew(b, "Join a room");
  await b.getByLabel("Room name or address").fill(`#party-${run}:${server}`);
  await b.getByRole("button", { name: `Join #party-${run}:${server}` }).click();
  await expect(composer(b)).toBeEnabled();
  const effect = b.locator("canvas.effect");
  // What was there before plays nothing.
  await expect(messages(b).getByText("an old 🎉 from before")).toBeVisible();
  await b.waitForTimeout(1000);
  await expect(effect).toHaveCount(0);

  // Ann's 🎉 as it arrives: confetti, over the messages, gone again after a few seconds.
  await sendRaw(token, roomId, { msgtype: "m.text", body: "well done 🎉" });
  await expect(effect).toHaveAttribute("data-effect", "confetti");
  const over = (await effect.boundingBox())!;
  const pane = (await b.locator(".messages").boundingBox())!;
  expect([over.x, over.y, over.width, over.height]).toEqual([pane.x, pane.y, pane.width, pane.height]);
  await expect(effect).toHaveCount(0, { timeout: 10_000 });
  // Element's own kind of message for an effect: shown as its words, and played.
  await sendRaw(token, roomId, { msgtype: "nic.custom.fireworks", body: "happy new year" });
  await expect(messages(b).getByText("happy new year")).toBeVisible();
  await expect(effect).toHaveAttribute("data-effect", "fireworks");
  // A command of one's own: its emoji after the words, and the effect here too.
  await say(b, "/balloons Happy birthday!");
  await expect(messages(b).getByText("Happy birthday! 🎈")).toBeVisible();
  await expect(effect).toHaveAttribute("data-effect", "balloons");
  await expect(effect).toHaveCount(0, { timeout: 12_000 });

  // Switched off in the settings: nothing plays.
  const playing = async (on: boolean) => {
    await b.getByTitle("Account", { exact: true }).click();
    await b.getByRole("tab", { name: "Settings" }).click();
    await b.getByRole("switch", { name: "Effects" }).setChecked(on);
    await b.getByRole("button", { name: "Close" }).click();
  };
  await playing(false);
  await sendRaw(token, roomId, { msgtype: "m.text", body: "more 🫧" });
  await expect(messages(b).getByText("more 🫧")).toBeVisible();
  await b.waitForTimeout(800);
  await expect(effect).toHaveCount(0);
  // On again, where the browser asks for less motion: nothing either; and then as asked.
  await playing(true);
  await b.emulateMedia({ reducedMotion: "reduce" });
  await sendRaw(token, roomId, { msgtype: "m.text", body: "snow at last ❄️" });
  await expect(messages(b).getByText("snow at last ❄️")).toBeVisible();
  await b.waitForTimeout(800);
  await expect(effect).toHaveCount(0);
  await b.emulateMedia({ reducedMotion: "no-preference" });
  await sendRaw(token, roomId, { msgtype: "m.text", body: "for you 💝" });
  await expect(effect).toHaveAttribute("data-effect", "hearts");
});

// Stickers: a room's pack is filled by who may change the room, and what is in it is sent
// with a click.
test("a room's stickers are added, sent, taken along and taken out", async ({ browser }) => {
  const run = runId();
  const abel = await register(`abel${run}`);
  const a = await openPage(browser);
  await signIn(a, abel);
  const roomName = `Sticker club ${run}`;
  await startNew(a, "New room");
  await a.getByLabel("Room name").fill(roomName);
  await a.getByRole("button", { name: "Create room" }).click();
  await expect(a.getByRole("heading", { name: roomName })).toBeVisible();

  // No sticker yet, and a place to add one, for who made the room: the room's pack,
  // under the pack of one's own.
  await openStickers(a);
  const picker = a.getByRole("dialog", { name: "Stickers" });
  const ofRoom = picker.getByRole("group", { name: roomName });
  await expect(picker.getByRole("group").first()).toHaveAccessibleName("My stickers");
  await expect(ofRoom.getByRole("button", { name: "Add", exact: true })).toBeVisible();
  // (A plus drawn over the word: a character before it before.)
  await expect(ofRoom.getByRole("button", { name: "Add", exact: true }).locator("svg.icon")).toHaveCount(1);
  await expect(picker.getByRole("button", { name: /Send sticker/ })).toHaveCount(0);
  // A build without a key for Giphy offers no GIFs: emoji and stickers only.
  await expect(picker.getByRole("tablist", { name: "Emoji, GIFs and stickers" }).getByRole("tab")).toHaveCount(2);
  const chooser = a.waitForEvent("filechooser");
  await ofRoom.getByRole("button", { name: "Add", exact: true }).click();
  await (await chooser).setFiles(PICTURE);
  const sticker = ofRoom.getByRole("button", { name: "Send sticker: picture" });
  await expect(sticker).toBeVisible();
  await expect(sticker.locator("img")).toBeVisible();

  // With the user in every room, and kept to this one again.
  const everywhere = ofRoom.getByRole("button", { name: /every room/ });
  await expect(everywhere).toHaveAttribute("aria-pressed", "false");
  await expect(everywhere).toHaveText("Use in every room");
  await everywhere.click();
  await expect(everywhere).toHaveAttribute("aria-pressed", "true");
  // Once it is, a tick drawn before the words (a character after them before).
  await expect(everywhere).toHaveText("In every room");
  await expect(everywhere.locator("svg.icon")).toHaveCount(1);
  await everywhere.click();
  await expect(everywhere).toHaveAttribute("aria-pressed", "false");
  await expect(everywhere.locator("svg.icon")).toHaveCount(0);

  // Chosen, it lies ready above the box like a file, and the picker has gone: it can be
  // taken out again, and nothing is sent until it is sent.
  await sticker.click();
  await expect(picker).toHaveCount(0);
  const ready = a.getByRole("list", { name: "Files to send" });
  await expect(ready.getByRole("listitem")).toHaveCount(1);
  await ready.getByRole("button", { name: "Remove picture" }).click();
  await expect(ready).toHaveCount(0);
  await expect(messages(a).getByRole("button", { name: "Show picture: picture" })).toHaveCount(0);
  // Chosen again and sent without a word, it is a sticker in the conversation. (The
  // picker opens on the tab it was last used on: the stickers.)
  await a.getByRole("button", { name: "Emoji", exact: true }).click();
  await expect(picker.getByRole("tab", { name: "Stickers" })).toHaveAttribute("aria-selected", "true");
  await sticker.click();
  await composer(a).press("Enter");
  await expect(ready).toHaveCount(0);
  await expect(messages(a).getByRole("button", { name: "Show picture: picture" })).toBeVisible();
  // With words it goes as a picture, which can carry them.
  await openStickers(a);
  await sticker.click();
  await composer(a).fill("fresh from the kiln");
  await composer(a).press("Enter");
  await expect(messages(a).getByText("fresh from the kiln")).toBeVisible();
  await expect(messages(a).getByRole("button", { name: /Show picture/ })).toHaveCount(2);

  // Taken out of the pack, it stays where it was sent.
  await openStickers(a);
  await ofRoom.getByRole("button", { name: "Take out of the pack: picture" }).click();
  // (Asked first, as on Android.)
  await a.getByRole("alertdialog", { name: "Take this sticker out of the pack?" }).getByRole("button", { name: "Take out" }).click();
  await expect(picker.getByRole("button", { name: /Send sticker/ })).toHaveCount(0);
  await a.keyboard.press("Escape");
  await expect(picker).toHaveCount(0);
  await expect(messages(a).getByRole("button", { name: "Show picture: picture" })).toBeVisible();
});

// A sticker stands on nothing: through its clear parts the conversation shows, one's own as
// anyone else's. (One's own showed a grey box there, its message's ground, 2026-12-01.) So
// does a picture with clear parts, once it is there.
test("a sticker has no ground behind its clear parts, one's own as another's", async ({ browser }) => {
  const run = runId();
  const abel = await register(`abel${run}`);
  const bea = await register(`bea${run}`);
  const abelToken = await apiToken(abel);
  const beaToken = await apiToken(bea);
  const roomName = `Clear ${run}`;
  const roomId = await createPlainRoom(abelToken, roomName, [bea]);
  await joinRoom(beaToken, roomId);
  const uploaded = await fetch(`${LAB}/_matrix/media/v3/upload?filename=sticker.png`, {
    method: "POST",
    headers: { authorization: `Bearer ${beaToken}`, "content-type": "image/png" },
    body: readFileSync(STICKER),
  });
  const { content_uri } = (await uploaded.json()) as { content_uri: string };
  const info = { mimetype: "image/png", w: 96, h: 96, size: statSync(STICKER).size };
  // Abel's picture with clear parts, from another of his devices, and the same without its
  // size said (by itself as well, as on Android and iOS); then Bea's sticker, as Element
  // sends one.
  await sendRaw(abelToken, roomId, { msgtype: "m.image", body: "clear.png", url: content_uri, info });
  await sendRaw(abelToken, roomId, { msgtype: "m.image", body: "unsized.png", url: content_uri, info: { mimetype: "image/png" } });
  const stuck = await fetch(`${LAB}/_matrix/client/v3/rooms/${encodeURIComponent(roomId)}/send/m.sticker/sticker-${run}`, {
    method: "PUT",
    headers: { authorization: `Bearer ${beaToken}`, "content-type": "application/json" },
    body: JSON.stringify({ body: "a cone", url: content_uri, info }),
  });
  expect(stuck.ok, `sticker: ${stuck.status}`).toBe(true);
  const a = await openPage(browser, undefined, { viewport: { width: 1280, height: 1000 } });
  await signIn(a, abel);
  await row(a, roomName).click();
  await expect(messages(a).getByRole("button", { name: "Show picture: a cone" })).toBeVisible();
  // Abel's own sticker, from the room's pack, as the picker sends one.
  await openStickers(a);
  const picker = a.getByRole("dialog", { name: "Stickers" });
  const ofRoom = picker.getByRole("group", { name: roomName });
  const chooser = a.waitForEvent("filechooser");
  await ofRoom.getByRole("button", { name: "Add", exact: true }).click();
  await (await chooser).setFiles(STICKER);
  await ofRoom.getByRole("button", { name: "Send sticker: sticker" }).click();
  await composer(a).press("Enter");
  // It went as a sticker.
  await expect
    .poll(async () => (await rawEvents(abelToken, roomId)).filter((event) => event.type === "m.sticker").map((event) => event.content.body))
    .toEqual(expect.arrayContaining(["a cone", "sticker"]));

  const pictures: [string, Locator][] = [
    ["one's own picture", messages(a).getByRole("button", { name: "Show picture: clear.png" })],
    ["one's own picture of a size not said", messages(a).getByRole("button", { name: "Show picture: unsized.png" })],
    ["another's sticker", messages(a).getByRole("button", { name: "Show picture: a cone" })],
    ["one's own sticker", messages(a).getByRole("button", { name: "Show picture: sticker" })],
  ];
  for (const [what, picture] of pictures) {
    await expect(picture, `${what}: there`).toHaveClass(/\bshown\b/);
    await expect.poll(() => picture.locator("img").evaluate((img: HTMLImageElement) => img.complete && img.naturalWidth > 0), `${what}: drawn`).toBe(true);
  }
  // The one of a size not said takes its own shape once it is there: square, as the others.
  const unsized = pictures[1]![1];
  await expect
    .poll(async () => {
      const seen = (await unsized.boundingBox())!;
      return Math.abs(seen.width - seen.height) <= 1 && seen.height > 200;
    }, "the picture of a size not said, square and large")
    .toBe(true);
  // (Away from the messages, whose buttons come up under the pointer.)
  await a.mouse.move(1, 1);
  await themedShots(a, "sticker-own");
  /** Light, dark or black, as the settings put them on the page (appearance.ts). */
  const theme = (which: "light" | "dark" | "black") =>
    a.evaluate((which) => {
      const root = document.documentElement;
      root.dataset.theme = which === "black" ? "dark" : which;
      if (which === "black") root.dataset.black = "";
      else delete root.dataset.black;
    }, which);
  for (const which of ["light", "dark", "black"] as const) {
    await theme(which);
    const ground = await messages(a).evaluate((list) => getComputedStyle(list.closest(".messages") ?? list).backgroundColor);
    for (const [what, picture] of pictures) {
      /** The colour on the screen at a share of the picture's width and height. */
      const at = (across: number, down: number) => async () => {
        await picture.scrollIntoViewIfNeeded();
        const seen = (await picture.boundingBox())!;
        return pixelAt(a, seen.x + seen.width * across, seen.y + seen.height * down);
      };
      // Its middle is the sticker; its clear corner the conversation's ground, not a box.
      await expect.poll(at(0.5, 0.5), `${what} (${which}): its middle`).toBe("rgb(230, 120, 20)");
      await expect.poll(at(0.12, 0.12), `${what} (${which}): through its clear part`).toBe(ground);
    }
  }
});

// Several messages forwarded together: chosen one by one, sent on in the order they were said.
test("several messages are chosen and forwarded together", async ({ browser }) => {
  const run = runId();
  const ana = await register(`ana${run}`);
  const a = await openPage(browser);
  await signIn(a, ana);
  for (const name of [`Notes ${run}`, `Kiln ${run}`]) {
    await startNew(a, "New room");
    await a.getByLabel("Room name").fill(name);
    await a.getByRole("button", { name: "Create room" }).click();
    await expect(a.getByRole("heading", { name })).toBeVisible();
  }
  await expect(composer(a)).toBeEnabled();
  for (const words of ["the first glaze", "the second glaze", "the third glaze"]) {
    await say(a, words);
    await expect(messages(a).getByText(words)).toBeVisible();
  }
  const line = (words: string) => messages(a).getByRole("listitem").filter({ has: a.locator(".text", { hasText: words }) });
  // The third first, from "More"; then the first, with a click.
  await line("the third glaze").locator(".text").first().hover();
  await line("the third glaze").getByRole("button", { name: "More", exact: true }).click();
  await a.getByRole("menu", { name: "Message actions" }).getByRole("menuitem", { name: "Select" }).click();
  const bar = a.getByRole("status", { name: "Messages chosen" });
  await expect(bar).toContainText("1 message chosen");
  await expect(composer(a)).toHaveCount(0);
  // Escape stops choosing; then once more.
  await a.keyboard.press("Escape");
  await expect(bar).toHaveCount(0);
  await expect(composer(a)).toBeVisible();
  await line("the third glaze").locator(".text").first().hover();
  await line("the third glaze").getByRole("button", { name: "More", exact: true }).click();
  await a.getByRole("menu", { name: "Message actions" }).getByRole("menuitem", { name: "Select" }).click();
  await expect(bar).toContainText("1 message chosen");
  await line("the first glaze").click();
  await expect(bar).toContainText("2 messages chosen");
  await expect(line("the first glaze").getByRole("checkbox", { name: "Choose this message" })).toHaveAttribute("aria-checked", "true");
  await expect(line("the second glaze").getByRole("checkbox", { name: "Choose this message" })).toHaveAttribute("aria-checked", "false");
  await bar.getByRole("button", { name: "Forward" }).click();
  await forwardTo(a, `Notes ${run}`);
  await expect(a.getByRole("status").filter({ hasText: `2 forwarded to Notes ${run}.` })).toBeVisible();
  await expect(composer(a)).toBeVisible();
  // There, in the order they were said.
  await row(a, `Notes ${run}`).click();
  await expect(messages(a).getByText("the first glaze")).toBeVisible();
  await expect(messages(a).getByText("the third glaze")).toBeVisible();
  const said = await messages(a).locator(".text").allTextContents();
  expect(said.filter((text) => text.includes("glaze"))).toEqual(["the first glaze", "the third glaze"]);
});

// A message forwarded to several conversations at once (as Element X shares to several
// rooms): the conversations sought by name and ticked, how many on the button that sends;
// then how it went in each, as it comes. One where the server refuses it (only moderators
// may write there) says why, and the others have it all the same; "Try again", once it may
// be written there, sends what waits, once. A click on one that has it opens it.
test("a message is forwarded to several conversations at once, and each says how it went", async ({ browser }) => {
  const run = runId();
  const [ana, bo] = await Promise.all([register(`ana${run}`), register(`bo${run}`)]);
  const [anaToken, boToken] = await Promise.all([apiToken(ana), apiToken(bo)]);
  // Ana's kiln, her notes and the shed she shares with Bo (encrypted); Bo's hall, where
  // only moderators may write.
  const kiln = await createPlainRoom(anaToken, `Kiln ${run}`);
  await createPlainRoom(anaToken, `Notes ${run}`);
  const shed = await createEncryptedRoom(anaToken, `Shed ${run}`, [bo]);
  await joinRoom(boToken, shed);
  const hall = await createPlainRoom(boToken, `Hall ${run}`, [ana]);
  await joinRoom(anaToken, hall);
  // (As they are, but for who may write: a room's creator is not among its users from room
  // version 12 on, and is before it.)
  const levels = async (writers: number) => {
    const at = `${LAB}/_matrix/client/v3/rooms/${encodeURIComponent(hall)}/state/m.room.power_levels/`;
    const now = (await (await fetch(at, { headers: { authorization: `Bearer ${boToken}` } })).json()) as Record<string, unknown>;
    await sendState(boToken, hall, "m.room.power_levels", "", { ...now, events_default: writers });
  };
  await levels(50);
  await sayRaw(anaToken, kiln, "the glaze is ready");
  const a = await openPage(browser);
  await signIn(a, ana);
  await row(a, `Kiln ${run}`).click();
  const said = messages(a).getByRole("listitem").filter({ has: a.locator(".text", { hasText: "the glaze is ready" }) });
  await said.locator(".text").first().hover();
  await said.getByRole("button", { name: "More", exact: true }).click();
  await a.getByRole("menu", { name: "Message actions" }).getByRole("menuitem", { name: "Forward", exact: true }).click();

  // The conversations it can go to, sought by name: not the kiln itself.
  const choosing = a.getByRole("dialog", { name: "Forward to" });
  const list = choosing.getByRole("list", { name: "Rooms to forward to" });
  await expect(list.getByRole("checkbox", { name: `Shed ${run}` })).toBeVisible();
  await expect(list.getByRole("checkbox", { name: `Kiln ${run}` })).toHaveCount(0);
  const send = choosing.getByRole("button", { name: /^Forward/ });
  await expect(send).toHaveText("Forward");
  await expect(send).toBeDisabled();
  await choosing.getByRole("searchbox", { name: "Search conversations" }).fill("notes");
  await expect(list.getByRole("checkbox")).toHaveCount(1);
  await list.getByRole("checkbox", { name: `Notes ${run}` }).check();
  await expect(send).toHaveText("Forward to 1 conversation");
  await choosing.getByRole("searchbox", { name: "Search conversations" }).fill("nothing like it");
  await expect(choosing.getByText("No conversation has that name.")).toBeVisible();
  await choosing.getByRole("button", { name: "Clear" }).click();
  await list.getByRole("checkbox", { name: `Shed ${run}` }).check();
  await list.getByRole("checkbox", { name: `Hall ${run}` }).check();
  await expect(send).toHaveText("Forward to 3 conversations");
  await expect(send).toBeEnabled();
  await themedShots(a, "multishare-picker");
  await send.click();

  // How it went in each: two have it, the hall says why not.
  const summary = a.getByRole("dialog", { name: "Not sent to 1 of 3 conversations" });
  await expect(summary).toBeVisible();
  // (Each conversation's line, whatever the dialog is headed with meanwhile.)
  const outcome = (name: string) => a.locator(".sent-to").getByRole("listitem").filter({ hasText: name });
  await expect(outcome(`Notes ${run}`)).toContainText("Sent");
  await expect(outcome(`Shed ${run}`)).toContainText("Sent");
  // Why, in plain words: not what the server said (M_FORBIDDEN), which goes to the logs.
  await expect(outcome(`Hall ${run}`)).toContainText("Not sent: you may not send there, or you left it.");
  await expect(outcome(`Hall ${run}`)).not.toContainText("M_FORBIDDEN");
  await themedShots(a, "multishare-summary-failed");
  // Allowed to write, "Try again" sends what waited there.
  await levels(0);
  await outcome(`Hall ${run}`).getByRole("button", { name: "Try again" }).click();
  const sent = a.getByRole("dialog", { name: "Sent to 3 conversations" });
  await expect(sent).toBeVisible();
  await expect(outcome(`Hall ${run}`)).toContainText("Sent");
  await themedShots(a, "multishare-summary");
  // A click on one opens it, with the message there, forwarded, once.
  await sent.getByRole("button", { name: new RegExp(`^Hall ${run}`) }).click();
  await expect(sent).toHaveCount(0);
  await expect(a.locator(".room > header").getByRole("heading", { name: `Hall ${run}` })).toBeVisible();
  await expect(messages(a).getByText("the glaze is ready")).toHaveCount(1);
  for (const room of [`Notes ${run}`, `Shed ${run}`]) {
    await row(a, room).click();
    await expect(messages(a).getByText("the glaze is ready")).toHaveCount(1);
  }
});

// A message forwarded to another room says over what it says who first wrote it and when
// (MSC2723), and stays the message of who forwarded it; to an encrypted room as to any. For
// a reader who is in the room it was written in, a click leads there, to the original,
// marked as a linked message is. One that another app forwarded, from a room the reader is
// not in, is read the same way, and only says so.
test("a forwarded message says who wrote it and when, and leads to the original", async ({ browser }) => {
  const run = runId();
  const [ada, bob, cleo] = await Promise.all([register(`ada${run}`), register(`bob${run}`), register(`cleo${run}`)]);
  const [adaToken, bobToken, cleoToken] = await Promise.all([apiToken(ada), apiToken(bob), apiToken(cleo)]);
  const named = await fetch(`${LAB}/_matrix/client/v3/profile/${encodeURIComponent(ada.userId)}/displayname`, {
    method: "PUT",
    headers: { authorization: `Bearer ${adaToken}`, "content-type": "application/json" },
    body: JSON.stringify({ displayname: `Ada ${run}` }),
  });
  expect(named.ok, `displayname: ${named.status}`).toBe(true);
  // Ada writes in the kiln, where Bob and Cleo are too; Bob and Cleo share the shed.
  const kiln = await createPlainRoom(adaToken, `Kiln ${run}`, [bob, cleo]);
  await joinRoom(bobToken, kiln);
  await joinRoom(cleoToken, kiln);
  const shed = await createEncryptedRoom(bobToken, `Shed ${run}`, [cleo]);
  await joinRoom(cleoToken, shed);
  await sayRaw(adaToken, kiln, "the glaze is ready");
  const b = await openPage(browser);
  await signIn(b, bob);
  const c = await openPage(browser);
  await signIn(c, cleo);
  const line = (page: Page, text: string) => messages(page).getByRole("listitem").filter({ has: page.locator(".text", { hasText: text }) });

  // Bob forwards it to the shed.
  await row(b, `Kiln ${run}`).click();
  await expect(line(b, "the glaze is ready")).toBeVisible();
  await line(b, "the glaze is ready").locator(".text").first().hover();
  await line(b, "the glaze is ready").getByRole("button", { name: "More", exact: true }).click();
  await b.getByRole("menu", { name: "Message actions" }).getByRole("menuitem", { name: "Forward", exact: true }).click();
  await forwardTo(b, `Shed ${run}`);
  await expect(toast(b)).toContainText(`Forwarded to Shed ${run}`);

  // Cleo has it in the shed as Bob's message, from Ada, with the day and time Ada wrote it.
  await row(c, `Shed ${run}`).click();
  const forward = line(c, "the glaze is ready");
  await expect(forward).toBeVisible();
  await expect(forward.getByRole("button", { name: `About ${bob.name}` })).toBeVisible();
  const year = String(new Date().getFullYear());
  const from = forward.getByRole("button", { name: new RegExp(`^Forwarded from Ada ${run}, .*${year}`) });
  await expect(from).toBeVisible();
  await expect(from).toContainText(`Forwarded from Ada ${run}`);
  await expect(from.locator(".forwarded-when")).toContainText(year);
  await expect(from).toHaveAttribute("title", ada.userId);
  await themedShots(c, "forwarded");
  // A click: the kiln, at Ada's message there, marked.
  await from.click();
  await expect(c.locator(".room > header").getByRole("heading", { name: `Kiln ${run}` })).toBeVisible();
  const original = line(c, "the glaze is ready");
  await expect(original).toHaveClass(/found/);
  await expect(original.getByText("Linked message")).toHaveCount(1);
  await expect(original.locator(".forwarded")).toHaveCount(0);

  // Forwarded by another app, from a room Cleo is not in: who wrote it (by Matrix ID, the
  // forward giving no name) and when, and nothing to click.
  const server = ada.userId.split(":").slice(1).join(":");
  await sendRaw(adaToken, kiln, {
    msgtype: "m.text",
    body: "passed on from elsewhere",
    "com.famedly.app.forwarded": {
      event_id: `$elsewhere${run}:${server}`,
      room_id: `!elsewhere${run}:${server}`,
      sender: `@dora${run}:${server}`,
      origin_server_ts: Date.UTC(2025, 5, 15, 12),
    },
  });
  const passedOn = line(c, "passed on from elsewhere");
  await expect(passedOn).toBeVisible();
  await expect(passedOn.locator(".forwarded")).toContainText(`Forwarded from @dora${run}:${server}`);
  await expect(passedOn.locator(".forwarded")).toContainText("2025");
  await expect(passedOn.getByRole("button", { name: /^Forwarded from/ })).toHaveCount(0);
  await expect(passedOn.getByText(`Forwarded from @dora${run}:${server}, `)).toHaveCount(1);
});

// A place, from the attach panel: the browser says where the device is, and the map opens
// there; "Send my location" sends that, with words, and a pin moved elsewhere is sent as a
// place. In an encrypted room a place is shown without a map (OpenStreetMap would learn
// where it is) until maps are switched on for such rooms; then its map stands there, with
// whose map it is. Its tiles come from the test server, never from OpenStreetMap.
test("a place is sent, and shown on a map where that is allowed", async ({ browser }) => {
  const run = runId();
  const ana = await register(`ana${run}`);
  const a = await openPage(browser, undefined, { geolocation: { latitude: 52.3702, longitude: 4.8952, accuracy: 12 }, permissions: ["geolocation"] });
  const asked: string[] = [];
  a.on("request", (request) => asked.push(request.url()));
  await signIn(a, ana);
  await startNew(a, "New room");
  await a.getByLabel("Room name").fill(`Kiln ${run}`);
  await a.getByRole("button", { name: "Create room" }).click();
  await expect(a.getByRole("heading", { name: `Kiln ${run}` })).toBeVisible();
  await expect(composer(a)).toBeEnabled();

  await a.getByRole("button", { name: "Attach" }).click();
  await a.getByRole("dialog", { name: "Attach" }).getByRole("button", { name: "Location" }).click();
  const choosing = a.getByRole("dialog", { name: "Location" });
  const map = choosing.getByRole("application", { name: "Map: the pin in its middle is the place that is sent" });
  // Where the device is, close in.
  await expect(map).toHaveAttribute("data-latitude", "52.370200");
  await expect(map).toHaveAttribute("data-zoom", "16.00");
  await expect(choosing.getByRole("link", { name: "© OpenStreetMap contributors" })).toHaveAttribute("href", "https://www.openstreetmap.org/copyright");
  await expect(map.locator("img").first()).toHaveAttribute("data-tile", /^\/apple-touch-icon\.png\?z=16&x=\d+&y=\d+$/);
  await choosing.getByLabel("What it is (optional)").fill("The kiln");
  await choosing.getByRole("button", { name: "Send my location" }).click();
  await expect(choosing).toHaveCount(0);

  const kiln = messages(a).locator("figure.place-card", { hasText: "The kiln" });
  await expect(kiln).toContainText("52.37020° N, 4.89520° E (± 12 m)");
  await expect(kiln.getByRole("link", { name: "Open in map" })).toHaveAttribute("href", "https://www.openstreetmap.org/?mlat=52.370200&mlon=4.895200#map=16/52.370200/4.895200");
  // The room is encrypted: no map, until that is switched on.
  await expect(kiln.locator(".map")).toHaveCount(0);

  // A pin put elsewhere: the map moved with the keys and zoomed out with its button.
  await a.getByRole("button", { name: "Attach" }).click();
  await a.getByRole("dialog", { name: "Attach" }).getByRole("button", { name: "Location" }).click();
  await expect(map).toHaveAttribute("data-zoom", "16.00");
  await choosing.getByRole("button", { name: "Zoom out" }).click();
  await expect(map).toHaveAttribute("data-zoom", "15.00");
  await map.focus();
  await a.keyboard.press("ArrowUp");
  await expect(map).not.toHaveAttribute("data-latitude", "52.370200");
  const north = Number(await map.getAttribute("data-latitude"));
  expect(north).toBeGreaterThan(52.3702);
  await choosing.getByRole("button", { name: "Send this place" }).click();
  const pin = messages(a).locator("figure.place-card", { hasText: /^Place/ });
  await expect(pin).toContainText(`${north.toFixed(5)}° N, 4.89520° E`);

  await a.getByTitle("Account", { exact: true }).click();
  await a.getByRole("tab", { name: "Settings" }).click();
  await a.getByRole("switch", { name: "Maps in encrypted rooms" }).check();
  await a.getByRole("button", { name: "Close" }).click();
  await expect(kiln.getByRole("img", { name: "Map of The kiln" })).toBeVisible();
  await expect(kiln.getByRole("link", { name: "© OpenStreetMap contributors" })).toBeVisible();
  // In the list of rooms, and in an answer to it, in words.
  await expect(row(a, `Kiln ${run}`)).toContainText("[Location]");
  expect(asked.filter((url) => url.includes("openstreetmap"))).toEqual([]);
});

// One's place shared as it changes (live location), from the location dialog, for a while:
// followed while the page is open. The other side sees it, and where it moved to, on the one
// item; a bar over the room says it is shared, with Stop, after which it is over on both
// sides. (The room is encrypted: the places are shown without a map.)
test("a place is shared as it changes, and stopped", async ({ browser }) => {
  test.setTimeout(90_000);
  const run = runId();
  const kai = await register(`kai${run}`);
  const lou = await register(`lou${run}`);
  await createEncryptedRoom(await apiToken(kai), `Walk ${run}`, [lou]);
  const k = await openPage(browser, undefined, { geolocation: { latitude: 52.3702, longitude: 4.8952, accuracy: 20 }, permissions: ["geolocation"] });
  const l = await openPage(browser);
  await signIn(k, kai);
  await signIn(l, lou);
  await expandSection(l, "Invites");
  await row(l, `Walk ${run}`).click();
  await l.getByRole("button", { name: "Accept" }).click();
  await row(k, `Walk ${run}`).click();
  await expect(composer(k)).toBeEnabled();

  await k.getByRole("button", { name: "Attach" }).click();
  await k.getByRole("dialog", { name: "Attach" }).getByRole("button", { name: "Location" }).click();
  const choosing = k.getByRole("dialog", { name: "Location" });
  await expect(choosing.getByRole("application", { name: "Map: the pin in its middle is the place that is sent" })).toHaveAttribute("data-latitude", "52.370200");
  // For how long: segmented, a quarter of an hour unless chosen otherwise.
  const lasting = choosing.getByRole("radiogroup", { name: "For how long" });
  await expect(lasting.getByRole("radio", { name: "15 minutes" })).toBeChecked();
  await lasting.getByRole("radio", { name: "1 hour" }).click();
  await expect(lasting.getByRole("radio", { name: "1 hour" })).toBeChecked();
  await choosing.getByRole("button", { name: "Share live location" }).click();
  await expect(choosing).toHaveCount(0);
  const bar = k.locator(".live-sharing");
  await expect(bar).toContainText("You share your location here until");

  const card = messages(l).locator("figure.live-location");
  await expect(card).toContainText("Live location");
  await expect(card).toContainText("Shared until");
  await expect(card).toContainText("52.37020° N, 4.89520° E (± 20 m)");
  // Moved: there a little later (places go at most every ten seconds), on the same item.
  await k.context().setGeolocation({ latitude: 52.3809, longitude: 4.9027, accuracy: 15 });
  await expect(card).toContainText("52.38090° N, 4.90270° E", { timeout: 30_000 });
  await expect(messages(l).locator("figure.live-location")).toHaveCount(1);
  await expect(row(l, `Walk ${run}`)).toContainText("[Live location]");

  // Stopped, from the bar: over on both sides, and nothing more to stop.
  await bar.getByRole("button", { name: "Stop sharing" }).click();
  await expect(bar).toHaveCount(0);
  await expect(card).toContainText("No longer shared");
  const own = messages(k).locator("figure.live-location");
  await expect(own).toContainText("No longer shared");
  await expect(own.getByRole("button", { name: "Stop sharing" })).toHaveCount(0);
});

// A conversation exported from its start, from the room's info: as text, each line with
// when, who and what (a change marked so, the room's beginning told), and as JSON. Saved as a
// file named after the room.
test("a conversation is exported as text and as JSON", async ({ browser }) => {
  const run = runId();
  const ute = await register(`ute${run}`);
  const u = await openPage(browser);
  await signIn(u, ute);
  await startNew(u, "New room");
  await u.getByLabel("Room name").fill(`Glaze ${run}`);
  await u.getByRole("button", { name: "Create room" }).click();
  await expect(composer(u)).toBeEnabled();
  await say(u, "first coat thin");
  await say(u, "second coat tick");
  const second = messages(u).getByRole("listitem").filter({ hasText: "second coat tick" });
  await second.hover();
  await second.getByRole("button", { name: "Edit" }).click();
  await composer(u).fill("second coat thick");
  await composer(u).press("Enter");
  await expect(messages(u).getByText("second coat thick")).toBeVisible();

  const info = await roomInfo(u);
  await info.getByRole("button", { name: "Export conversation" }).click();
  const exporting = u.getByRole("dialog", { name: "Export conversation" });
  await expect(exporting.getByLabel("Text, to read")).toBeChecked();
  const [text] = await Promise.all([u.waitForEvent("download"), exporting.getByRole("button", { name: "Export", exact: true }).click()]);
  expect(text.suggestedFilename()).toMatch(new RegExp(`^Glaze ${run} \\d{4}-\\d\\d-\\d\\d\\.txt$`));
  const lines = readFileSync(await text.path(), "utf8").split("\n");
  expect(lines[0]).toMatch(new RegExp(`^Glaze ${run}, exported by smaltino on \\d{4}-\\d\\d-\\d\\d \\d\\d:\\d\\d$`));
  expect(lines.some((line) => /^\[\d{4}-\d\d-\d\d \d\d:\d\d\] — .* created the room$/.test(line))).toBe(true);
  const said = lines.filter((line) => line.includes("coat"));
  expect(said).toEqual([
    expect.stringMatching(new RegExp(`^\\[[^\\]]+\\] ute${run}: first coat thin$`)),
    expect.stringMatching(new RegExp(`^\\[[^\\]]+\\] ute${run}: second coat thick \\(edited\\)$`)),
  ]);
  await expect(exporting).toHaveCount(0);

  await info.getByRole("button", { name: "Export conversation" }).click();
  await exporting.getByLabel("JSON, for programs").check();
  const [json] = await Promise.all([u.waitForEvent("download"), exporting.getByRole("button", { name: "Export", exact: true }).click()]);
  expect(json.suggestedFilename()).toMatch(/\.json$/);
  const exported = JSON.parse(readFileSync(await json.path(), "utf8")) as { name: string; events: { body: { type: string; text?: string }; edited: boolean }[] };
  expect(exported.name).toBe(`Glaze ${run}`);
  expect(exported.events.filter((event) => event.body.type === "text").map((event) => [event.body.text, event.edited])).toEqual([
    ["first coat thin", false],
    ["second coat thick", true],
  ]);

  // Only a stretch of days. A first day after the
  // last is refused. Up to yesterday: nothing of today's. Today alone: today's.
  const day = (offset: number) => {
    const date = new Date();
    date.setDate(date.getDate() + offset);
    return date.toLocaleDateString("sv");
  };
  const exportedText = async () => {
    const [file] = await Promise.all([u.waitForEvent("download"), exporting.getByRole("button", { name: "Export", exact: true }).click()]);
    await expect(exporting).toHaveCount(0);
    return readFileSync(await file.path(), "utf8");
  };
  await info.getByRole("button", { name: "Export conversation" }).click();
  await expect(exporting.getByLabel("All of it")).toBeChecked();
  await exporting.getByLabel("Only a period").check();
  await exporting.getByLabel("First day").fill(day(0));
  await exporting.getByLabel("Last day").fill(day(-1));
  await expect(exporting.getByRole("alert")).toHaveText("The first day comes after the last.");
  await expect(exporting.getByRole("button", { name: "Export", exact: true })).toBeDisabled();
  await exporting.getByLabel("First day").fill(day(-7));
  await expect(exporting.getByRole("alert")).toHaveCount(0);
  expect(await exportedText()).not.toContain("coat");
  await info.getByRole("button", { name: "Export conversation" }).click();
  await exporting.getByLabel("Only a period").check();
  await exporting.getByLabel("First day").fill(day(0));
  await exporting.getByLabel("Last day").fill(day(0));
  const todays = (await exportedText()).split("\n").filter((line) => line.includes("coat"));
  expect(todays).toHaveLength(2);

  // How far it has come, as it goes: in a room of more than a page of the export's, with
  // the server answering slowly enough to be seen (the export goes back a page at a time).
  const token = await apiToken(ute);
  const longId = await createPublicRoom(token, `Kiln log ${run}`, `kilnlog${run}`, "every firing");
  for (let n = 1; n <= 150; n++) await sendRaw(token, longId, { msgtype: "m.text", body: `firing ${n}` });
  await row(u, `Kiln log ${run}`).click();
  await expect(messages(u).getByText("firing 150", { exact: true })).toBeVisible();
  await u.context().route(/\/messages\?/, async (route) => {
    await new Promise((resolve) => setTimeout(resolve, 1500));
    await route.continue();
  });
  const longInfo = await roomInfo(u);
  await longInfo.getByRole("button", { name: "Export conversation" }).click();
  const [long] = await Promise.all([
    u.waitForEvent("download", { timeout: 60_000 }),
    (async () => {
      await exporting.getByRole("button", { name: "Export", exact: true }).click();
      // On the way: back to a day, and a share of the way, both shown.
      await expect(exporting.getByRole("status")).toContainText(/Gathered \d+ events, back to .+…/, { timeout: 30_000 });
      await expect(exporting.getByRole("progressbar")).toHaveAttribute("value", /^0\.\d+$|^0$/);
      await expect(exporting.getByText(/^\d+%$/)).toBeVisible();
    })(),
  ]);
  await u.context().unroute(/\/messages\?/);
  expect(readFileSync(await long.path(), "utf8").split("\n").filter((line) => /: firing \d+$/.test(line))).toHaveLength(150);
});

// Going to a date, from a day's line among the messages: the room's beginning, which is
// further back than what is loaded at first; and a day chosen. The room opens there, as at a
// message found by searching, and back to the latest from there.
test("a day's line goes to the room's beginning and to a day chosen", async ({ browser }) => {
  test.setTimeout(90_000);
  const run = runId();
  const vic = await register(`vic${run}`);
  const token = await apiToken(vic);
  const roomId = await createPublicRoom(token, `Dates ${run}`, `dates${run}`, "kiln diary");
  // (Enough that the room's start is not among what is loaded at first, on either server.)
  for (let n = 1; n <= 150; n++) await sendRaw(token, roomId, { msgtype: "m.text", body: `entry ${n}` });
  const v = await openPage(browser);
  await signIn(v, vic);
  await row(v, `Dates ${run}`).click();
  await expect(messages(v).getByText("entry 150", { exact: true })).toBeVisible();
  await expect(messages(v).getByText(/created the room/)).toHaveCount(0);

  await messages(v).getByRole("button", { name: "Today" }).last().click();
  await v.getByRole("menuitem", { name: "The beginning" }).click();
  // Brought into view, and found, so no longer looked for (a happening of the room is
  // found as a message is).
  await expect(messages(v).getByText(/created the room/)).toBeInViewport();
  await expect(v.getByText("Looking for the message…")).toHaveCount(0);
  await expect(messages(v).getByText("entry 150", { exact: true })).not.toBeInViewport();

  // A day chosen: today, whose first message is the room's start again.
  await messages(v).getByRole("button", { name: "Today" }).first().click();
  await v.getByRole("menuitem", { name: "Choose a date…" }).click();
  const choosing = v.getByRole("dialog", { name: "Go to a date" });
  await expect(choosing.getByLabel("Date")).toHaveValue(/^\d{4}-\d\d-\d\d$/);
  await choosing.getByRole("button", { name: "Go" }).click();
  await expect(choosing).toHaveCount(0);
  await expect(messages(v).getByText(/created the room/)).toBeInViewport();
});

// The formatting bar, from the "+" menu: a mark around what is selected, and away again;
// a list made of lines; a link with its address to type. What is sent is formatted.
test("the formatting bar marks what is selected", async ({ browser }) => {
  const run = runId();
  const wil = await register(`wil${run}`);
  const w = await openPage(browser);
  await signIn(w, wil);
  await startNew(w, "New room");
  await w.getByLabel("Room name").fill(`Marks ${run}`);
  await w.getByRole("button", { name: "Create room" }).click();
  await expect(composer(w)).toBeEnabled();

  await w.getByRole("button", { name: "Attach" }).click();
  await w.getByRole("dialog", { name: "Attach" }).getByRole("button", { name: "Formatting" }).click();
  const bar = w.getByRole("toolbar", { name: "Text formatting" });
  await expect(bar).toBeVisible();
  await composer(w).fill("glaze the kiln");
  await composer(w).evaluate((field: HTMLTextAreaElement) => field.setSelectionRange(10, 14));
  await bar.getByRole("button", { name: "Bold" }).click();
  await expect(composer(w)).toHaveValue("glaze the **kiln**");
  // Chosen again: away again, and the word still selected.
  await bar.getByRole("button", { name: "Bold" }).click();
  await expect(composer(w)).toHaveValue("glaze the kiln");
  expect(await composer(w).evaluate((field: HTMLTextAreaElement) => field.value.slice(field.selectionStart, field.selectionEnd))).toBe("kiln");
  await bar.getByRole("button", { name: "Italic" }).click();
  await expect(composer(w)).toHaveValue("glaze the _kiln_");

  await composer(w).fill("cobalt\npotash");
  await composer(w).evaluate((field: HTMLTextAreaElement) => field.setSelectionRange(0, field.value.length));
  await bar.getByRole("button", { name: "Bulleted list" }).click();
  await expect(composer(w)).toHaveValue("- cobalt\n- potash");
  await bar.getByRole("button", { name: "Numbered list" }).click();
  await expect(composer(w)).toHaveValue("1. - cobalt\n2. - potash");
  await composer(w).fill("the shop");
  await composer(w).evaluate((field: HTMLTextAreaElement) => field.setSelectionRange(4, 8));
  await bar.getByRole("button", { name: "Link" }).click();
  await expect(composer(w)).toHaveValue("the [shop](https://)");
  await composer(w).pressSequentially("https://example.org");
  await expect(composer(w)).toHaveValue("the [shop](https://example.org)");

  // Sent formatted.
  await composer(w).fill("glaze the kiln");
  await composer(w).evaluate((field: HTMLTextAreaElement) => field.setSelectionRange(10, 14));
  await bar.getByRole("button", { name: "Bold" }).click();
  await composer(w).press("Enter");
  await expect(messages(w).locator("strong", { hasText: "kiln" })).toBeVisible();
  await bar.getByRole("button", { name: "Close text formatting" }).click();
  await expect(bar).toHaveCount(0);
});

// The row a message is written in, as WhatsApp has it, and as on Android and iOS: one box from the row's start to the button that sends, which only grows taller
// as lines are added, up to its limit, and then scrolls; the plus and the emoji inside it at its
// foot, at its start and its end, the words between them; the button that sends (the
// microphone while nothing is written) outside it, right of it, level with them. Nothing moves
// sideways between one line and more. The box is a filled field with no edge, its card of an
// answer across its top. With SHOTS, one line, four lines and an answer in light, dark and
// black (`composer-one-line-after-…`, `composer-four-lines-after-…`, `composer-reply-after-…`;
// SHOTS_TAG for another word than "after").
test("the box only grows taller as lines are added, its plus and emoji inside it at its foot", async ({ browser }) => {
  const run = runId();
  const ned = await register(`ned${run}`);
  const n = await openPage(browser, undefined, { hasTouch: true, isMobile: true, viewport: { width: 390, height: 844 } });
  await signIn(n, ned);
  await startNew(n, "New room");
  await n.getByLabel("Room name").fill(`Letters ${run}`);
  await n.getByRole("button", { name: "Create room" }).click();
  await expect(composer(n)).toBeEnabled();
  const tag = process.env.SHOTS_TAG ?? "after";
  const where = (locator: Locator) =>
    locator.evaluate((el) => {
      const at = el.getBoundingClientRect();
      return { left: at.left, right: at.right, top: at.top, bottom: at.bottom, width: at.width, height: at.height };
    });
  const parts = async () => ({
    box: await where(n.locator(".composer .box")),
    words: await where(composer(n)),
    plus: await where(n.getByRole("button", { name: "Attach" })),
    emoji: await where(n.getByRole("button", { name: "Emoji", exact: true })),
    end: await where(n.getByRole("button", { name: /^(Send|Record a voice message)$/ })),
  });
  // The plus and the emoji inside the box at its foot, 4 in from its start and its end and 4 up
  // from its foot, the words between them; the filled button right of the box, as far up.
  const inPlace = async (what: string) => {
    const at = await parts();
    const { box, words, plus, emoji, end } = at;
    expect(Math.abs(plus.left - box.left - 4), `${what}: the plus 4 in from the box's start`).toBeLessThanOrEqual(0.5);
    expect(Math.abs(box.right - emoji.right - 4), `${what}: the emoji 4 in from the box's end`).toBeLessThanOrEqual(0.5);
    for (const [name, button] of Object.entries({ plus, emoji, end })) {
      expect(Math.abs(box.bottom - button.bottom - 4), `${what}: the ${name} at the box's foot`).toBeLessThanOrEqual(0.5);
    }
    expect(words.left, `${what}: the words after the plus`).toBeGreaterThanOrEqual(plus.right - 0.5);
    expect(words.right, `${what}: the words before the emoji`).toBeLessThanOrEqual(emoji.left + 0.5);
    expect(end.left, `${what}: the filled button outside the box, right of it`).toBeGreaterThanOrEqual(box.right - 0.5);
    return at;
  };
  // Nothing has moved sideways, and the box's foot stands where it stood.
  const sideways = (what: string, now: Awaited<ReturnType<typeof parts>>, was: Awaited<ReturnType<typeof parts>>) => {
    for (const name of ["box", "words", "plus", "emoji", "end"] as const) {
      expect(Math.abs(now[name].left - was[name].left), `${what}: the ${name}'s start where it stood`).toBeLessThanOrEqual(0.5);
      expect(Math.abs(now[name].right - was[name].right), `${what}: the ${name}'s end where it stood`).toBeLessThanOrEqual(0.5);
    }
    expect(Math.abs(now.box.bottom - was.box.bottom), `${what}: the box's foot where it stood`).toBeLessThanOrEqual(0.5);
  };

  // Empty: one line high, from the row's start (16 in) to the microphone; a filled field, no edge.
  const empty = await inPlace("empty");
  expect(Math.abs(empty.box.left - 16), "the box from the row's start").toBeLessThanOrEqual(0.5);
  expect(Math.abs(empty.box.height - 48), "the box 48 high for one line").toBeLessThanOrEqual(0.5);
  await expect(n.getByRole("button", { name: "Record a voice message" })).toBeVisible();
  const look = () =>
    n.locator(".composer .box").evaluate((el) => {
      const style = getComputedStyle(el);
      return { ground: style.backgroundColor, edge: style.boxShadow, border: style.borderTopWidth, outline: style.outlineStyle };
    });
  expect(await look()).toEqual({ ground: "rgb(236, 236, 236)", edge: "none", border: "0px", outline: "none" });
  await composer(n).focus();
  expect(await look(), "written in, no edge either").toEqual({ ground: "rgb(236, 236, 236)", edge: "none", border: "0px", outline: "none" });

  await say(n, "the kiln is at 800 degrees");
  await expect(messages(n).getByText("the kiln is at 800 degrees")).toBeVisible();
  await composer(n).fill("A line that fits.");
  const one = await inPlace("one line");
  sideways("one line", one, empty);
  await expect(n.getByRole("button", { name: "Send", exact: true })).toBeVisible();
  await themedShots(n, `composer-one-line-${tag}`);

  // Four lines: the box only taller, upwards, as high as the four lines and its padding; the
  // buttons still at its foot.
  await composer(n).fill("Four lines:\nthe kiln,\nthe cobalt,\nthe shelf.");
  const four = await inPlace("four lines");
  sideways("four lines", four, one);
  const line = await composer(n).evaluate((el) => parseFloat(getComputedStyle(el).lineHeight));
  expect(Math.abs(four.words.height - 4 * line - 2 * 8), "the words four lines high").toBeLessThanOrEqual(1);
  expect(Math.abs(four.box.height - four.words.height - 2 * 4), "the box around them").toBeLessThanOrEqual(1);
  await themedShots(n, `composer-four-lines-${tag}`);

  // Written on into a long message that wraps: the same; the box keeps the focus and every
  // letter.
  const long =
    "The kiln went up to cone 6 overnight and the cobalt came out a deep even blue, with none of the crawling we had on the last batch; " +
    "the shelf on the left still runs a little cooler than the rest.";
  await composer(n).fill(long.slice(0, 20));
  await composer(n).pressSequentially(long.slice(20));
  await expect(composer(n)).toBeFocused();
  await expect(composer(n)).toHaveValue(long);
  sideways("a long message", await inPlace("a long message"), one);

  // Longer than the box holds: as high as it goes (200 of words), the words scroll in it.
  await composer(n).fill(Array.from({ length: 14 }, (_, i) => `line ${i + 1}`).join("\n"));
  const most = await inPlace("fourteen lines");
  sideways("fourteen lines", most, one);
  expect(Math.abs(most.words.height - 200), "the words as high as they go").toBeLessThanOrEqual(0.5);
  expect(await composer(n).evaluate((el) => getComputedStyle(el).overflowY)).toBe("auto");

  // Cleared: one line again, the microphone in the filled button's place.
  await composer(n).fill("");
  const cleared = await inPlace("cleared");
  sideways("cleared", cleared, empty);
  expect(Math.abs(cleared.box.height - 48), "one line high again").toBeLessThanOrEqual(0.5);
  await expect(n.getByRole("button", { name: "Record a voice message" })).toBeVisible();

  // An answer: its card at the top of the box, across it, 8 in from its edge, over the plus,
  // the words and the emoji, which stay where they were.
  await messages(n).locator(".text", { hasText: "the kiln is at 800 degrees" }).click({ button: "right" });
  await n.getByRole("menuitem", { name: "Reply", exact: true }).click();
  const card = n.getByRole("group", { name: /^Replying to/ });
  await expect(card).toBeVisible();
  await composer(n).fill("A line that fits.");
  const answering = await inPlace("answering");
  sideways("answering", answering, one);
  const drawn = await where(card);
  expect(Math.abs(drawn.left - answering.box.left - 8), "the card 8 in from the box's start").toBeLessThanOrEqual(0.5);
  expect(Math.abs(answering.box.right - drawn.right - 8), "the card 8 in from the box's end").toBeLessThanOrEqual(0.5);
  expect(Math.abs(drawn.top - answering.box.top - 8), "the card 8 down from the box's top").toBeLessThanOrEqual(0.5);
  for (const [name, part] of Object.entries({ words: answering.words, plus: answering.plus, emoji: answering.emoji })) {
    expect(part.top, `the ${name} under the card`).toBeGreaterThanOrEqual(drawn.bottom - 0.5);
  }
  // (On the conversation's own ground, set into the box's.)
  expect(await card.evaluate((el) => getComputedStyle(el).backgroundColor)).toBe("rgb(255, 255, 255)");
  await themedShots(n, `composer-reply-${tag}`);
});

// Hiding pictures from strangers, from the settings, kept with the account: never shown by
// themselves, a picture waits to be asked for (one's own does not); in private rooms only, a
// picture in a private conversation shows by itself. An invitation shows initials then.
test("pictures wait to be asked for, as the settings say", async ({ browser }) => {
  const run = runId();
  const ada = await register(`adah${run}`);
  const bea = await register(`beah${run}`);
  await createEncryptedRoom(await apiToken(bea), `Kiln photos ${run}`, [ada]);
  const a = await openPage(browser);
  const b = await openPage(browser);
  await signIn(a, ada);
  await signIn(b, bea);
  await expandSection(a, "Invites");
  await row(a, `Kiln photos ${run}`).click();
  await a.getByRole("button", { name: "Accept" }).click();
  await expect(composer(a)).toBeEnabled();

  await a.getByTitle("Account", { exact: true }).click();
  await a.getByRole("tab", { name: "Settings" }).click();
  const choice = a.getByRole("radiogroup", { name: "Show pictures and videos" });
  await expect(choice.getByRole("radio", { name: "Always" })).toHaveAttribute("aria-checked", "true");
  await choice.getByRole("radio", { name: "Never" }).click();
  await expect(choice.getByRole("radio", { name: "Never" })).toHaveAttribute("aria-checked", "true");
  await a.getByRole("button", { name: "Close" }).click();

  await row(b, `Kiln photos ${run}`).click();
  await expect(composer(b)).toBeEnabled();
  await b.locator('.composer input[type="file"]').setInputFiles(PICTURE);
  await b.getByRole("button", { name: "Send", exact: true }).click();
  // Bea's own shows; at Ada's it waits, and shows when she asks.
  await expect(messages(b).getByRole("button", { name: /Show picture/ })).toBeVisible();
  const asking = messages(a).getByRole("button", { name: /Show the picture/ });
  await expect(asking).toBeVisible();
  await expect(messages(a).getByRole("button", { name: /Show picture/ })).toHaveCount(0);
  await asking.click();
  await expect(messages(a).getByRole("button", { name: /Show picture/ })).toBeVisible();

  // In private rooms only: this one is private, so the next shows by itself.
  await a.getByTitle("Account", { exact: true }).click();
  await a.getByRole("tab", { name: "Settings" }).click();
  await choice.getByRole("radio", { name: "In private rooms" }).click();
  await expect(choice.getByRole("radio", { name: "In private rooms" })).toHaveAttribute("aria-checked", "true");
  // And invitations show initials.
  // (It turns once the account has the change.)
  await a.getByRole("switch", { name: "Pictures in invitations" }).click();
  await expect(a.getByRole("switch", { name: "Pictures in invitations" })).not.toBeChecked();
  await a.getByRole("button", { name: "Close" }).click();
  await b.locator('.composer input[type="file"]').setInputFiles(PICTURE);
  await b.getByRole("button", { name: "Send", exact: true }).click();
  await expect(messages(a).getByRole("button", { name: /Show picture/ })).toHaveCount(2);
  await expect(messages(a).getByRole("button", { name: /Show the picture/ })).toHaveCount(0);
});

// Keyboard shortcuts, as Element Web's: the list of them; finding a conversation; the
// conversation below and above; arrow up in an empty box to change one's latest message; a
// mark from the keys.
test("keyboard shortcuts", async ({ browser }) => {
  const run = runId();
  const kim = await register(`kimk${run}`);
  const token = await apiToken(kim);
  await createPublicRoom(token, `Alpha ${run}`, `alpha${run}`, "first");
  await createPublicRoom(token, `Beta ${run}`, `beta${run}`, "second");
  const k = await openPage(browser);
  await signIn(k, kim);
  await expect(row(k, `Alpha ${run}`)).toBeVisible();
  await expect(row(k, `Beta ${run}`)).toBeVisible();

  // (Ctrl with the key, and on a Mac ⌘, as the app takes it there.)
  await k.keyboard.press("ControlOrMeta+/");
  const keys = k.getByRole("dialog", { name: "Keyboard shortcuts" });
  await expect(keys).toContainText("Find a conversation");
  await k.keyboard.press("Escape");
  await expect(keys).toHaveCount(0);

  // The one below, and back up: in the order of the list.
  await row(k, `Beta ${run}`).click();
  await expect(composer(k)).toBeEnabled();
  const order = await k.getByRole("navigation", { name: "Rooms" }).locator("button.room-row").allInnerTexts();
  const betaFirst = order.findIndex((r) => r.includes(`Beta ${run}`)) < order.findIndex((r) => r.includes(`Alpha ${run}`));
  await k.keyboard.press(betaFirst ? "Alt+ArrowDown" : "Alt+ArrowUp");
  await expect(k.getByRole("heading", { name: `Alpha ${run}` })).toBeVisible();
  await k.keyboard.press(betaFirst ? "Alt+ArrowUp" : "Alt+ArrowDown");
  await expect(k.getByRole("heading", { name: `Beta ${run}` })).toBeVisible();

  // Arrow up in the empty box: the latest message of one's own, to change.
  await say(k, "glaze at noon");
  // (Once it is sent: one on its way cannot be changed yet.)
  await expect(messages(k).getByRole("listitem").filter({ hasText: "glaze at noon" }).getByRole("img", { name: "Sent" })).toBeVisible();
  await composer(k).focus();
  await k.keyboard.press("ArrowUp");
  await expect(k.getByRole("group", { name: "Editing your message" })).toBeVisible();
  await expect(composer(k)).toHaveValue("glaze at noon");
  await k.keyboard.press("Escape");
  await expect(composer(k)).toHaveValue("");

  // A mark from the keys.
  await composer(k).fill("kiln");
  await composer(k).evaluate((field: HTMLTextAreaElement) => field.setSelectionRange(0, 4));
  await k.keyboard.press("ControlOrMeta+B");
  await expect(composer(k)).toHaveValue("**kiln**");
  await composer(k).fill("");

  // Finding a conversation: the search, ready to type in, among the conversations.
  await k.keyboard.press("ControlOrMeta+K");
  const search = k.getByRole("searchbox", { name: "Search" });
  await expect(search).toBeFocused();
  await k.keyboard.type("Alph");
  await expect(k.getByRole("radio", { name: "Chats" })).toBeChecked();
});

// What one tells others, from the settings: how far one has read (switched off, only one's
// own devices know), and being online, which others see in one's details. Kept with the
// account: after a reload it is as it was left.
test("read receipts and online status are kept to oneself when switched off", async ({ browser }) => {
  // (Up to a minute of it waiting for Synapse, below.)
  test.setTimeout(120_000);
  const run = runId();
  const ada = await register(`ada${run}`);
  const bo = await register(`bo${run}`);
  await createEncryptedRoom(await apiToken(ada), `Quiet ${run}`, [bo]);
  const a = await openPage(browser);
  const b = await openPage(browser);
  await signIn(a, ada);
  await signIn(b, bo);
  await expandSection(b, "Invites");
  await row(b, `Quiet ${run}`).click();
  await b.getByRole("button", { name: "Accept" }).click();
  await expect(composer(b)).toBeEnabled();
  await row(a, `Quiet ${run}`).click();
  await expect(composer(a)).toBeEnabled();

  const people = a.getByRole("list", { name: "People" });
  const about = a.getByRole("complementary", { name: `About ${bo.name}` });
  const showBo = async () => {
    await a.locator(".room > header").getByRole("button", { name: `Quiet ${run}` }).click();
    await a.getByRole("complementary", { name: "Room info" }).getByRole("button", { name: /^People/ }).click();
    await people.getByRole("listitem").filter({ hasText: bo.userId }).click();
    await expect(about).toBeVisible();
  };
  await showBo();
  await expect(about).toContainText("Online");

  await b.getByTitle("Account", { exact: true }).click();
  await b.getByRole("tab", { name: "Settings" }).click();
  await b.getByRole("switch", { name: "Read receipts" }).uncheck();
  await b.getByRole("switch", { name: "Online status" }).uncheck();
  await expect(b.getByText("Off: you appear offline to others.")).toBeVisible();
  await b.getByRole("button", { name: "Close" }).click();

  // Bo reads what Ada says, and she is not told.
  await say(a, "anyone there?");
  await expect(messages(b).getByText("anyone there?")).toBeVisible();
  await a.waitForTimeout(2000);
  await expect(messages(a).getByRole("listitem").filter({ hasText: "anyone there?" }).locator(".readers")).toHaveCount(0);
  // And he is not online to her: at once on asaroton; Synapse keeps a device online for
  // half a minute after it last said it was (seen 19 November), so there it may take that.
  await expect(async () => {
    await a.reload();
    await expect(composer(a)).toBeEnabled();
    await showBo();
    await expect(about.locator(".person-presence")).not.toHaveText("Online", { timeout: 3000 });
  }).toPass({ timeout: 60_000, intervals: [2000] });

  // As left, after a reload.
  await b.reload();
  await expect(composer(b)).toBeEnabled();
  await b.getByTitle("Account", { exact: true }).click();
  await b.getByRole("tab", { name: "Settings" }).click();
  await expect(b.getByRole("switch", { name: "Read receipts" })).not.toBeChecked();
  await expect(b.getByRole("switch", { name: "Online status" })).not.toBeChecked();
});

// A status of one's own (MSC4426), from the profile: chosen from the suggestions, seen by
// someone in a room with one in one's details, and taken away again.
test("a status of one's own is set, seen by others and cleared", async ({ browser }) => {
  const run = runId();
  const ada = await register(`ada${run}`);
  const bo = await register(`bo${run}`);
  await createEncryptedRoom(await apiToken(ada), `Studio ${run}`, [bo]);
  const a = await openPage(browser);
  const b = await openPage(browser);
  await signIn(a, ada);
  await signIn(b, bo);
  await expandSection(b, "Invites");
  await row(b, `Studio ${run}`).click();
  await b.getByRole("button", { name: "Accept" }).click();
  await expect(composer(b)).toBeEnabled();

  await a.getByTitle("Account", { exact: true }).click();
  await a.getByRole("tab", { name: "Profile" }).click();
  await a.getByRole("button", { name: "Set a status" }).click();
  const setting = a.getByRole("dialog", { name: "Your status" });
  await expect(setting).toContainText("It is not encrypted.");
  await setting.getByRole("button", { name: "🌴 On holiday" }).click();
  await expect(setting.getByLabel("Status")).toHaveValue("On holiday");
  await setting.getByRole("button", { name: "Save" }).click();
  await expect(setting).toHaveCount(0);
  await expect(a.locator(".own-status")).toContainText("🌴 On holiday");

  const about = b.getByRole("complementary", { name: `About ${ada.name}` });
  const showAda = async () => {
    await b.locator(".room > header").getByRole("button", { name: `Studio ${run}` }).click();
    await b.getByRole("complementary", { name: "Room info" }).getByRole("button", { name: /^People/ }).click();
    await b.getByRole("list", { name: "People" }).getByRole("listitem").filter({ hasText: ada.userId }).click();
    await expect(about).toBeVisible();
  };
  await showAda();
  await expect(about.locator(".person-status")).toHaveText("🌴 On holiday");

  await a.getByRole("button", { name: "Clear status" }).click();
  await expect(a.locator(".own-status")).toContainText("No status");
  await expect(async () => {
    await b.reload();
    await expect(composer(b)).toBeEnabled();
    await showAda();
    await expect(about.locator(".person-status")).toHaveCount(0, { timeout: 2000 });
  }).toPass({ timeout: 30_000 });
});

// Knocking: a room anyone may ask to join, found by its address; one asks, with why, and
// sees that they asked; one in the room who may invite sees a bar, the list, and lets them
// in; they take up the invitation.
test("asking to join a room, and being let in", async ({ browser }) => {
  const run = runId();
  const ada = await register(`ada${run}`);
  const bo = await register(`bo${run}`);
  const server = ada.userId.split(":")[1];
  await createAskingRoom(await apiToken(ada), `Glaze course ${run}`, `glaze${run}`);
  const a = await openPage(browser);
  const b = await openPage(browser);
  await signIn(a, ada);
  await signIn(b, bo);

  await startNew(b, "Join a room");
  await b.getByLabel("Room name or address").fill(`#glaze${run}:${server}`);
  await expect(b.getByText("Only those who ask and are let in can join.")).toBeVisible();
  await b.getByLabel("Why you ask (optional)").fill("for the course");
  await b.getByRole("button", { name: "Ask to join" }).click();
  await expect(b.getByText(/You asked to join/)).toBeVisible();
  await expect(b.getByRole("button", { name: "Withdraw request" })).toBeVisible();

  await row(a, `Glaze course ${run}`).click();
  await expect(composer(a)).toBeEnabled();
  const bar = a.getByRole("status").filter({ hasText: "1 person asks to join" });
  await expect(bar).toBeVisible();
  await bar.getByRole("button", { name: "View" }).click();
  const asking = a.getByRole("dialog", { name: "Asking to join" });
  await expect(asking).toContainText(bo.userId);
  await expect(asking).toContainText("“for the course”");
  await asking.getByRole("button", { name: `Let ${bo.name} in` }).click();
  await expect(asking).toHaveCount(0);
  await expect(bar).toHaveCount(0);

  // An invitation now, which Bo takes up.
  await expect(b.getByRole("button", { name: "Accept", exact: true })).toBeVisible();
  await b.getByRole("button", { name: "Accept", exact: true }).click();
  await expect(composer(b)).toBeEnabled();
});

// A room upgraded from its settings by one who may: a new room in its place, which says it
// continues the old one; another member, in the old room, is led to the new one and is in
// it; the list shows the new room only.
test("a room is upgraded, and its members follow", async ({ browser }) => {
  const run = runId();
  const ada = await register(`ada${run}`);
  const bo = await register(`bo${run}`);
  await createOldRoom(await apiToken(ada), `Kiln room ${run}`, [bo]);
  const a = await openPage(browser);
  const b = await openPage(browser);
  await signIn(a, ada);
  await signIn(b, bo);
  await expandSection(b, "Invites");
  await row(b, `Kiln room ${run}`).click();
  await b.getByRole("button", { name: "Accept" }).click();
  await expect(composer(b)).toBeEnabled();
  await row(a, `Kiln room ${run}`).click();
  await expect(composer(a)).toBeEnabled();

  const settings = await roomInfo(a, "Settings");
  await expect(settings).toContainText("Room version 11.");
  await settings.getByRole("button", { name: "Upgrade to version 12…" }).click();
  await settings.getByRole("alertdialog", { name: "Upgrade this room?" }).getByRole("button", { name: "Upgrade" }).click();
  // The new room, which leads back to the old.
  await expect(a.getByRole("button", { name: "Older messages" })).toBeVisible();
  await expect(composer(a)).toBeEnabled();

  // Bo, in the old room, is led to the new one.
  await expect(b.getByText("This room has been replaced, and is no longer used.", { exact: false })).toBeVisible();
  await expect(composer(b)).toHaveCount(0);
  await b.getByRole("button", { name: "Go to the new room" }).click();
  await expect(b.getByRole("button", { name: "Older messages" })).toBeVisible();
  await expect(composer(b)).toBeEnabled();
  await expect(b.getByRole("listitem").filter({ hasText: `Kiln room ${run}` })).toHaveCount(1);
});

// Signing in with a QR code, against the lab asaroton with OAuth 2.0 (scripts/lab-oauth.sh):
// a new browser shows a code; a browser signed in (with recovery set up) "scans" it, which a
// phone would (the development build takes the code in by hand); each confirms the other
// with two digits; the user approves at the server's page, signing in there; the new browser
// is signed in, and verified by the keys it was handed.
test("a new browser signs in by a QR code that a signed-in one scans", async ({ browser }) => {
  test.skip(!OAUTH_LAB, "SMALTINO_OAUTH_LAB_URL is not set: scripts/lab-oauth.sh start");
  test.setTimeout(90_000);
  const run = runId();
  const ada = await registerOnOauthLab(`ada${run}`);
  const signedIn = await openPage(browser);
  await openSignInForm(signedIn);
  await signedIn.getByLabel("Server").fill(OAUTH_LAB!);
  await signedIn.getByLabel("Username").fill(ada.name);
  await signedIn.getByLabel("Password").fill(ada.password);
  await signedIn.getByRole("button", { name: "Sign in", exact: true }).click();
  await signedIn.getByRole("button", { name: "Set up recovery" }).click();
  await signedIn.getByRole("button", { name: "Create recovery key" }).click();
  await signedIn.getByRole("button", { name: "I have saved it" }).click();
  await expect(signedIn.getByRole("button", { name: "Set up recovery" })).toHaveCount(0);

  const fresh = await openPage(browser);
  await openSignInForm(fresh);
  await fresh.getByLabel("Server").fill(OAUTH_LAB!);
  await fresh.getByLabel("Server").blur();
  await fresh.getByRole("button", { name: "Sign in with a QR code" }).click();
  const shown = fresh.getByRole("img", { name: "QR code to sign in with" });
  await expect(shown).toBeVisible();
  const code = (await shown.getAttribute("data-code"))!;

  await signedIn.getByTitle("Account", { exact: true }).click();
  await signedIn.getByRole("tab", { name: "Devices" }).click();
  await expect(signedIn.getByRole("button", { name: "Show a code" })).toBeVisible();
  await signedIn.evaluate((c) => (window as unknown as { smaltinoScanQr(code: number[]): void }).smaltinoScanQr(c.split(",").map(Number)), code);
  const linking = signedIn.getByRole("dialog", { name: "Link a new device" });
  const digits = (await linking.locator(".check-code").innerText()).trim();
  expect(digits).toMatch(/^\d\d$/);
  await fresh.getByLabel("The two digits the other device shows").fill(digits);
  await fresh.getByRole("button", { name: "Continue" }).click();

  // The server's page, in a tab of its own: signed in there, then allowed.
  const [approving] = await Promise.all([signedIn.context().waitForEvent("page"), linking.getByRole("button", { name: "Open the page to approve" }).click()]);
  await approving.locator('input[name="username"]').fill(ada.name);
  await approving.locator('input[name="password"]').fill(ada.password);
  await approving.locator('input[name="password"]').press("Enter");
  // The new browser shows the code that page shows, however it groups it: that is how the
  // user knows it is this one being let in.
  const approval = (await fresh.locator(".approval-code").innerText()).trim();
  expect(approval).toMatch(/^\S{4,}$/);
  await expect(approving.locator("body")).toContainText(new RegExp(approval.replace(/[-\s]/g, "").split("").join("[-\\s]?")));
  await approving.getByRole("button", { name: "Allow" }).click();

  await expect(linking).toContainText("The new device is signed in, and verified.");
  await expect(fresh.getByTitle("Account", { exact: true })).toBeVisible();
  // Verified by what it was handed: nothing asks to confirm it is you.
  await expect(fresh.getByText("Confirm it is you to read your message history on this device.")).toHaveCount(0);
});

// An emoji added from the emoji themselves: a picture, a name to write it by, for oneself
// in every room, as an emoji only (so not among the stickers).
test("an emoji of one's own is added from the emoji", async ({ browser }) => {
  const run = runId();
  const ina = await register(`ina${run}`);
  const a = await openPage(browser);
  await signIn(a, ina);
  await startNew(a, "New room");
  await a.getByLabel("Room name").fill(`Emoji ${run}`);
  await a.getByRole("button", { name: "Create room" }).click();
  await expect(composer(a)).toBeEnabled();
  await a.getByRole("button", { name: "Emoji", exact: true }).click();
  const picker = a.getByRole("dialog", { name: "Emoji, GIFs and stickers" });
  await picker.getByRole("tab", { name: "Emoji" }).click();
  await picker.getByRole("button", { name: "Add emoji", exact: true }).click();
  const adding = a.getByRole("dialog", { name: "Add emoji" });
  await adding.getByLabel("Picture").setInputFiles(PICTURE);
  // Named after the file at first; what is typed is made into a name that can be written.
  await expect(adding.getByLabel("Name")).toHaveValue("picture");
  await adding.getByLabel("Name").fill("Glaze Kiln");
  await expect(adding).toContainText("Written as :glaze_kiln:");
  // The room's pack is there for who made the room; one's own is chosen.
  await expect(adding.getByRole("radio", { name: "Everyone in this room" })).toBeEnabled();
  await adding.getByRole("radio", { name: "Me, in every room" }).check();
  await adding.getByRole("radio", { name: "An emoji", exact: true }).check();
  await adding.getByRole("button", { name: "Add" }).click();
  await expect(adding).toHaveCount(0);
  await expect(picker.getByRole("button", { name: ":glaze_kiln:" }).locator("img")).toBeVisible();
  await picker.getByRole("button", { name: ":glaze_kiln:" }).click();
  await expect(composer(a)).toHaveValue(":glaze_kiln:");
  // An emoji only: not among the stickers.
  await picker.getByRole("tab", { name: "Stickers", exact: true }).click();
  await expect(picker.getByRole("group", { name: "My stickers" })).toBeVisible();
  await expect(picker.getByRole("button", { name: /Send sticker: glaze_kiln/ })).toHaveCount(0);
});

// A photo larger than 2048 pixels goes smaller, saved again as JPEG, unless that is
// switched off; then it goes as it is.
test("photos are sent smaller, unless switched off", async ({ browser }) => {
  const run = runId();
  const dora = await register(`dora${run}`);
  const a = await openPage(browser);
  await signIn(a, dora);
  await startNew(a, "New room");
  await a.getByLabel("Room name").fill(`Photos ${run}`);
  await a.getByRole("button", { name: "Create room" }).click();
  await expect(composer(a)).toBeEnabled();
  // A photo of 3000 by 2000, made here.
  const photo = Buffer.from(
    await a.evaluate(async () => {
      const canvas = document.createElement("canvas");
      canvas.width = 3000;
      canvas.height = 2000;
      const ctx = canvas.getContext("2d")!;
      ctx.fillStyle = "#3a6";
      ctx.fillRect(0, 0, 3000, 2000);
      ctx.fillStyle = "#c33";
      ctx.fillRect(500, 500, 1000, 600);
      const blob = await new Promise<Blob>((done) => canvas.toBlob((b) => done(b!), "image/jpeg", 0.9));
      return btoa(String.fromCharCode(...new Uint8Array(await blob.arrayBuffer())));
    }),
    "base64",
  );
  /** The picture as the viewer shows it in the end: first its thumbnail (800 wide), then the whole. */
  const shownAs = async (name: string, size: [number, number]) => {
    await messages(a).getByRole("button", { name: `Show picture: ${name}` }).last().click();
    const viewer = a.getByRole("dialog", { name });
    const large = viewer.getByRole("img", { name });
    await expect.poll(() => large.evaluate((img: HTMLImageElement) => [img.naturalWidth, img.naturalHeight])).toEqual(size);
    await a.keyboard.press("Escape");
    await expect(viewer).toHaveCount(0);
  };
  await a.locator('.composer input[type="file"]').setInputFiles({ name: "field.jpeg", mimeType: "image/jpeg", buffer: photo });
  await composer(a).press("Enter");
  await shownAs("field.jpeg", [2048, 1365]);

  await a.getByTitle("Account", { exact: true }).click();
  await a.getByRole("tab", { name: "Settings" }).click();
  const smaller = a.getByRole("switch", { name: "Send pictures smaller" });
  await expect(smaller).toBeChecked();
  await smaller.click();
  await expect(smaller).not.toBeChecked();
  await a.getByRole("button", { name: "Close" }).click();
  await row(a, `Photos ${run}`).click();
  await a.locator('.composer input[type="file"]').setInputFiles({ name: "field.jpeg", mimeType: "image/jpeg", buffer: photo });
  await composer(a).press("Enter");
  await expect(messages(a).getByRole("button", { name: "Show picture: field.jpeg" })).toHaveCount(2);
  await shownAs("field.jpeg", [3000, 2000]);
});

/** Runs ffmpeg or ffprobe (which the tests of videos need) and gives what it wrote. */
function ffmpeg(tool: "ffmpeg" | "ffprobe", args: string[]): string {
  const result = spawnSync(tool, ["-v", "error", ...args], { encoding: "utf8" });
  if (result.error || result.status !== 0) throw new Error(`${tool} failed: ${result.error?.message ?? result.stderr}`);
  return result.stdout;
}

/** Two seconds of a test picture with a tone, `size` as it is coded, made into `path`; `codecs` say how. */
function makeVideo(path: string, size: string, codecs: string[]): void {
  const picture = `testsrc2=size=${size}:rate=30:duration=2`;
  const tone = "sine=frequency=440:sample_rate=48000:duration=2";
  ffmpeg("ffmpeg", ["-y", "-f", "lavfi", "-i", picture, "-f", "lavfi", "-i", tone, "-ac", "2", ...codecs, path]);
}

type Stream = { codec_type: string; codec_name: string; width?: number; height?: number; side_data_list?: { rotation?: number }[] };

/** What ffprobe says of a video file's streams. */
function streamsOf(path: string): Stream[] {
  return (JSON.parse(ffmpeg("ffprobe", ["-show_streams", "-of", "json", path])) as { streams: Stream[] }).streams;
}

// A video larger than 720p goes as 720p, where pictures go smaller: H.264 in an MP4 file,
// upright, its sound with it, and with its new size, length and a picture of it in the
// message. Switched off, it goes as it is. (As on Android, by the browser's own encoders;
// where a browser has none for H.264 it goes as it is all the same.)
test("videos larger than 720p are sent as 720p, unless switched off", async ({ browser }, testInfo) => {
  test.setTimeout(150_000);
  const run = runId();
  const vera = await register(`vera${run}`);
  const token = await apiToken(vera);
  const roomName = `Clips ${run}`;
  const roomId = await createPlainRoom(token, roomName);
  // As a camera makes them: wide, H.264 and AAC in MP4; upright, a phone's video turned by a
  // note in its MOV file; and a screen's recording, VP8 and Opus in WebM.
  const wide = testInfo.outputPath("wide.mp4");
  makeVideo(wide, "1920x1080", ["-c:v", "libx264", "-preset", "veryfast", "-crf", "32", "-pix_fmt", "yuv420p", "-c:a", "aac", "-b:a", "96k"]);
  const upright = testInfo.outputPath("upright.mov");
  ffmpeg("ffmpeg", ["-y", "-display_rotation:v", "90", "-i", wide, "-c", "copy", upright]);
  const screen = testInfo.outputPath("screen.webm");
  makeVideo(screen, "1920x1080", ["-c:v", "libvpx", "-deadline", "realtime", "-cpu-used", "8", "-b:v", "1M", "-c:a", "libopus"]);

  const a = await openPage(browser);
  await signIn(a, vera);
  await row(a, roomName).click();
  await expect(composer(a)).toBeEnabled();
  const can = await a.evaluate(async () => {
    const encodes = async (check: () => Promise<{ supported?: boolean }>) => (await check().catch(() => ({ supported: false }))).supported === true;
    return {
      h264: typeof VideoEncoder !== "undefined" && (await encodes(() => VideoEncoder.isConfigSupported({ codec: "avc1.42e01f", width: 1280, height: 720 }))),
      aac: typeof AudioEncoder !== "undefined" && (await encodes(() => AudioEncoder.isConfigSupported({ codec: "mp4a.40.2", sampleRate: 48000, numberOfChannels: 2 }))),
    };
  });
  // While it is being made, the box says so (as on Android); it may be quick about it.
  await a.evaluate(() => {
    const seen = window as unknown as { gettingReady?: boolean };
    new MutationObserver(() => {
      if (document.querySelector(".composer .preparing")?.textContent === "Getting the file ready…") seen.gettingReady = true;
    }).observe(document.body, { subtree: true, childList: true });
  });
  const send = async (path: string, name: string) => {
    await a.locator('.composer input[type="file"]').setInputFiles(path);
    await expect(a.getByRole("list", { name: "Files to send" })).toContainText(basename(path));
    await a.getByRole("button", { name: "Send", exact: true }).click();
    const play = messages(a).getByRole("button", { name: `Play video: ${name}` }).last();
    await expect(play).toContainText("0:02", { timeout: 60_000 });
    await expect(play.locator("img.poster")).toBeVisible();
  };
  /** The `count`th video in the room as the server holds it, and its file as ffprobe reads it. */
  const arrived = async (count: number) => {
    let video: { body: string; url: string; info: Record<string, unknown> } | undefined;
    await expect
      .poll(async () => {
        const videos = (await rawEvents(token, roomId)).filter((e) => e.content.msgtype === "m.video");
        video = videos[0]?.content as typeof video;
        return videos.length;
      })
      .toBe(count);
    const bytes = await downloadMedia(token, video!.url);
    const path = testInfo.outputPath(`arrived-${runId()}`);
    writeFileSync(path, bytes);
    return { event: video!, bytes, streams: streamsOf(path) };
  };

  for (const [index, [path, name, width, height]] of (
    [
      [wide, "wide.mp4", 1280, 720],
      [upright, "upright.mp4", 720, 1280],
      [screen, "screen.mp4", 1280, 720],
    ] as const
  ).entries()) {
    await send(path, can.h264 ? name : basename(path));
    const { event, bytes, streams } = await arrived(index + 1);
    if (!can.h264) {
      expect(bytes.equals(readFileSync(path))).toBe(true);
      continue;
    }
    expect(event.body).toBe(name);
    expect(event.info).toMatchObject({ mimetype: "video/mp4", w: width, h: height, size: bytes.length });
    expect(event.info.duration).toBeGreaterThan(1800);
    expect(event.info.duration).toBeLessThan(2200);
    expect(event.info.thumbnail_url ?? event.info.thumbnail_file).toBeTruthy();
    const [picture, sound] = [streams.find((s) => s.codec_type === "video"), streams.find((s) => s.codec_type === "audio")];
    // Upright in its pictures: nothing in the file asks for it to be turned.
    expect(picture).toMatchObject({ codec_name: "h264", width, height });
    expect(picture?.side_data_list?.some((data) => data.rotation)).toBeFalsy();
    // AAC stays AAC, copied; other sound becomes AAC, or Opus where the browser has no AAC
    // encoder (Chromium and Firefox on Linux).
    expect(sound?.codec_name).toBe(name === "screen.mp4" && !can.aac ? "opus" : "aac");
  }
  if (can.h264) expect(await a.evaluate(() => (window as unknown as { gettingReady?: boolean }).gettingReady)).toBe(true);

  // Switched off, the video goes as it is.
  await a.getByTitle("Account", { exact: true }).click();
  await a.getByRole("tab", { name: "Settings" }).click();
  const smaller = a.getByRole("switch", { name: "Send pictures smaller" });
  await expect(smaller).toBeChecked();
  if (can.h264) await expect(a.locator(".send-smaller")).toContainText("Videos larger than 720p go as 720p.");
  await smaller.click();
  await expect(smaller).not.toBeChecked();
  await a.getByRole("button", { name: "Close" }).click();
  await row(a, roomName).click();
  await send(wide, "wide.mp4");
  await expect(messages(a).getByRole("button", { name: "Play video: wide.mp4" })).toHaveCount(2);
  const { event, bytes } = await arrived(4);
  expect(bytes.equals(readFileSync(wide))).toBe(true);
  expect(event.info).toMatchObject({ mimetype: "video/mp4", w: 1920, h: 1080, size: bytes.length });
});

/**
 * A second of video, 64 by 48 pixels, in one colour: its picture coded in H.264 at ten frames
 * a second, its sound (a tone) in AAC, in one channel at 48 kHz, in an MP4 file (made with
 * ffmpeg: libx264, baseline; aac, 8 kb/s). The one iOS's MediaTests sends.
 */
const GLAZE_FILM = Buffer.from(
  "AAAAIGZ0eXBpc29tAAACAGlzb21pc28yYXZjMW1wNDEAAAa1bW9vdgAAAGxtdmhkAAAAAAAAAAAAAAAAAAAD6AAAA+gAAQAAAQAAAAAAAAAAAAAAAAEAAAAAAAAAAAAAAAAAAAABAAAAAAAAAAAAAAAAAABAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAwAAApt0cmFrAAAAXHRraGQAAAADAAAAAAAAAAAAAAABAAAAAAAAA+gAAAAAAAAAAAAAAAAAAAAAAAEAAAAAAAAAAAAAAAAAAAABAAAAAAAAAAAAAAAAAABAAAAAAEAAAAAwAAAAAAAkZWR0cwAAABxlbHN0AAAAAAAAAAEAAAPoAAAAAAABAAAAAAITbWRpYQAAACBtZGhkAAAAAAAAAAAAAAAAAAAoAAAAKABVxAAAAAAALWhkbHIAAAAAAAAAAHZpZGUAAAAAAAAAAAAAAABWaWRlb0hhbmRsZXIAAAABvm1pbmYAAAAUdm1oZAAAAAEAAAAAAAAAAAAAACRkaW5mAAAAHGRyZWYAAAAAAAAAAQAAAAx1cmwgAAAAAQAAAX5zdGJsAAAAunN0c2QAAAAAAAAAAQAAAKphdmMxAAAAAAAAAAEAAAAAAAAAAAAAAAAAAAAAAEAAMABIAAAASAAAAAAAAAABDExhdmMgbGlieDI2NAAAAAAAAAAAAAAAAAAAAAAAAAAAGP//AAAAMGF2Y0MBQsAK/+EAF2dCwAqmERHsBEAAAAMAQAAABQPEiYRgAQAGaMhCATSyAAAAEHBhc3AAAAABAAAAAQAAABRidHJ0AAAAAAAAA7AAAAAAAAAAGHN0dHMAAAAAAAAAAQAAAAoAAAQAAAAAFHN0c3MAAAAAAAAAAQAAAAEAAAAcc3RzYwAAAAAAAAABAAAAAQAAAAEAAAABAAAAPHN0c3oAAAAAAAAAAAAAAAoAAAAaAAAACgAAAAoAAAAKAAAACgAAAAoAAAAKAAAACgAAAAsAAAALAAAAOHN0Y28AAAAAAAAACgAABxAAAAgVAAAI7QAACdMAAAqJAAALZAAADDwAAAzxAAANzQAADq8AAANpdHJhawAAAFx0a2hkAAAAAwAAAAAAAAAAAAAAAgAAAAAAAAPoAAAAAAAAAAAAAAABAQAAAAABAAAAAAAAAAAAAAAAAAAAAQAAAAAAAAAAAAAAAAAAQAAAAAAAAAAAAAAAAAAAJGVkdHMAAAAcZWxzdAAAAAAAAAABAAAD6AAABAAAAQAAAAAC4W1kaWEAAAAgbWRoZAAAAAAAAAAAAAAAAAAAu4AAAL+AVcQAAAAAAC1oZGxyAAAAAAAAAABzb3VuAAAAAAAAAAAAAAAAU291bmRIYW5kbGVyAAAAAoxtaW5mAAAAEHNtaGQAAAAAAAAAAAAAACRkaW5mAAAAHGRyZWYAAAAAAAAAAQAAAAx1cmwgAAAAAQAAAlBzdGJsAAAAfnN0c2QAAAAAAAAAAQAAAG5tcDRhAAAAAAAAAAEAAAAAAAAAAAABABAAAAAAu4AAAAAAADZlc2RzAAAAAAOAgIAlAAIABICAgBdAFQAAAAAAPtgAAD7YBYCAgAURiFblAAaAgIABAgAAABRidHJ0AAAAAAAAPtgAAD7YAAAAIHN0dHMAAAAAAAAAAgAAAC8AAAQAAAAAAQAAA4AAAABkc3RzYwAAAAAAAAAHAAAAAQAAAAEAAAABAAAAAgAAAAUAAAABAAAABQAAAAQAAAABAAAABgAAAAUAAAABAAAACAAAAAQAAAABAAAACQAAAAUAAAABAAAACwAAAAQAAAABAAAA1HN0c3oAAAAAAAAAAAAAADAAAAArAAAASQAAACkAAAApAAAAJwAAACkAAAAoAAAALwAAACcAAAAoAAAAKAAAADIAAAAwAAAAKgAAACcAAAApAAAAMQAAACYAAAAoAAAALQAAACgAAAAoAAAAMgAAACgAAAAnAAAALwAAACcAAAApAAAAKAAAACcAAAAoAAAAKQAAADEAAAApAAAALgAAACcAAAAuAAAAKQAAACYAAAAqAAAAKQAAADEAAAAsAAAAJwAAACkAAAAuAAAAKQAAACcAAAA8c3RjbwAAAAAAAAALAAAG5QAAByoAAAgfAAAI9wAACd0AAAqTAAALbgAADEYAAAz7AAAN2AAADroAAAAac2dwZAEAAAByb2xsAAAAAgAAAAH//wAAABxzYmdwAAAAAHJvbGwAAAABAAAAMAAAAAEAAAA9dWR0YQAAADVtZXRhAAAAAAAAACFoZGxyAAAAAAAAAABtZGlyYXBwbAAAAAAAAAAAAAAAAAhpbHN0AAAACGZyZWUAAAiEbWRhdAFQSgqKrv549uNatqXcl2Pp9PonApppsvGqoTTTFFVVVlmmii48ePyy5eAAAAAWZYiCB/iIoUAAvo4ABO+++uuuuuuuvAE8iNplkXZJwUafjz/Xx+/n9PX7+f9b/HlY9WPABj1Y8gB4j47gpTWWyz3Ci9/spFh2P5bL6560WLVJ/Nt0iEMTPlEyy56zgTwBOuoKjJ+39f16vjzq+pqaasH+DJfc+G2zD30AfGYDPoAyfAGf3A+M3AEIKgaO+f9f/r/5f6f8yrmqrW/bkK1ra3ijHVq1Q1Q1FUIVrVqxVqQcAQoqBo33/f/6/7f9f+ZUurcUqh/LLatbwhsts2T2RjYjb1pkbWFOAQwqBo55/p/9f5/+3+mVd1wV13Y30pKk8NN+/fvpei/tvSlN6l7rEa8AAAAGQZocD/GwAQoqBo57/t/+38//f/OLkszrmhKUqSvHpr169cpTn6fTMknLXJOZLgEGKgaO+/7//X/f/n/e6k4pLq9tCMjY/hGx8CFrWrWcIW2bNl21ZGMUfUdovUbeAQoqBo55/1/+v/l/n/a6kkdePPfA1Vra33jHVq1NSEFUK6qiqoxcAQwqBo3z/f/6fz/5/84vL4Xkcjxyliz3hCWv+Xjmk1zn01nBKUliXAEMKgaOef7f/t+//4/6ZVtOK31uClKSpOdN+/eve997fSiyl1Ml0LcAAAAGQZoqA/xsAQIqCo8d/3/+v+P/b/mEtqs4ymhGR8PgjZIABMkmDqjG/ffyZEx5AQjEg8GJJK1AH4ABCioGjnv+//1/8v9P+ScVddc6ctCMjkDhGwDeFrWrXlCFtmxs2WjsI2itcpwui4ABDCoKjOf9f/r/n/y/5JrI45454Hy2PurYY2XLFFlimOhAKKZCiBBABJ4BDCoGjnn+n/1/n/8f8ZU1Gqq8sSlKkr3lr1znKc9aeuMpWElZoU4BCCoGjvn/X/8P3/+f81FdWnfGQUpSWKcIU3712/y+Wl6fh5bXuouRcAAAAAZBmjsD/GwBBioKjvv/j/9v+v+/+11a5qqty0IyMScEbAJAIQha4TGiiiiiCIokRRBCEMBIWwBPAQoqBo55/1/+v/f/b/eJJaRux/K1q10QhbZGPqj0tFGMbckRYW4BDCoGjff9P/2/f/5/2xF6a51mDfSmXbOPbfv3rlN9b4N+nfWFBcpwAQoqBo75/t/+38//j/jcaS5hTQjI6A4RsE/BKUqSveUtetKU5a5zlrWnMVEuAAAABkGaSQD/GwECKgmid47/v//F/n/y/3upqrkmwLwwkQwiooMavpw6Yti0bLqFy3ABCioJ4lc9/3/+v/l/p/zDS5W+qwIQha5TGiiKKKKKKKKIoKtSpUpwAQwqEWKWc/6//t/j/2/60iS+PGubaEZGJGCN8/DgmGGKPNShJUJXsRtabDwwpxdFiLgBDCoGjnn+3/7fv/+P+mDi17rVClKSpOdN+/fe6+/fSnu338q5SwlwAQYqBo77/v/9P5/8/9pJlzqsUEpS25bxjr9P5SmlJP0pV1zmJzQcAAAABkGaWUD/GwEIKgaOe/9f/r/5f5/2uraarLRoRkfgYI3zwQta1a+GELR2bNi0bNlo2WiirZGnAQoqBo33/f/6/7/8/7yLriOeKofzrW1pxjq1aoXQQhq86tWAaRLgAQwqBo55/p/9f5/+/+2VcurTOMGuUqSvCWvXrlKc8M5y+CVrTFroW4ABCioGjvn+3/7fz/9v88yXV6resoUpSVJ5qUvffTfRvb7qWvdRa5TgAQQqBo77/6f/T/b/r/zKly4qArWtrXjGurUnCsIZtSHXWgVnVHPwAAAABkGaaYD/GwEKKgaOef9f/r/5f6f8wl3LpMGy1q1+MIW2bLbEUdmxaPK+FK0xl4ABDCoJ4lb5/v/9P5/8/+uJXEXtkGyc7uDDV/Lm5lKHGHYJ1YF9NxUU4AEMKgaOef7f/t+//4/55kqXeueu9NCMjgDBG+eCEpSpK95S165zSJznOdmvXmJzjXgBBCoJ4ld9/3/+v+P/P/ayXLZKoHOeR9hF0dH6XQdoy1/qf8FkRksS4AAAAAZBmnnA/xsBCioGjnn/X/6/+X+n+9pNVc54baEZH75CN8AkK1ra26MdWrVBDUq1KwqugsQcAQoqCWKW+f7//xf7f9/9rq4u2WofTc6+hRE6ajWjGLhacZJzGsU4AQwqBo55/t/+38//j/jDWcVrL3poRkYk8I3wfwpSkqTw03796l6N5dTeUoXvFwEIKgqO+/6f/X+f/n/fBwk358aCUpwdUaB5jzGBlzzEvMSGYsQEBlyeAQYqBo77/4//b/r/v/ySW0rWbFrWrXDCGyMY+wtG1rLLTpG1xTgAAAAHQZqIgDvGwAEKKgqOef7//xf9/9v+SL1K5+MwcUIWu4xooooogRRFEgkICsoQ1yARwAEMKgaN9/0//b9//X/nCr4q868UNcpYs94S169c5pS8fjTlZaU4rTJcAQoqBo75/t/+37//p/jcknGa51e2hGReQQjZHIKlKSpOdN999KXvTf5aXvewoWQpwAEAKgqPXf9//4v8/+X+2qmqua71zwJJJMHVGNIRRd37CIhyZFc8AJAgMS/wAQoqBo57/v/9f/L/T/ezRok2LWtWvKENmzYjs2WtbYiZCNq+xGXAAAAAB0GamJA3xsABDCoKjOf7//X/T/y/3iRwm+uw+T77uDDG48flFEJgRcVPlUoEcKUCHAEMKgaOe/6f/t+//4/6bkXqrzW40IyPiMEbJH4SlKkr3lKevXMlr16561iRYU4BMCoKiq3/9f3/34mru7tckETy5H2EwyomUKiZQqJ6hUT1E6HqFRPDgAFWKgqKrPnr21d3q5cklidbyM5KoZFOHop6HkT0PInW8idbyOZb3A==",
  "base64",
);

// A picture and a video someone sent each tell their details, from "Details" among what can
// be done with the message (a right click, or "More"), as on iOS: who sent it and when, its
// file name, kind, size, width and height; the video also its length and how its picture and
// sound are coded, as the browser reads its file. In the words and order of Android's (the
// "i" on its viewer's bar) and iOS's. The video goes without its width, height and length, as
// some apps send one: those are read from its file as well. The picture's viewer says of it
// what its message's details say.
test("a picture and a video tell their details", async ({ browser }) => {
  const run = runId();
  const kai = await register(`kai${run}`);
  const noa = await register(`noa${run}`);
  const token = await apiToken(kai);
  const roomId = await createPlainRoom(token, `Glazes ${run}`, [noa]);
  await sendRaw(token, roomId, { msgtype: "m.text", body: "the new celadon" });
  const upload = async (bytes: Buffer, name: string, mime: string) => {
    const uploaded = await fetch(`${LAB}/_matrix/media/v3/upload?filename=${name}`, {
      method: "POST",
      headers: { authorization: `Bearer ${token}`, "content-type": mime },
      body: new Uint8Array(bytes),
    });
    expect(uploaded.ok).toBe(true);
    return ((await uploaded.json()) as { content_uri: string }).content_uri;
  };
  const still = readFileSync(PICTURE);
  const pictureId = await sendRaw(token, roomId, {
    msgtype: "m.image",
    body: "celadon.png",
    url: await upload(still, "celadon.png", "image/png"),
    info: { mimetype: "image/png", size: still.length, w: 64, h: 48 },
  });
  const videoId = await sendRaw(token, roomId, {
    msgtype: "m.video",
    body: "glaze.mp4",
    url: await upload(GLAZE_FILM, "glaze.mp4", "video/mp4"),
    info: { mimetype: "video/mp4", size: GLAZE_FILM.length },
  });
  const events = (await rawEvents(token, roomId)) as unknown as { event_id: string; origin_server_ts: number }[];

  const a = await openPage(browser);
  await signIn(a, noa);
  await expandSection(a, "Invites");
  await row(a, /Invitation from/).click();
  await a.getByRole("button", { name: "Accept" }).click();
  await expect(messages(a).getByText("the new celadon")).toBeVisible();
  /** When a message was sent, as the server has it, in the words the page has for a time in full. */
  const sent = (eventId: string) =>
    a.evaluate(
      (at) => new Date(at).toLocaleString(undefined, { dateStyle: "long", timeStyle: "short" }),
      events.find((event) => event.event_id === eventId)!.origin_server_ts,
    );
  /** That the details are `lines`, what each is and its value, in this order, and no others. */
  const shows = async (where: Locator, lines: [string, string][]) => {
    await expect(where.getByRole("term")).toHaveText(lines.map(([what]) => what));
    await expect(where.getByRole("definition")).toHaveText(lines.map(([, value]) => value));
  };
  const menu = a.getByRole("menu", { name: "Message actions" });
  const details = a.getByRole("dialog", { name: "Details" });

  // The picture's: a right click, then Details, last of what leaves it as it is.
  const picture = messages(a).getByRole("button", { name: "Show picture: celadon.png" });
  await expect(picture.locator("img")).toBeVisible();
  await picture.click({ button: "right" });
  await expect(menu).toBeVisible();
  const offered = await menu.getByRole("menuitem").allTextContents();
  expect(offered.slice(offered.indexOf("Details"))).toEqual(["Details", "Report"]);
  if (process.env.SHOTS) await a.screenshot({ path: "../.lab/shots/media-details-menu.png" });
  await menu.getByRole("menuitem", { name: "Details" }).click();
  const pictureLines: [string, string][] = [
    ["Sent by", kai.name],
    ["Sent", await sent(pictureId)],
    ["File name", "celadon.png"],
    ["Type", "image/png"],
    ["Size", `${still.length} bytes`],
    ["Resolution", "64 × 48"],
  ];
  await shows(details, pictureLines);
  if (process.env.SHOTS) await a.screenshot({ path: "../.lab/shots/media-details-picture.png" });
  await details.getByRole("button", { name: "Close" }).click();
  await expect(details).toHaveCount(0);
  // Its viewer says the same, from Details on its bar.
  await picture.click();
  const viewer = a.getByRole("dialog", { name: "celadon.png" });
  await viewer.getByRole("button", { name: "Details" }).click();
  await shows(viewer.getByRole("region", { name: "Details" }), pictureLines);
  await a.keyboard.press("Escape");
  await expect(viewer).toHaveCount(0);

  // The video's: its length too, and how it is coded, once its file is read; its width and
  // height from the file, as its message does not say them.
  const video = messages(a).getByRole("button", { name: "Play video: glaze.mp4" });
  const videoLines: [string, string][] = [
    ["Sent by", kai.name],
    ["Sent", await sent(videoId)],
    ["File name", "glaze.mp4"],
    ["Type", "video/mp4"],
    ["Size", `${(GLAZE_FILM.length / 1000).toFixed(1)} kB`],
    ["Resolution", "64 × 48"],
    ["Length", "0:01"],
    ["Video coding", "H.264 (video/avc), 10 frames a second"],
    ["Sound coding", "AAC (audio/mp4a-latm), mono, 48.0 kHz"],
  ];
  for (const look of ["light", "dark"] as const) {
    await a.emulateMedia({ colorScheme: look });
    await video.click({ button: "right" });
    await menu.getByRole("menuitem", { name: "Details" }).click();
    await shows(details, videoLines);
    await expect(details.getByRole("status")).toHaveCount(0);
    if (process.env.SHOTS) await a.screenshot({ path: `../.lab/shots/media-details-video-${look}.png` });
    await details.getByRole("button", { name: "Close" }).click();
    await expect(details).toHaveCount(0);
  }
});

// Developer mode, switched on in the settings (off until then): "View source" among what can
// be done with a message shows the event as the server sent it (encrypted) and decrypted,
// each to copy; "Developer tools" in a room's info shows its ID, version and creator, its
// state by kind and state key, and the account data, each opening its JSON. Nothing is sent.
test("developer mode shows what a message and a room are made of", async ({ browser }) => {
  const run = runId();
  const kai = await register(`kai${run}`);
  const noa = await register(`noa${run}`);
  const roomId = await createEncryptedRoom(await apiToken(kai), `Sources ${run}`, [noa]);
  // Account data of noa's, kept by the server before she signs in here: her first sync brings it.
  await setAccountData(await apiToken(noa), noa.userId, "net.oele.test.web", { set: "before" });

  const a = await openPage(browser);
  await allowClipboard(a);
  await signIn(a, noa);
  await expandSection(a, "Invites");
  await row(a, /Invitation from/).click();
  await a.getByRole("button", { name: "Accept" }).click();
  const words = "made of json";
  await say(a, words);
  const message = messages(a).getByText(words);
  await expect(message).toBeVisible();
  const menu = a.getByRole("menu", { name: "Message actions" });
  // Not offered until developer mode is on.
  await expect(async () => {
    await message.click({ button: "right" });
    await expect(menu.getByRole("menuitem", { name: "Copy link to message" })).toBeVisible({ timeout: 1_000 });
  }).toPass();
  await expect(menu.getByRole("menuitem", { name: "View source" })).toHaveCount(0);
  await a.keyboard.press("Escape");
  await expect(menu).toHaveCount(0);
  await expect(a.locator(".room > header .title-button")).toBeVisible();
  let info = await roomInfo(a);
  await expect(info.getByRole("button", { name: "Developer tools" })).toHaveCount(0);
  await info.getByRole("button", { name: "Close" }).click();

  await a.getByTitle("Account", { exact: true }).click();
  await a.getByRole("tab", { name: "Settings" }).click();
  const developer = a.getByRole("switch", { name: "Developer mode" });
  await expect(developer).not.toBeChecked();
  await developer.scrollIntoViewIfNeeded();
  await themedShots(a, "devtools-setting");
  await developer.setChecked(true);
  await a.getByRole("button", { name: "Close" }).click();

  // The message's source: its IDs, then as the server sent it and decrypted.
  await message.click({ button: "right" });
  await menu.getByRole("menuitem", { name: "View source" }).click();
  const source = a.getByRole("dialog", { name: "View source" });
  await expect(source.getByRole("term")).toHaveText(["Event ID", "Sender", "Room ID"]);
  await expect(source.getByRole("definition")).toHaveText([/^\$/, noa.userId, roomId]);
  const original = source.getByRole("region", { name: "As the server sent it" });
  await expect(original.locator("pre")).toContainText('"type": "m.room.encrypted"');
  await expect(original.locator("pre")).toContainText('"ciphertext"');
  await expect(original.locator("pre")).not.toContainText(words);
  const decrypted = source.getByRole("region", { name: "Decrypted" });
  await expect(decrypted.locator("pre")).toContainText('"type": "m.room.message"');
  await expect(decrypted.locator("pre")).toContainText(`"body": "${words}"`);
  await themedShots(a, "devtools-source");
  await decrypted.getByRole("button", { name: "Copy" }).click();
  await expect(decrypted.getByRole("button", { name: "Copied" })).toBeVisible();
  const copied = JSON.parse(await a.evaluate(() => navigator.clipboard.readText())) as { event_id: string; content: { body: string } };
  expect(copied.content.body).toBe(words);
  expect(copied.event_id).toBe(await source.getByRole("definition").first().textContent());
  await source.getByRole("button", { name: "Close" }).click();
  await expect(source).toHaveCount(0);

  // The room's developer tools.
  info = await roomInfo(a);
  await info.getByRole("button", { name: "Developer tools" }).click();
  const tools = a.getByRole("complementary", { name: "Developer tools" });
  await expect(tools.getByRole("term")).toHaveText(["Room ID", "Room version", "Creator"]);
  await expect(tools.getByRole("definition")).toHaveText([roomId, /^\w+$/, kai.userId]);
  const state = tools.getByRole("navigation", { name: "Room state" });
  for (const kind of ["m.room.create", "m.room.encryption", "m.room.member", "m.room.name", "m.room.power_levels"]) {
    await expect(state.getByRole("button", { name: new RegExp(`^${kind.replaceAll(".", "\\.")}`) })).toBeVisible();
  }
  await expect(state.getByRole("button", { name: /^m\.room\.member/ })).toContainText("2 events");
  await themedShots(a, "devtools-room");
  // A kind of one event opens its JSON at once; one of several, their state keys first.
  await state.getByRole("button", { name: /^m\.room\.encryption/ }).click();
  const encryption = a.getByRole("dialog", { name: "m.room.encryption" });
  await expect(encryption.locator("pre")).toContainText('"algorithm": "m.megolm.v1.aes-sha2"');
  await encryption.getByRole("button", { name: "Copy" }).click();
  await expect(encryption.getByRole("button", { name: "Copied" })).toBeVisible();
  expect(JSON.parse(await a.evaluate(() => navigator.clipboard.readText()))).toMatchObject({ type: "m.room.encryption", state_key: "" });
  await encryption.getByRole("button", { name: "Close" }).click();
  await state.getByRole("button", { name: /^m\.room\.member/ }).click();
  const members = a.getByRole("dialog", { name: "m.room.member" });
  await expect(members.getByRole("button")).toContainText([kai.userId, noa.userId].sort());
  await members.getByRole("button", { name: noa.userId }).click();
  const noaMember = a.getByRole("dialog", { name: "m.room.member" }).filter({ has: a.locator("pre") });
  await expect(noaMember.getByRole("term")).toHaveText(["State key"]);
  await expect(noaMember.getByRole("definition")).toHaveText([noa.userId]);
  await expect(noaMember.locator("pre")).toContainText('"membership": "join"');
  await themedShots(a, "devtools-json");
  await noaMember.getByRole("button", { name: "Close" }).click();
  await members.getByRole("button", { name: "Close" }).click();
  // The account data: what the server had before, as sync brought it.
  const kept = tools.getByRole("navigation", { name: "Account data", exact: true });
  await kept.getByRole("button", { name: "net.oele.test.web" }).click();
  const web = a.getByRole("dialog", { name: "net.oele.test.web" });
  await expect(web.locator("pre")).toContainText('"set": "before"');
  await web.getByRole("button", { name: "Close" }).click();
  await expect(tools.getByRole("navigation", { name: "Account data in this room" })).toBeVisible();
});

// A picture in the room's pack is an emoji of the room's own too: offered first in the
// emoji, written as its name, sent as its picture, and reacted with.
test("the room's own emoji are written and reacted with", async ({ browser }) => {
  const run = runId();
  const coen = await register(`coen${run}`);
  const a = await openPage(browser);
  await signIn(a, coen);
  const roomName = `Emoji club ${run}`;
  await startNew(a, "New room");
  await a.getByLabel("Room name").fill(roomName);
  await a.getByRole("button", { name: "Create room" }).click();
  await expect(a.getByRole("heading", { name: roomName })).toBeVisible();
  await openStickers(a);
  const picker = a.getByRole("dialog", { name: "Stickers" });
  const chooser = a.waitForEvent("filechooser");
  await picker.getByRole("group", { name: roomName }).getByRole("button", { name: "Add", exact: true }).click();
  await (await chooser).setFiles(PICTURE);
  await expect(picker.getByRole("button", { name: "Send sticker: picture" })).toBeVisible();

  // In the emoji, the room's pack comes first, with a tab of its own.
  await picker.getByRole("tab", { name: "Emoji" }).click();
  const own = picker.getByRole("group", { name: roomName });
  await expect(own.getByRole("button", { name: ":picture:" }).locator("img")).toBeVisible();
  await expect(picker.getByRole("tablist", { name: "Groups of emoji" }).getByRole("tab").first()).toHaveAccessibleName(roomName);
  await own.getByRole("button", { name: ":picture:" }).click();
  await a.keyboard.press("Escape");
  await expect(composer(a)).toHaveValue(":picture:");
  await composer(a).press("End");
  await composer(a).pressSequentially(" fresh glaze");
  await composer(a).press("Enter");
  const sent = messages(a).locator("li.message").filter({ hasText: "fresh glaze" });
  const pictured = sent.locator('img[data-mxc][alt=":picture:"]');
  await expect(pictured).toBeVisible();
  await expect(pictured).toHaveAttribute("src", /^blob:/);

  // A reaction with it.
  await sent.locator(".text").first().hover();
  await sent.getByRole("button", { name: "React", exact: true }).click();
  await sent.getByRole("button", { name: "More reactions" }).click();
  const emoji = a.getByRole("dialog", { name: "Emoji" });
  await emoji.getByLabel("Search emoji").fill("pict");
  await emoji.getByRole("button", { name: ":picture:" }).click();
  await expect(emoji).toHaveCount(0);
  const reaction = sent.getByRole("button", { name: "Custom emoji, 1" });
  await expect(reaction.locator("img")).toBeVisible();
  // Who gave it: its tab shows its picture, named by its name; in "All" the picture is as
  // large as a person's, and its name is under the name of who gave it.
  await reaction.click({ button: "right" });
  const who = a.getByRole("dialog", { name: "Reactions" });
  const tab = who.getByRole("tab", { name: ":picture: 1" });
  await expect(tab.locator("img")).toBeVisible();
  const given = who.getByRole("tabpanel", { name: "All" }).getByRole("button");
  await expect(given).toHaveCount(1);
  await expect(given.locator(".list-row-supporting")).toHaveText(":picture:");
  await expect(given.locator(".list-row-emoji img")).toBeVisible();
  const drawn = (await given.locator(".list-row-emoji img").boundingBox())!;
  expect(Math.abs(drawn.width - 40), `the picture ${drawn.width} px wide`).toBeLessThan(1.01);
  expect(Math.abs(drawn.height - 40), `the picture ${drawn.height} px high`).toBeLessThan(1.01);
  await tab.click();
  await expect(who.getByRole("tabpanel", { name: ":picture:" }).getByRole("button").filter({ hasText: coen.userId })).toHaveCount(1);
  await who.getByRole("button", { name: "Close" }).click();
  await expect(who).toHaveCount(0);
});

// A pack of one's own goes along to every room, and the stickers that come with the app
// are put into it with one click.
test("one's own stickers: a picture added anywhere, and the pack that comes with the app", async ({ browser }) => {
  test.setTimeout(120_000);
  const run = runId();
  const yke = await register(`yks${run}`);
  const zoe = await register(`zos${run}`);
  const token = await apiToken(yke);
  const server = yke.userId.split(":").slice(1).join(":");
  await createPublicRoom(token, `Not hers ${run}`, `not-hers-${run}`, "A room that is not Zoe's to change");
  const z = await openPage(browser);
  await signIn(z, zoe);
  await startNew(z, "Join a room");
  await z.getByLabel("Room name or address").fill(`#not-hers-${run}:${server}`);
  await z.getByRole("button", { name: `Join #not-hers-${run}:${server}` }).click();
  await expect(z.locator(".room > header").getByRole("heading", { name: `Not hers ${run}` })).toBeVisible();

  // In a room that is not hers, her own pack is the one there is, and she may add to it.
  await openStickers(z);
  const picker = z.getByRole("dialog", { name: "Stickers" });
  const mine = picker.getByRole("group", { name: "My stickers" });
  await expect(picker.getByRole("group")).toHaveCount(1);
  const chooser = z.waitForEvent("filechooser");
  await mine.getByRole("button", { name: "Add", exact: true }).click();
  await (await chooser).setFiles(PICTURE);
  await expect(mine.getByRole("button", { name: "Send sticker: picture" })).toBeVisible();

  // The stickers that come with the app, with whom they are owed to; the offer is then gone.
  await mine.getByRole("button", { name: "Add the OpenMoji stickers" }).click();
  await expect(mine.getByRole("button", { name: /Send sticker/ })).toHaveCount(37, { timeout: 90_000 });
  await expect(mine.getByRole("button", { name: "Send sticker: Grinning face" }).locator("img")).toBeVisible();
  await expect(mine.getByText(/All emojis designed by OpenMoji .* CC BY-SA 4\.0/)).toBeVisible();
  await expect(mine.getByRole("button", { name: "Add the OpenMoji stickers" })).toHaveCount(0);

  await mine.getByRole("button", { name: "Send sticker: Thumbs up" }).click();
  await expect(picker).toHaveCount(0);
  await composer(z).press("Enter");
  await expect(messages(z).getByRole("button", { name: "Show picture: Thumbs up" })).toBeVisible();

  // One of her own is taken out again.
  await openStickers(z);
  await mine.getByRole("button", { name: "Take out of the pack: picture" }).click();
  await z.getByRole("alertdialog", { name: "Take this sticker out of the pack?" }).getByRole("button", { name: "Take out" }).click();
  await expect(mine.getByRole("button", { name: /Send sticker/ })).toHaveCount(36);
});

// GIFs from Giphy, where the build has a key for it: searched for, and the one chosen is
// fetched and sent as a picture. The test answers for Giphy.
test("a GIF is searched for at Giphy and sent as a picture", async ({ browser }) => {
  const run = runId();
  const gijs = await register(`gijs${run}`);
  const g = await openPage(browser);
  await g.addInitScript(() => localStorage.setItem("smaltino.giphy-key", "test-key"));
  const asked: URL[] = [];
  const cors = { "access-control-allow-origin": "*" };
  await g.context().route(/^https:\/\/api\.giphy\.com\//, (route) => {
    const url = new URL(route.request().url());
    asked.push(url);
    const sought = url.searchParams.get("q");
    const one = (id: string, title: string) => ({
      id,
      title,
      images: {
        fixed_height_small: { url: `https://media0.giphy.com/${id}/small.gif`, width: "150", height: "100" },
        downsized: { url: `https://media0.giphy.com/${id}/downsized.gif`, width: "480", height: "320" },
      },
    });
    return route.fulfill({ headers: cors, json: { data: sought === "nothing at all" ? [] : [one(sought ? "found" : "trending", sought ? "Cat Waving" : "Much Used")] } });
  });
  const fetched: string[] = [];
  await g.context().route(/^https:\/\/media0\.giphy\.com\//, (route) => {
    fetched.push(route.request().url());
    return route.fulfill({ headers: cors, contentType: "image/gif", path: PICTURE });
  });
  await signIn(g, gijs);
  await startNew(g, "New room");
  await g.getByLabel("Room name").fill(`Gifs ${run}`);
  await g.getByRole("button", { name: "Create room" }).click();
  await expect(composer(g)).toBeEnabled();

  // Nothing is asked of Giphy before its tab is opened: the picker opens on the emoji, the
  // first of its three tabs. The GIFs show what is much used; the stickers are one click on.
  await g.getByRole("button", { name: "Emoji", exact: true }).click();
  const picker = g.getByRole("dialog", { name: "Emoji, GIFs and stickers" });
  const tabs = picker.getByRole("tablist", { name: "Emoji, GIFs and stickers" }).getByRole("tab");
  await expect(tabs).toHaveCount(3);
  await expect(tabs.nth(0)).toHaveAccessibleName("Emoji");
  await expect(tabs.nth(1)).toHaveAccessibleName("GIFs");
  await expect(tabs.nth(2)).toHaveAccessibleName("Stickers");
  await expect(tabs.nth(0)).toHaveAttribute("aria-selected", "true");
  await expect(picker.getByRole("button", { name: "grinning face", exact: true })).toBeVisible();
  expect(asked).toHaveLength(0);
  await picker.getByRole("tab", { name: "GIFs" }).click();
  await expect(picker.getByRole("tab", { name: "GIFs" })).toHaveAttribute("aria-selected", "true");
  await expect(picker.getByRole("button", { name: "Send GIF: Much Used" })).toBeVisible();
  await picker.getByRole("tab", { name: "Stickers" }).click();
  await expect(picker.getByRole("button", { name: "Add", exact: true }).first()).toBeVisible();
  await picker.getByRole("tab", { name: "GIFs" }).click();
  await expect(picker.getByRole("button", { name: "Send GIF: Much Used" })).toBeVisible();
  await expect(picker.getByText("Powered by GIPHY")).toBeVisible();
  expect(asked[0]?.pathname).toBe("/v1/gifs/trending");
  expect(asked[0]?.searchParams.get("api_key")).toBe("test-key");
  expect(asked[0]?.searchParams.get("rating")).toBe("g");

  // A search, once the typing stops; what is not there is said to be not there.
  await picker.getByLabel("Search Giphy").fill("nothing at all");
  await expect(picker.getByText("Giphy has nothing by that name.")).toBeVisible();
  await picker.getByLabel("Search Giphy").fill("cat");
  const found = picker.getByRole("button", { name: "Send GIF: Cat Waving" });
  await expect(found).toBeVisible();
  await expect(found.locator("img")).toBeVisible();
  expect(asked.at(-1)?.pathname).toBe("/v1/gifs/search");
  expect(asked.at(-1)?.searchParams.get("q")).toBe("cat");
  // Only the small ones were fetched so far.
  expect(fetched.every((url) => url.endsWith("/small.gif"))).toBe(true);

  // Chosen, it is fetched and lies ready above the box; sent, it is a picture in the
  // conversation.
  await found.click();
  await expect(picker).toHaveCount(0);
  await expect(g.getByRole("list", { name: "Files to send" }).getByRole("listitem")).toHaveCount(1);
  await composer(g).press("Enter");
  const gif = messages(g).getByRole("button", { name: "Show picture: Cat Waving.gif" });
  await expect(gif).toBeVisible();
  // By itself it stands without a ground, as wide as a message may be (not at the few
  // pixels of a small GIF), with its time on it, as in Element X.
  const alone = messages(g).locator("li.message", { has: g.getByRole("button", { name: "Show picture: Cat Waving.gif" }) });
  await expect(alone.locator(".bubble")).toHaveClass(/\bbare\b/);
  expect(await gif.evaluate((button) => button.clientWidth)).toBeGreaterThanOrEqual(300);
  const pictured = (await gif.boundingBox())!;
  const time = (await alone.locator(".stamp").boundingBox())!;
  expect(time.x).toBeGreaterThan(pictured.x);
  expect(time.x + time.width).toBeLessThan(pictured.x + pictured.width);
  expect(time.y + time.height).toBeLessThan(pictured.y + pictured.height);
  expect(fetched).toContain("https://media0.giphy.com/found/downsized.gif");
});

// The picker of emoji, GIFs and stickers opens tall, and its handle makes it taller or lower,
// which the browser keeps. By the button on a wide window; under the box, in the keyboard's place, on
// a narrow one, as in the apps. With SHOTS, both as they open and dragged taller, on the GIFs,
// in light, dark and black (`picker-…-wide-…`, `picker-…-narrow-…`).
test("the picker opens tall, and keeps the height its handle drags it to", async ({ browser }) => {
  const run = runId();
  const pia = await register(`pia${run}`);
  const p = await openPage(browser);
  // GIFs of every shape, none of them asked of Giphy.
  await p.addInitScript(() => localStorage.setItem("smaltino.giphy-key", "test-key"));
  const cors = { "access-control-allow-origin": "*" };
  await p.context().route(/^https:\/\/api\.giphy\.com\//, (route) => {
    const shapes = [[150, 100], [100, 150], [150, 150], [150, 80], [120, 150], [150, 110], [150, 150], [100, 140]];
    const data = shapes.map(([width, height], n) => ({
      id: `g${n}`,
      title: `Kiln ${n}`,
      images: {
        fixed_height_small: { url: `https://media0.giphy.com/g${n}/small.gif`, width: String(width), height: String(height) },
        downsized: { url: `https://media0.giphy.com/g${n}/downsized.gif`, width: String(width), height: String(height) },
      },
    }));
    return route.fulfill({ headers: cors, json: { data } });
  });
  await p.context().route(/^https:\/\/media0\.giphy\.com\//, (route) => route.fulfill({ headers: cors, contentType: "image/png", path: PICTURE }));
  await signIn(p, pia);
  await startNew(p, "New room");
  await p.getByLabel("Room name").fill(`Tall picker ${run}`);
  await p.getByRole("button", { name: "Create room" }).click();
  await expect(composer(p)).toBeEnabled();

  const emoji = p.getByRole("button", { name: "Emoji", exact: true });
  const picker = p.getByRole("dialog", { name: "Emoji, GIFs and stickers" });
  const handle = picker.getByRole("separator", { name: "Resize" });
  // Where the picker stands, once it has come to rest.
  const resting = async () => {
    let was = await picker.boundingBox();
    for (;;) {
      await p.waitForTimeout(150);
      const now = await picker.boundingBox();
      if (now && was && Math.abs(now.height - was.height) < 0.5 && Math.abs(now.y - was.y) < 0.5) return now;
      was = now;
    }
  };
  // Its handle dragged up by `by`, held still a moment before it is let go: no flick.
  const dragUp = async (by: number) => {
    const at = (await handle.boundingBox())!;
    await p.mouse.move(at.x + at.width / 2, at.y + at.height / 2);
    await p.mouse.down();
    await p.mouse.move(at.x + at.width / 2, at.y + at.height / 2 - by, { steps: 12 });
    await p.waitForTimeout(200);
    await p.mouse.up();
  };

  // By the button on a wide window: taller than it stood there (400), 60% of the window, over
  // the conversation and under the room's bar.
  const wide = p.viewportSize()!.height;
  await emoji.click();
  await picker.getByRole("tab", { name: "GIFs" }).click();
  await expect(picker.getByRole("button", { name: "Send GIF: Kiln 0" })).toBeVisible();
  const opened = await resting();
  expect(opened.height).toBeGreaterThanOrEqual(Math.max(400, 0.6 * wide) - 2);
  const bar = (await p.locator(".room-main").boundingBox())!;
  expect(opened.y).toBeGreaterThanOrEqual(bar.y);
  await themedShots(p, "picker-open-wide");
  await dragUp(150);
  const high = await resting();
  expect(high.height).toBeGreaterThan(opened.height + 100);
  expect(high.y).toBeGreaterThanOrEqual(bar.y);
  await themedShots(p, "picker-high-wide");
  // Closed and opened again: as tall as it was left.
  await p.keyboard.press("Escape");
  await expect(picker).toHaveCount(0);
  await emoji.click();
  expect((await resting()).height).toBeCloseTo(high.height, -0.5);
  // With the keys: the arrows down to as it opens and lower, and up again.
  await handle.focus();
  await p.keyboard.press("ArrowDown");
  expect((await resting()).height).toBeCloseTo(opened.height, -0.5);
  await expect(handle).toHaveAttribute("aria-valuenow", String(Math.round(opened.height)));
  await p.keyboard.press("ArrowDown");
  const low = await resting();
  expect(low.height).toBeLessThan(opened.height - 1);
  expect(low.height).toBeGreaterThanOrEqual(0.3 * wide - 2);
  await p.keyboard.press("ArrowUp");
  expect((await resting()).height).toBeCloseTo(opened.height, -0.5);
  await p.keyboard.press("Escape");
  await expect(picker).toHaveCount(0);

  // A narrow window, as a device's: under the box, across the window to its foot, as tall as
  // 45% of it at least and as it stood by the button (400) where that fits, the box over it and
  // a quarter of the conversation in sight.
  await p.setViewportSize({ width: 400, height: 800 });
  await emoji.click();
  await expect(picker.getByRole("button", { name: "Send GIF: Kiln 0" })).toBeVisible();
  const under = await resting();
  expect(under.x).toBeCloseTo(0, -0.5);
  expect(under.width).toBeCloseTo(400, -0.5);
  expect(under.y + under.height).toBeCloseTo(800, -0.5);
  expect(under.height).toBeGreaterThanOrEqual(Math.max(400, 0.45 * 800) - 2);
  const box = (await p.locator("form.composer").boundingBox())!;
  expect(box.y + box.height).toBeLessThanOrEqual(under.y + 1);
  const list = (await messages(p).boundingBox())!;
  expect(list.height).toBeGreaterThanOrEqual(0.25 * (800 - list.y) - 2);
  await themedShots(p, "picker-open-narrow");
  await dragUp(250);
  const higher = await resting();
  expect(higher.height).toBeGreaterThan(under.height + 100);
  // The box and a strip of the conversation under the room's bar stay in sight.
  const top = (await p.locator(".room-main").boundingBox())!.y;
  expect((await p.locator("form.composer").boundingBox())!.y).toBeGreaterThan(top + 40);
  await themedShots(p, "picker-high-narrow");
  // Put away with its button, and opened again: as tall.
  await emoji.click();
  await expect(picker).toHaveCount(0);
  await emoji.click();
  expect((await resting()).height).toBeCloseTo(higher.height, -0.5);
});

// A thread hangs under a message: what is said there is read there, and the message says
// how many answers it has.
test("a thread is started under a message, read beside the conversation and answered in", async ({ browser }) => {
  const run = runId();
  const coen = await register(`coen${run}`);
  const dirk = await register(`dirk${run}`);
  const token = await apiToken(coen);
  const name = `Firing plan ${run}`;
  await createPublicRoom(token, name, `firing-plan-${run}`, "Who fires when");
  const server = coen.userId.split(":").slice(1).join(":");
  const c = await openPage(browser);
  const d = await openPage(browser);
  await signIn(c, coen);
  await signIn(d, dirk);
  await row(c, name).click();
  await startNew(d, "Join a room");
  await d.getByLabel("Room name or address").fill(`#firing-plan-${run}:${server}`);
  await d.getByRole("button", { name: `Join #firing-plan-${run}:${server}` }).click();
  await expect(d.locator(".room > header").getByRole("heading", { name })).toBeVisible();
  // The conversation, and the thread beside it, each with messages and a box of its own.
  const main = (page: Page) => page.locator(".room-main");
  const thread = (page: Page) => page.getByRole("complementary", { name: "Thread" });
  const box = (within: Locator) => within.getByRole("textbox", { name: "Message" });
  const said = (within: Locator) => within.getByRole("list", { name: "Messages" });

  await say(c, "who fires on Friday?");
  const question = said(main(d)).getByRole("listitem").filter({ hasText: "who fires on Friday?" });
  await expect(question).toBeVisible();
  await expect(question.getByRole("button", { name: /repl/ })).toHaveCount(0);

  // Dirk answers in a thread: it opens with the question on top and nothing under it.
  await question.locator(".text").first().hover();
  await question.getByRole("button", { name: "More", exact: true }).click();
  await d.getByRole("menu", { name: "Message actions" }).getByRole("menuitem", { name: "Reply in thread" }).click();
  await expect(said(thread(d)).getByText("who fires on Friday?")).toBeVisible();
  await box(thread(d)).fill("I can, from nine");
  await box(thread(d)).press("Enter");
  await expect(said(thread(d)).getByText("I can, from nine")).toBeVisible();

  // In the conversation the question says so, at both; the answer itself is not there.
  for (const page of [c, d]) {
    const under = said(main(page)).getByRole("button", { name: /1 reply/ });
    await expect(under).toBeVisible();
    await expect(under).toContainText("I can, from nine");
    await expect(said(main(page)).getByRole("listitem").filter({ hasText: "I can, from nine" })).toHaveCount(1);
    await expect(said(main(page)).locator(".text", { hasText: "I can, from nine" })).toHaveCount(0);
  }

  // Coen opens it from there, reads both, and answers; what is written in the thread's
  // box is not in the conversation's.
  await said(main(c)).getByRole("button", { name: /1 reply/ }).click();
  await expect(said(thread(c)).getByText("who fires on Friday?")).toBeVisible();
  await expect(said(thread(c)).getByText("I can, from nine")).toBeVisible();
  await box(thread(c)).fill("then I glaze");
  await expect(box(main(c))).toHaveValue("");
  await box(thread(c)).press("Enter");
  await expect(said(thread(d)).getByText("then I glaze")).toBeVisible();
  await expect(said(main(d)).getByRole("button", { name: /2 replies/ })).toContainText("then I glaze");

  // What is said in the conversation stays out of the thread; closed, the thread is gone.
  await box(main(c)).fill("and the kiln is booked");
  await box(main(c)).press("Enter");
  await expect(said(main(d)).getByText("and the kiln is booked")).toBeVisible();
  await expect(said(thread(d)).getByText("and the kiln is booked")).toHaveCount(0);
  await thread(d).getByRole("button", { name: "Close" }).click();
  await expect(thread(d)).toHaveCount(0);

  // A link to something said in a thread opens that thread, and points it out there.
  await allowClipboard(d);
  await said(main(d)).getByRole("button", { name: /2 replies/ }).click();
  const answer = said(thread(d)).getByRole("listitem").filter({ hasText: "I can, from nine" });
  await answer.locator(".text").first().hover();
  await answer.getByRole("button", { name: "More", exact: true }).click();
  await d.getByRole("menu", { name: "Message actions" }).getByRole("menuitem", { name: "Copy link to message" }).click();
  await expect(thread(d).getByRole("status").and(d.locator(".toast"))).toHaveText("Link copied.");
  const toAnswer = await d.evaluate(() => navigator.clipboard.readText());
  await thread(d).getByRole("button", { name: "Close" }).click();
  await expect(thread(d)).toHaveCount(0);
  await box(main(d)).fill(`as dirk said: ${toAnswer}`);
  await box(main(d)).press("Enter");
  await said(main(d)).getByRole("link", { name: toAnswer }).click();
  await expect(said(thread(d)).getByRole("listitem").filter({ hasText: "I can, from nine" })).toHaveClass(/found/);
  await expect(said(main(d)).getByRole("listitem").filter({ hasText: "who fires on Friday?" })).toHaveClass(/found/);
  await thread(d).getByRole("button", { name: "Close" }).click();

  // The room's threads in a list, in its info: this one, with its answers; a click opens it.
  const threads = await roomInfo(d, "Threads");
  const listed = threads.getByRole("list", { name: "Threads" }).getByRole("button");
  await expect(listed).toHaveCount(1);
  await expect(listed).toContainText("who fires on Friday?");
  await expect(listed).toContainText("2 replies");
  await listed.click();
  await expect(said(thread(d)).getByText("I can, from nine")).toBeVisible();
});

test("a quoted thread reply brings the original into view each time", async ({ browser }) => {
  const run = runId();
  const user = await register(`thur${run}`);
  const token = await apiToken(user);
  const name = `Thread quotes ${run}`;
  const roomId = await createPublicRoom(token, name, `thread-quotes-${run}`, "The firing schedule");
  const root = await sendRaw(token, roomId, { msgtype: "m.text", body: "Who fires on Friday?" });
  const replyTo = await sendRaw(token, roomId, {
    msgtype: "m.text", body: "I can, from nine",
    "m.relates_to": { rel_type: "m.thread", event_id: root, is_falling_back: true, "m.in_reply_to": { event_id: root } },
  });
  await sendRaw(token, roomId, {
    msgtype: "m.text", body: "Nine works for me too",
    "m.relates_to": { rel_type: "m.thread", event_id: root, "m.in_reply_to": { event_id: replyTo } },
  });
  const page = await openPage(browser);
  await signIn(page, user);
  await row(page, name).click();
  await messages(page).getByRole("button", { name: /2 replies/ }).click();
  const thread = page.getByRole("complementary", { name: "Thread" });
  const original = thread.getByRole("listitem").filter({ has: page.locator(".text", { hasText: "I can, from nine" }) });
  const quote = thread.getByRole("button", { name: /I can, from nine/ });
  await quote.click();
  await expect(original).toHaveClass(/found/);
  await expect(original).toBeInViewport();

  const box = thread.getByRole("textbox", { name: "Message" });
  await box.fill("a draft");
  await expect(original).not.toHaveClass(/found/);
  await quote.click();
  await expect(original).toHaveClass(/found/);
  await expect(box).toHaveValue("a draft");
});

/**
 * The messages of the conversation that stand on the tertiary container, by what they say:
 * the one a link, a search or what is pinned led to wears it, and no other.
 */
async function onTheMark(page: Page): Promise<string[]> {
  return messages(page).evaluate((list) => {
    const probe = document.createElement("div");
    probe.style.background = "var(--md-sys-color-tertiary-container)";
    document.body.append(probe);
    const mark = getComputedStyle(probe).backgroundColor;
    probe.remove();
    return [...list.querySelectorAll("li.message")]
      .filter((li) => [...li.querySelectorAll(".bubble")].some((ground) => getComputedStyle(ground).backgroundColor === mark))
      .map((li) => li.querySelector(".text")?.textContent ?? "");
  });
}

// A link to a room or to a message leads there inside the app, not to another site.
test("a link to a room or a message is followed in the app, joining the room first if need be", async ({ browser }) => {
  test.setTimeout(120_000);
  const run = runId();
  const yke = await register(`ykel${run}`);
  const zoe = await register(`zoel${run}`);
  const token = await apiToken(yke);
  const server = yke.userId.split(":").slice(1).join(":");
  const wheelId = await createPublicRoom(token, `Wheel ${run}`, `wheel-l-${run}`, "Throwing");
  await createPublicRoom(token, `Glaze ${run}`, `glaze-l-${run}`, "Dipping");
  // A room she is in with a message far back, said before she signs in: her device does not
  // hold it, and it is further back than is looked through at hand.
  const archiveId = await createPublicRoom(token, `Archive ${run}`, `archive-l-${run}`, "Kept");
  const ruleId = await sendRaw(token, archiveId, { msgtype: "m.text", body: "the kiln rules are on the door" });
  for (let n = 1; n <= 150; n++) await sendRaw(token, archiveId, { msgtype: "m.text", body: `crate ${n} is unpacked` });
  await joinRoom(await apiToken(zoe), archiveId);
  const toRule = `https://matrix.to/#/${archiveId}/${ruleId}?via=${server}`;
  const z = await openPage(browser);
  await allowClipboard(z);
  await signIn(z, zoe);
  await startNew(z, "Join a room");
  await z.getByLabel("Room name or address").fill(`#wheel-l-${run}:${server}`);
  await z.getByRole("button", { name: `Join #wheel-l-${run}:${server}` }).click();
  const heading = (name: string) => z.locator(".room > header").getByRole("heading", { name });
  await expect(heading(`Wheel ${run}`)).toBeVisible();
  const linkIn = (text: string) => messages(z).getByRole("link", { name: text });

  // To a room she is not in: asked first, then joined and gone to.
  const toGlaze = `https://matrix.to/#/#glaze-l-${run}:${server}`;
  await say(z, `the other room is ${toGlaze}`);
  await linkIn(toGlaze).click();
  const asked = z.getByRole("dialog", { name: "Join this room?" });
  // What the room is, before it is joined.
  await expect(asked.getByRole("group", { name: `Glaze ${run}` })).toContainText(`#glaze-l-${run}:${server}`);
  await asked.getByRole("button", { name: "Cancel" }).click();
  await expect(asked).toHaveCount(0);
  await expect(heading(`Wheel ${run}`)).toBeVisible();
  await linkIn(toGlaze).click();
  await asked.getByRole("button", { name: "Join", exact: true }).click();
  await expect(heading(`Glaze ${run}`)).toBeVisible();
  await expect(row(z, `Glaze ${run}`)).toBeVisible();

  // To a message in a room she is in: straight there, and the message is pointed out: it,
  // and nothing else, is on the mark, which a screen reader is told; and it stays marked
  // while she reads (not for a moment only), until she scrolls away from it.
  await row(z, `Wheel ${run}`).click();
  await say(z, "a word to come back to");
  const word = messages(z).getByRole("listitem").filter({ hasText: "a word to come back to" });
  await word.locator(".text").first().hover();
  await word.getByRole("button", { name: "More", exact: true }).click();
  await z.getByRole("menu", { name: "Message actions" }).getByRole("menuitem", { name: "Copy link to message" }).click();
  await expect(toast(z)).toHaveText("Link copied.");
  const toWord = await z.evaluate(() => navigator.clipboard.readText());
  let turn = "";
  for (let n = 1; n <= 30; n++) {
    const id = await sendRaw(token, wheelId, { msgtype: "m.text", body: `turn ${n} of the wheel` });
    if (n === 20) turn = id;
  }
  // One of the turns pinned there.
  const pin = await fetch(`${LAB}/_matrix/client/v3/rooms/${encodeURIComponent(wheelId)}/state/m.room.pinned_events/`, {
    method: "PUT",
    headers: { authorization: `Bearer ${token}`, "content-type": "application/json" },
    body: JSON.stringify({ pinned: [turn] }),
  });
  expect(pin.ok, `m.room.pinned_events: ${pin.status}`).toBe(true);
  // (And the link to it in this room too, at its end.)
  await sendRaw(token, wheelId, { msgtype: "m.text", body: toWord });
  await expect(linkIn(toWord)).toBeVisible();
  await row(z, `Glaze ${run}`).click();
  await expect(heading(`Glaze ${run}`)).toBeVisible();
  await say(z, `as said in ${toWord}`);
  await say(z, `and far back: ${toRule}`);
  // (Once it is there: as it comes, the view follows the end and the link above it moves up.
  // In WebKit the click came in that moment once, where the link had been, and led nowhere.)
  await expect(linkIn(toRule)).toBeVisible();
  await linkIn(toWord).click();
  await expect(heading(`Wheel ${run}`)).toBeVisible();
  await expect(word).toBeInViewport();
  await expect(composer(z)).toBeVisible();
  await expect(word).toHaveClass(/found/);
  await expect.poll(() => onTheMark(z)).toEqual([expect.stringContaining("a word to come back to")]);
  await expect(messages(z).locator("li.message.found")).toHaveCount(1);
  await expect(word.getByText("Linked message")).toHaveCount(1);
  await expect(z.locator(".messages > [role=status]")).toHaveText("Linked message");
  await expect(asked).toHaveCount(0);
  await z.waitForTimeout(3000);
  await expect.poll(() => onTheMark(z)).toEqual([expect.stringContaining("a word to come back to")]);
  await messages(z).evaluate((list) => list.closest(".messages")?.scrollTo({ top: list.closest(".messages")!.scrollHeight }));
  await expect(word).not.toBeInViewport();
  await expect(word).not.toHaveClass(/found/);
  await word.scrollIntoViewIfNeeded();
  await expect.poll(() => onTheMark(z)).toEqual([]);
  await expect(word.getByText("Linked message")).toHaveCount(0);
  // The link to it in this room leads to it again, the same message as the last; and it
  // is marked until she begins to write.
  await linkIn(toWord).scrollIntoViewIfNeeded();
  await linkIn(toWord).click();
  await expect(word).toBeInViewport();
  await expect.poll(() => onTheMark(z)).toEqual([expect.stringContaining("a word to come back to")]);
  await composer(z).pressSequentially("o");
  await expect.poll(() => onTheMark(z)).toEqual([]);
  await expect(word).toBeInViewport();
  await composer(z).fill("");
  // Gone on from the marked message to another at hand, the pinned turn twenty further on:
  // as the first goes out of sight, the turn is the one marked, and stays so.
  await linkIn(toWord).scrollIntoViewIfNeeded();
  await linkIn(toWord).click();
  await expect(word).toBeInViewport();
  await expect.poll(() => onTheMark(z)).toEqual([expect.stringContaining("a word to come back to")]);
  await z.locator(".room > header").getByRole("button", { name: "1 pinned message" }).click();
  const pinned = z.getByRole("complementary", { name: "Pinned messages" });
  await expect(word).toBeInViewport();
  await expect.poll(() => onTheMark(z)).toEqual([expect.stringContaining("a word to come back to")]);
  await pinned.getByRole("button", { name: /turn 20 of the wheel/ }).click();
  const turned = messages(z).getByRole("listitem").filter({ hasText: "turn 20 of the wheel" });
  await expect(turned).toBeInViewport();
  await expect(word).not.toBeInViewport();
  await expect.poll(() => onTheMark(z)).toEqual([expect.stringContaining("turn 20 of the wheel")]);
  await z.waitForTimeout(2000);
  expect(await onTheMark(z)).toEqual([expect.stringContaining("turn 20 of the wheel")]);
  await expect(messages(z).locator("li.message.found")).toHaveCount(1);
  await expect(turned.getByText("Linked message")).toHaveCount(1);
  await pinned.getByRole("button", { name: "Close" }).click();
  await expect(pinned).toHaveCount(0);

  // To a message far back: the room is opened at it, and it is marked there the same way.
  await row(z, `Glaze ${run}`).click();
  await linkIn(toRule).click();
  await expect(heading(`Archive ${run}`)).toBeVisible();
  await expect(z.getByText("You are looking at older messages.")).toBeVisible();
  const rule = messages(z).getByRole("listitem").filter({ hasText: "the kiln rules are on the door" });
  await expect(rule).toBeInViewport();
  await expect.poll(() => onTheMark(z)).toEqual([expect.stringContaining("the kiln rules are on the door")]);
  await expect(rule.getByText("Linked message")).toHaveCount(1);
  await expect(messages(z).getByText("crate 150 is unpacked")).toHaveCount(0);
  await z.getByRole("button", { name: "Back to the latest" }).click();
  await expect(messages(z).getByText("crate 150 is unpacked")).toBeVisible();
  await expect.poll(() => onTheMark(z)).toEqual([]);

  // To a room she is in, by its address: there without being asked.
  const toWheel = `https://matrix.to/#/#wheel-l-${run}:${server}`;
  await row(z, `Glaze ${run}`).click();
  await say(z, `back to ${toWheel}`);
  await linkIn(toWheel).click();
  await expect(heading(`Wheel ${run}`)).toBeVisible();
  // No other page was opened for any of it.
  expect(z.context().pages()).toHaveLength(1);
});

// A message the server would not take: marked, sent again when asked, or given up.
test("a message that was not sent is tried again or deleted", async ({ browser }) => {
  const run = runId();
  const bas = await register(`bas${run}`);
  const b = await openPage(browser);
  // The server refuses to take messages for as long as the test says so; all else works.
  let refusing = false;
  await b.context().route(/\/send\//, (route) =>
    refusing && route.request().method() === "PUT"
      ? route.fulfill({ status: 500, json: { errcode: "M_UNKNOWN", error: "Internal server error" } })
      : route.continue(),
  );
  await signIn(b, bas);
  await startNew(b, "New room");
  await b.getByLabel("Room name").fill(`Kiln ${run}`);
  await b.getByRole("button", { name: "Create room" }).click();
  await expect(composer(b)).toBeEnabled();
  await say(b, "this one goes");
  const sent = (text: string) => messages(b).getByRole("listitem").filter({ hasText: text }).getByRole("img", { name: "Sent" });
  await expect(sent("this one goes")).toBeVisible();

  refusing = true;
  await say(b, "is the kiln on?");
  const unsent = messages(b).getByRole("group", { name: "This message was not sent" });
  await expect(unsent).toBeVisible();
  await expect(unsent).toContainText("Not sent");
  // The server takes messages again, and the user does not wait for the next try.
  refusing = false;
  await unsent.getByRole("button", { name: "Try again" }).click();
  await expect(unsent).toHaveCount(0);
  await expect(sent("is the kiln on?")).toBeVisible();

  // One that is not wanted any more is given up, and is gone.
  refusing = true;
  await say(b, "never mind this one");
  await expect(unsent).toBeVisible();
  await unsent.getByRole("button", { name: "Delete" }).click();
  await expect(messages(b).getByText("never mind this one")).toHaveCount(0);
  refusing = false;
  await say(b, "and on we go");
  await expect(sent("and on we go")).toBeVisible();
});

// Much was said while the reader was elsewhere: a button leads up to where the new begins.
test("a button leads to the first unread message", async ({ browser }) => {
  const run = runId();
  const yke = await register(`yku${run}`);
  const zoe = await register(`zou${run}`);
  const token = await apiToken(yke);
  const server = yke.userId.split(":").slice(1).join(":");
  const roomId = await createPublicRoom(token, `Busy ${run}`, `busy-${run}`, "Much is said here");
  const z = await openPage(browser);
  await signIn(z, zoe);
  // She is looking at the page throughout, whatever other windows the tests have open:
  // where she stops reading is only noted while she is.
  await attention(z, true);
  await startNew(z, "Join a room");
  await z.getByLabel("Room name or address").fill(`#busy-${run}:${server}`);
  await z.getByRole("button", { name: `Join #busy-${run}:${server}` }).click();
  await expect(z.locator(".room > header").getByRole("heading", { name: `Busy ${run}` })).toBeVisible();
  await say(z, "read up to here");
  await expect(messages(z).getByText("read up to here")).toBeVisible();
  const jump = z.getByRole("button", { name: /Jump to first unread/ });
  await expect(jump).toHaveCount(0);

  // She looks at another room while forty messages come in.
  await startNew(z, "New room");
  await z.getByLabel("Room name").fill(`Aside ${run}`);
  await z.getByRole("button", { name: "Create room" }).click();
  await expect(z.locator(".room > header").getByRole("heading", { name: `Aside ${run}` })).toBeVisible();
  for (let n = 1; n <= 40; n++) await sendRaw(token, roomId, { msgtype: "m.text", body: `news ${n} of forty` });
  await expect(row(z, `Busy ${run}`)).toContainText("news 40 of forty");

  // Back, she is at the latest; the line above the first new one is far up, and the
  // button brings it into view and then is gone.
  await row(z, `Busy ${run}`).click();
  await expect(messages(z).getByText("news 40 of forty")).toBeInViewport();
  const line = messages(z).locator("li.divider.unread");
  await expect(line).not.toBeInViewport();
  // A tonal pill, its arrow drawn before its words (a character among them before).
  await expect(jump).toHaveText("Jump to first unread");
  await expect(jump.locator("svg.icon")).toHaveCount(1);
  expect(await jump.evaluate((el) => el.classList.contains("tonal"))).toBe(true);
  // At the latest there is nothing to go down to; up at the line there is, in the corner.
  const down = z.getByRole("button", { name: "Jump to the latest message" });
  await expect(down).toHaveCount(0);
  await jump.click();
  await expect(line).toBeInViewport();
  await expect(messages(z).getByText("news 1 of forty")).toBeInViewport();
  await expect(jump).toHaveCount(0);
  await expect(messages(z).getByText("news 40 of forty")).not.toBeInViewport();
  await expect(down).toBeVisible();
  // What comes while she is up there is counted on it.
  await expect(down.locator(".badge")).toHaveCount(0);
  await sendRaw(token, roomId, { msgtype: "m.text", body: "news while she was away" });
  await expect(down.locator(".badge")).toHaveText("1");
  await sendRaw(token, roomId, { msgtype: "m.text", body: "more news while she was away" });
  await expect(down.locator(".badge")).toHaveText("2");
  await expect(down).toHaveAccessibleName("Jump to the latest message, 2 unread");
  await down.click();
  await expect(messages(z).getByText("more news while she was away")).toBeInViewport();
  await expect(down).toHaveCount(0);
  // And the conversation follows what comes again.
  await sendRaw(token, roomId, { msgtype: "m.text", body: "news after the forty" });
  await expect(messages(z).getByText("news after the forty")).toBeInViewport();
  // At the end she stays at the end, also when what is there grows by itself (a picture
  // or a link's card arriving in a message), and when she comes back from another room.
  const fromEnd = () => z.locator(".messages").evaluate((el) => Math.round(el.scrollHeight - el.scrollTop - el.clientHeight));
  await expect.poll(fromEnd).toBeLessThan(2);
  await messages(z).getByRole("listitem").last().evaluate((el) => {
    (el as HTMLElement).style.minHeight = "300px";
  });
  await expect.poll(fromEnd).toBeLessThan(2);
  // Also when it grows in the moment between her view being put at the end and the
  // word of that scroll reaching the page, as a link's card does that is at hand when a
  // room is opened: the page then hears of a scroll that ended above the end.
  await z.locator(".messages").evaluate((el) => {
    (el.querySelector("ol > li:last-child") as HTMLElement).style.minHeight = "600px";
    el.dispatchEvent(new Event("scroll", { bubbles: true }));
  });
  await expect.poll(fromEnd).toBeLessThan(2);
  await row(z, `Aside ${run}`).click();
  await expect(z.locator(".room > header").getByRole("heading", { name: `Aside ${run}` })).toBeVisible();
  await row(z, `Busy ${run}`).click();
  await expect(messages(z).getByText("news after the forty")).toBeInViewport();
  await expect.poll(fromEnd).toBeLessThan(2);
  // And when the conversation gets shorter under her: a long message at its end is cut
  // down to a word. She was at the end and is still, and what comes next is followed.
  const long = await sendRaw(token, roomId, { msgtype: "m.text", body: Array.from({ length: 60 }, (_, n) => `row ${n + 1} of a long list`).join("\n") });
  await expect(messages(z).getByText("row 60 of a long list")).toBeInViewport();
  await sendRaw(token, roomId, {
    msgtype: "m.text",
    body: "* cut short",
    "m.new_content": { msgtype: "m.text", body: "cut short" },
    "m.relates_to": { rel_type: "m.replace", event_id: long },
  });
  await expect(messages(z).getByText("cut short")).toBeInViewport();
  await expect(messages(z).getByText("row 60 of a long list")).toHaveCount(0);
  await expect.poll(fromEnd).toBeLessThan(2);
  for (let n = 1; n <= 6; n++) await sendRaw(token, roomId, { msgtype: "m.text", body: `after the cut ${n}` });
  await expect(messages(z).getByText("after the cut 6")).toBeInViewport();
  await expect.poll(fromEnd).toBeLessThan(2);
  // And when she goes up and at once back down by the button: a moment after moving up,
  // the view still takes a scroll near the end for the start of a move upwards, but not
  // the one the button makes (the soaks of 2026-11-14 and 15, where the test's own jump
  // up and down came 262 ms apart).
  // (Up by the wheel, as she would: only a move by hand takes the view from the end. One
  // made from the page's script was undone when the page drew something anew before the
  // word of that scroll came, as in WebKit it did, the six messages just come.)
  const goUp = () => wheelUpFromEnd(z, 600);
  await goUp();
  await down.click();
  await sendRaw(token, roomId, { msgtype: "m.text", body: "news after going up and down" });
  await expect(messages(z).getByText("news after going up and down")).toBeInViewport();
  await expect.poll(fromEnd).toBeLessThan(2);
  // What she writes while she is further up moves nothing: she may be looking something
  // up for it.
  await goUp();
  await expect(down).toBeVisible();
  await composer(z).pressSequentially("so it goes");
  await expect(composer(z)).toHaveValue("so it goes");
  expect(await fromEnd()).toBeGreaterThan(500);
  await expect(down).toBeVisible();
  // Sent, it brings her to the latest message, as in Element: there it is, hers.
  await composer(z).press("Enter");
  const hers = messages(z).locator("li.message").filter({ hasText: "so it goes" });
  await expect(hers).toBeInViewport();
  await expect(down).toHaveCount(0);
  await expect.poll(fromEnd).toBeLessThan(2);
  // The new words of a message are not a message sent: saved from further up, they leave
  // her where she is.
  await expect(hers).toHaveAttribute("data-event-id", /^\$/);
  await goUp();
  await expect(down).toBeVisible();
  await composer(z).press("ArrowUp");
  await expect(composer(z)).toHaveValue("so it goes");
  await composer(z).pressSequentially(" on");
  await composer(z).press("Enter");
  await expect(messages(z).getByText("so it goes on")).toHaveCount(1);
  expect(await fromEnd()).toBeGreaterThan(500);
  await expect(down).toBeVisible();
  // A poll asked from its dialog is a message sent like any other: from further up, it
  // brings her to the latest, where the poll stands.
  await z.getByRole("button", { name: "Attach" }).click();
  await z.getByRole("dialog", { name: "Attach" }).getByRole("button", { name: "Poll" }).click();
  const asking = z.getByRole("dialog", { name: "Poll" });
  await asking.getByLabel("Question", { exact: true }).fill("Shall we go on?");
  await asking.getByLabel("Answer 1", { exact: true }).fill("yes");
  await asking.getByLabel("Answer 2", { exact: true }).fill("no");
  expect(await fromEnd()).toBeGreaterThan(500);
  await asking.getByRole("button", { name: "Ask" }).click();
  await expect(asking).toHaveCount(0);
  await expect(z.getByRole("group", { name: "Poll: Shall we go on?" })).toBeInViewport();
  await expect(down).toHaveCount(0);
  await expect.poll(fromEnd).toBeLessThan(2);
});

// What she writes herself is never new to her: two big pictures, the first with a caption,
// and a message right after them, sent with the conversation open, come under no line, and
// no button leads up to them; the server has her read up to the last of them, and the list
// counts nothing. Only what someone else says after them comes under the line.
test("no button leads to one's own messages", async ({ browser }) => {
  const run = runId();
  const yke = await register(`yko${run}`);
  const zoe = await register(`zoo${run}`);
  const token = await apiToken(yke);
  const server = yke.userId.split(":").slice(1).join(":");
  const roomId = await createPublicRoom(token, `Wall ${run}`, `wall-${run}`, "Pictures of the wall");
  const z = await openPage(browser);
  await signIn(z, zoe);
  await attention(z, true);
  await startNew(z, "Join a room");
  await z.getByLabel("Room name or address").fill(`#wall-${run}:${server}`);
  await z.getByRole("button", { name: `Join #wall-${run}:${server}` }).click();
  await expect(z.locator(".room > header").getByRole("heading", { name: `Wall ${run}` })).toBeVisible();
  const asked = await sendRaw(token, roomId, { msgtype: "m.text", body: "send the pictures" });
  await expect(messages(z).getByText("send the pictures")).toBeVisible();
  // She reads it and goes to another room: she left the conversation there.
  const zoeToken = await apiToken(zoe);
  const leftAt = async () => {
    const answer = await fetch(
      `${LAB}/_matrix/client/v3/user/${encodeURIComponent(zoe.userId)}/rooms/${encodeURIComponent(roomId)}/account_data/m.fully_read`,
      { headers: { authorization: `Bearer ${zoeToken}` } },
    );
    return answer.ok ? ((await answer.json()) as { event_id: string }).event_id : undefined;
  };
  await startNew(z, "New room");
  await z.getByLabel("Room name").fill(`Aside ${run}`);
  await z.getByRole("button", { name: "Create room" }).click();
  await expect(z.locator(".room > header").getByRole("heading", { name: `Aside ${run}` })).toBeVisible();
  await expect.poll(leftAt).toBe(asked);

  // Back in it: two pictures, the first with a caption, and a message right after.
  await row(z, `Wall ${run}`).click();
  await expect(messages(z).getByText("send the pictures")).toBeVisible();
  await composer(z).fill("the wall, before");
  await z.locator('.composer input[type="file"]').setInputFiles([
    { name: "before.png", mimeType: "image/png", buffer: readFileSync(WALL) },
    { name: "after.png", mimeType: "image/png", buffer: readFileSync(WALL) },
  ]);
  await composer(z).press("Enter");
  await say(z, "and after");
  const last = messages(z).locator("li.message").filter({ hasText: "and after" });
  await expect(last).toBeInViewport();
  await expect(last).toHaveAttribute("data-event-id", /^\$/);
  await expect(messages(z).getByRole("button", { name: "Show picture: the wall, before" }).locator("img")).toBeVisible();
  await expect(messages(z).getByRole("button", { name: "Show picture: after.png" }).locator("img")).toBeVisible();
  // (The latest of them once all three are sent, in the server's order, which need not be the
  // order of sending.)
  const hers = () => messages(z).locator("li.message").evaluateAll((items) => items.slice(-3).map((item) => item.getAttribute("data-event-id") ?? ""));
  await expect.poll(async () => (await hers()).every((id) => id.startsWith("$"))).toBe(true);
  const lastId = (await hers())[2];
  await expect.poll(leftAt).toBe(lastId);
  const line = messages(z).locator("li.divider.unread");
  const jump = z.getByRole("button", { name: /Jump to first unread/ });
  await expect(line).toHaveCount(0);
  await expect(jump).toHaveCount(0);
  // Nothing unread in the list.
  await expect(row(z, `Wall ${run}`).locator(".badge")).toHaveCount(0);

  // Opened again: still no line, and no way up.
  await row(z, `Aside ${run}`).click();
  await expect(z.locator(".room > header").getByRole("heading", { name: `Aside ${run}` })).toBeVisible();
  await row(z, `Wall ${run}`).click();
  // (At the foot the latest of hers in the server's order: the message written after the
  // pictures now and then stands above them, on both servers.)
  await expect(messages(z).locator(`li[data-event-id="${lastId}"]`)).toBeInViewport();
  await expect(line).toHaveCount(0);
  await expect(jump).toHaveCount(0);

  // What he says now is new: it comes under the line, under all of hers.
  await sendRaw(token, roomId, { msgtype: "m.text", body: "lovely" });
  await expect(messages(z).getByText("lovely")).toBeInViewport();
  await expect(line).toHaveCount(1);
  const order = await messages(z)
    .locator("li.divider.unread, li.message")
    .evaluateAll((items) => items.map((item) => (item.classList.contains("divider") ? "(new)" : item.getAttribute("data-event-id"))));
  expect(order.slice(-3)).toEqual([lastId, "(new)", expect.stringMatching(/^\$/)]);
});

// Going down by the wheel through long messages and pictures, the view goes down and nowhere
// else, and ends at the latest; and the button in the corner leads there and stays there.
// Also with a message's reactions left open further up, as one leaves them open to take a
// picture of them: drawn anew, the row was brought back into view every time the
// conversation was, so the view went back up to it as soon as the reader came near the end,
// again at every turn of the wheel, and a click on "Jump to the latest message" left the
// view where it was.
test("the wheel and the button lead down to the latest, also past reactions left open above", async ({ browser }) => {
  test.setTimeout(150_000);
  const run = runId();
  const yke = await register(`ykw${run}`);
  const zoe = await register(`zow${run}`);
  const token = await apiToken(yke);
  const server = yke.userId.split(":").slice(1).join(":");
  const roomId = await createPublicRoom(token, `Wheel ${run}`, `wheel-${run}`, "Said at length");
  // Messages of several lines each, and two pictures among them: one that says how large it
  // is, and one that does not, whose height is known only once it is there.
  const said = (n: number) => `point ${n}: ${"the glaze ran further down the pot than it did at the last firing, ".repeat(5)}`;
  const uploaded = await fetch(`${LAB}/_matrix/media/v3/upload?filename=wall.png`, {
    method: "POST",
    headers: { authorization: `Bearer ${token}`, "content-type": "image/png" },
    body: readFileSync(WALL),
  });
  expect(uploaded.ok).toBe(true);
  const { content_uri } = (await uploaded.json()) as { content_uri: string };
  for (let n = 1; n <= 10; n++) await sendRaw(token, roomId, { msgtype: "m.text", body: said(n) });
  await sendRaw(token, roomId, { msgtype: "m.image", body: "sized.png", url: content_uri, info: { mimetype: "image/png", w: 1600, h: 1200 } });
  for (let n = 11; n <= 15; n++) await sendRaw(token, roomId, { msgtype: "m.text", body: said(n) });
  await sendRaw(token, roomId, { msgtype: "m.image", body: "unsized.png", url: content_uri, info: { mimetype: "image/png" } });
  for (let n = 16; n <= 22; n++) await sendRaw(token, roomId, { msgtype: "m.text", body: said(n) });

  const z = await openPage(browser);
  await signIn(z, zoe);
  await startNew(z, "Join a room");
  await z.getByLabel("Room name or address").fill(`#wheel-${run}:${server}`);
  await z.getByRole("button", { name: `Join #wheel-${run}:${server}` }).click();
  await expect(messages(z).getByText(said(22))).toBeInViewport();
  for (const name of ["sized.png", "unsized.png"]) {
    await expect.poll(() => messages(z).getByRole("img", { name, exact: true }).evaluate((img: HTMLImageElement) => img.naturalWidth)).toBeGreaterThan(0);
  }

  // Every place the view takes, as it takes it, with how high the conversation was then: a
  // jump back and forth between two looks at it is seen too.
  type Place = { top: number; height: number };
  const scroller = z.locator(".messages");
  await scroller.evaluate((el) => {
    const seen: Place[] = [];
    (window as unknown as { places: Place[] }).places = seen;
    el.addEventListener("scroll", () => seen.push({ top: Math.round(el.scrollTop), height: el.scrollHeight }));
  });
  const places = () => z.evaluate(() => (window as unknown as { places: Place[] }).places.splice(0));
  const fromEnd = () => scroller.evaluate((el) => Math.round(el.scrollHeight - el.scrollTop - el.clientHeight));
  const middle = (await scroller.boundingBox())!;
  const wheelUp = async (steps: number) => {
    await z.mouse.move(middle.x + middle.width / 2, middle.y + middle.height / 2);
    for (let step = 0; step < steps; step++) {
      await z.mouse.wheel(0, -100);
      await z.waitForTimeout(50);
    }
  };
  /** Down by the wheel, a step at a time, as far as it goes; where the view went on the way. */
  const wheelDown = async () => {
    await z.mouse.move(middle.x + middle.width / 2, middle.y + middle.height / 2);
    await places();
    for (let step = 0; step < 60 && (await fromEnd()) > 1; step++) {
      await z.mouse.wheel(0, 100);
      await z.waitForTimeout(80);
    }
    // And a moment at the end, which it does not leave.
    await z.waitForTimeout(500);
    return places();
  };
  /**
   * The moves upwards among `went`, as "from → to": among the same messages, not those by which
   * the browser keeps the view where it was as something above it grows smaller.
   */
  const back = (went: Place[]) =>
    went.flatMap((now, at) => {
      const was = went[at - 1];
      return was && now.height === was.height && now.top < was.top - 1 ? [`${was.top} → ${now.top}`] : [];
    });

  // From further up, past both pictures, down to the latest.
  await wheelUp(25);
  await expect(messages(z).getByText(said(22))).not.toBeInViewport();
  expect(back(await wheelDown())).toEqual([]);
  expect(await fromEnd()).toBeLessThan(2);

  // The reactions of a message further up are opened, and left open.
  const tenth = messages(z).locator("li.message").filter({ hasText: "point 10:" });
  await tenth.scrollIntoViewIfNeeded();
  await tenth.locator(".text").first().hover();
  await tenth.getByRole("button", { name: "React", exact: true }).click();
  const offered = tenth.getByRole("group", { name: "Pick a reaction" });
  await expect(offered).toBeInViewport();
  // Down from there by the wheel: down only, to the end, where the view stays.
  expect(back(await wheelDown())).toEqual([]);
  expect(await fromEnd()).toBeLessThan(2);
  await expect(messages(z).getByText(said(22))).toBeInViewport();
  await expect(offered).toHaveCount(1);
  await expect(offered).not.toBeInViewport();

  // Up a little, and back by the button: at the latest, and still there a moment later.
  await wheelUp(8);
  const down = z.getByRole("button", { name: "Jump to the latest message" });
  await expect(down).toBeVisible();
  await places();
  await down.click();
  await expect(down).toHaveCount(0);
  await z.waitForTimeout(500);
  expect(await fromEnd()).toBeLessThan(2);
  expect(back(await places())).toEqual([]);
  await expect(messages(z).getByText(said(22))).toBeInViewport();
  // The row is still open up there, and closes as ever.
  await tenth.scrollIntoViewIfNeeded();
  await tenth.locator(".text").first().hover();
  await tenth.getByRole("button", { name: "React", exact: true }).click();
  await expect(offered).toHaveCount(0);
  // The rest of what can be done with a message is a menu over the page ("More"), which
  // leaves the conversation as it was: put away, the wheel leads down as before.
  await tenth.getByRole("button", { name: "More", exact: true }).click();
  const more = z.getByRole("menu", { name: "Message actions" });
  await expect(more).toBeInViewport();
  await z.keyboard.press("Escape");
  await expect(more).toHaveCount(0);
  expect(back(await wheelDown())).toEqual([]);
  expect(await fromEnd()).toBeLessThan(2);
});

// A conversation that stays open while the page is out of sight is left as far as reading
// goes: back, the button leads to where the reader stopped then, not to where she had left
// it the time before it was opened.
test("the way to what is new leads to where an open conversation was left", async ({ browser }) => {
  const run = runId();
  const bas = await register(`bal${run}`);
  const uma = await register(`ual${run}`);
  const token = await apiToken(bas);
  const server = bas.userId.split(":").slice(1).join(":");
  const roomId = await createPublicRoom(token, `Open ${run}`, `open-${run}`, "Open all night");
  const u = await openPage(browser);
  await signIn(u, uma);
  await attention(u, true);
  await startNew(u, "Join a room");
  await u.getByLabel("Room name or address").fill(`#open-${run}:${server}`);
  await u.getByRole("button", { name: `Join #open-${run}:${server}` }).click();
  await expect(u.locator(".room > header").getByRole("heading", { name: `Open ${run}` })).toBeVisible();
  await say(u, "here for the evening");
  await expect(messages(u).getByText("here for the evening")).toBeVisible();

  // She looks at another room while thirty messages come in; back, she reads them all, and
  // one more that comes while she looks.
  await startNew(u, "New room");
  await u.getByLabel("Room name").fill(`Aside ${run}`);
  await u.getByRole("button", { name: "Create room" }).click();
  await expect(u.locator(".room > header").getByRole("heading", { name: `Aside ${run}` })).toBeVisible();
  for (let n = 1; n <= 30; n++) await sendRaw(token, roomId, { msgtype: "m.text", body: `evening ${n} of thirty` });
  await expect(row(u, `Open ${run}`)).toContainText("evening 30 of thirty");
  await row(u, `Open ${run}`).click();
  await expect(messages(u).getByText("evening 30 of thirty")).toBeInViewport();
  await sendRaw(token, roomId, { msgtype: "m.text", body: "read before the night" });
  await expect(messages(u).getByText("read before the night")).toBeInViewport();

  // The page goes out of sight with the conversation open, and forty messages come.
  const seen = (visible: boolean) =>
    u.evaluate((visible) => {
      Object.defineProperty(document, "visibilityState", { value: visible ? "visible" : "hidden", configurable: true });
      Object.defineProperty(document, "hasFocus", { value: () => visible, configurable: true });
      document.dispatchEvent(new Event("visibilitychange"));
    }, visible);
  await seen(false);
  for (let n = 1; n <= 40; n++) await sendRaw(token, roomId, { msgtype: "m.text", body: `night ${n} of forty` });
  await expect(messages(u).getByText("night 40 of forty")).toBeAttached();

  // Back, the line stands under what she read last, with the first that came in the night
  // under it, and the button leads up to it.
  await seen(true);
  const line = messages(u).locator("li.divider.unread");
  const jump = u.getByRole("button", { name: /Jump to first unread/ });
  await jump.click();
  await expect(line).toBeInViewport();
  await expect(messages(u).getByText("night 1 of forty")).toBeInViewport();
  await expect(line.locator("xpath=preceding-sibling::li[1]")).toContainText("read before the night");
  await expect(line.locator("xpath=following-sibling::li[1]")).toContainText("night 1 of forty");
});

// A found message from long ago: the room is opened at it, not paged through to get there.
test("a message found far back is gone to at once, and the latest is one click away", async ({ browser }) => {
  test.setTimeout(120_000);
  const run = runId();
  const yke = await register(`ykf${run}`);
  const zoe = await register(`zof${run}`);
  const token = await apiToken(yke);
  const server = yke.userId.split(":").slice(1).join(":");
  const roomId = await createPublicRoom(token, `Long ${run}`, `long-${run}`, "Much was said here");
  await sendRaw(token, roomId, { msgtype: "m.text", body: "the cobalt came in on Tuesday" });
  for (let n = 1; n <= 150; n++) await sendRaw(token, roomId, { msgtype: "m.text", body: `filler ${n} of many` });
  const z = await openPage(browser);
  await signIn(z, zoe);
  await startNew(z, "Join a room");
  await z.getByLabel("Room name or address").fill(`#long-${run}:${server}`);
  await z.getByRole("button", { name: `Join #long-${run}:${server}` }).click();
  await expect(z.locator(".room > header").getByRole("heading", { name: `Long ${run}` })).toBeVisible();
  await expect(messages(z).getByText("filler 150 of many")).toBeInViewport();

  await z.locator(".room > header").getByRole("button", { name: "Search", exact: true }).click();
  const search = z.getByRole("complementary", { name: "Search" });
  await search.getByRole("searchbox").fill("cobalt tuesday");
  const hits = search.getByRole("list", { name: "Results" }).getByRole("listitem");
  await expect(hits).toHaveCount(1);
  const began = Date.now();
  await hits.getByRole("button").click();
  // While it is looked for, which takes a few seconds in a long conversation, that is said
  // at the top; not when it is there.
  const looking = z.getByRole("status").getByText("Looking for the message…");
  await expect(looking).toBeVisible();

  // There it is, marked, with what was said right after it; the latest is not on the
  // page at all, and nothing can be written from here.
  const cobalt = messages(z).getByRole("listitem").filter({ hasText: "the cobalt came in on Tuesday" });
  await expect(cobalt).toBeInViewport();
  await expect(cobalt).toHaveClass(/found/);
  await expect(looking).toHaveCount(0);
  console.log(`gone to in ${Date.now() - began} ms`);
  await expect(messages(z).getByText("filler 3 of many")).toBeVisible();
  await expect(messages(z).getByText("filler 150 of many")).toHaveCount(0);
  const older = z.getByText("You are looking at older messages.");
  await expect(older).toBeVisible();
  await expect(composer(z)).toHaveCount(0);

  // One click, and the conversation is as it was: at its end, with its box.
  await z.getByRole("button", { name: "Back to the latest" }).click();
  await expect(older).toHaveCount(0);
  await expect(messages(z).getByText("filler 150 of many")).toBeInViewport();
  await expect(composer(z)).toBeEnabled();
});

// Answering a message far back where it was found: the box comes in the banner's place, with
// what is answered on it, ready to write in, and the view stays where it is; what is sent leads
// to the latest, where the answer is. Given up with nothing written, the banner is back; what
// was in the box before the jump keeps the box there.
test("a message found far back is answered where it is, and the answer is seen at the latest", async ({ browser }) => {
  test.setTimeout(120_000);
  const run = runId();
  const yke = await register(`ykg${run}`);
  const zoe = await register(`zog${run}`);
  const token = await apiToken(yke);
  const server = yke.userId.split(":").slice(1).join(":");
  const roomId = await createPublicRoom(token, `Far ${run}`, `far-${run}`, "Answered from far back");
  await sendRaw(token, roomId, { msgtype: "m.text", body: "the cobalt came in on Tuesday" });
  // (So many that the message is out of reach of the room as it goes on, there or not far
  // from it, with what that has loaded meanwhile: going to it opens a part of the room around
  // it. With 150, the room loaded at its latest once more after the answer, as it may as it
  // fills the view, had it within the two loads of looking for it: in WebKit, twice in some
  // twenty runs, 4 December 2026.)
  const fillers = 300;
  for (let n = 1; n <= fillers; n++) await sendRaw(token, roomId, { msgtype: "m.text", body: `filler ${n} of many` });
  const last = `filler ${fillers} of many`;
  const z = await openPage(browser);
  await signIn(z, zoe);
  await startNew(z, "Join a room");
  await z.getByLabel("Room name or address").fill(`#far-${run}:${server}`);
  await z.getByRole("button", { name: `Join #far-${run}:${server}` }).click();
  await expect(z.locator(".room > header").getByRole("heading", { name: `Far ${run}` })).toBeVisible();
  await expect(messages(z).getByText(last)).toBeInViewport();

  await z.locator(".room > header").getByRole("button", { name: "Search", exact: true }).click();
  const search = z.getByRole("complementary", { name: "Search" });
  await search.getByRole("searchbox").fill("cobalt tuesday");
  const hit = search.getByRole("list", { name: "Results" }).getByRole("listitem");
  await expect(hit).toHaveCount(1);
  const cobalt = messages(z).getByRole("listitem").filter({ has: z.locator(".text", { hasText: "the cobalt came in on Tuesday" }) });
  const older = z.getByText("You are looking at older messages.");
  const toLatest = z.getByRole("button", { name: "Jump to the latest message" });
  const card = z.getByRole("group", { name: /^Replying to .*: the cobalt came in on Tuesday$/ });
  /** Goes to the message from the search, in an older part of the room. */
  const goBack = async () => {
    await hit.getByRole("button").click();
    await expect(cobalt).toBeInViewport();
    await expect(cobalt).toHaveClass(/found/);
    await expect(messages(z).getByText(last)).toHaveCount(0);
  };
  /** Where the view stands among the messages. */
  const place = () => messages(z).evaluate((list) => list.closest(".messages")!.scrollTop);
  await goBack();
  await expect(older).toBeVisible();
  await expect(composer(z)).toHaveCount(0);
  await expect(toLatest).toHaveCount(0);

  // "Reply": the box in the banner's place, with the card, the cursor in it; still the same
  // part of the room, the message in sight where it was, and the way to the latest over it.
  const before = await place();
  await cobalt.locator(".text").first().hover();
  await cobalt.getByRole("button", { name: "Reply" }).click();
  await expect(card).toBeVisible();
  await expect(composer(z)).toBeFocused();
  await expect(older).toHaveCount(0);
  await expect(cobalt).toBeInViewport({ ratio: 1 });
  expect(Math.abs((await place()) - before)).toBeLessThan(120);
  await expect(messages(z).getByText(last)).toHaveCount(0);
  await expect(toLatest).toBeVisible();

  // Given up with nothing written: the banner again, and no box.
  await card.getByRole("button", { name: "Cancel" }).click();
  await expect(card).toHaveCount(0);
  await expect(older).toBeVisible();
  await expect(composer(z)).toHaveCount(0);
  await expect(toLatest).toHaveCount(0);
  await expect(cobalt).toBeInViewport();

  // Answered: sent, the conversation is at its latest, where the answer is, with what it
  // answers; the box is there as ever.
  await cobalt.locator(".text").first().hover();
  await cobalt.getByRole("button", { name: "Reply" }).click();
  await expect(card).toBeVisible();
  await z.keyboard.type("it was the wrong blue");
  await z.keyboard.press("Enter");
  await expect(older).toHaveCount(0);
  const answer = messages(z).getByRole("listitem").filter({ has: z.locator(".text", { hasText: "it was the wrong blue" }) });
  await expect(answer).toBeInViewport();
  await expect(answer.locator(".quote")).toContainText("the cobalt came in on Tuesday");
  await expect(messages(z).getByText(last)).toBeVisible();
  await expect(card).toHaveCount(0);
  await expect(composer(z)).toHaveValue("");
  await expect(composer(z)).toBeEnabled();
  await expect(toLatest).toHaveCount(0);
  // It went out once, as an answer to that message.
  await expect(answer).toHaveCount(1);

  // Words in the box before going far back are not hidden there: the box stays, with them,
  // and the button leads back to the latest, the words still in the box.
  await composer(z).fill("half a thought about the glaze");
  // This time the quote itself opens the original, which is outside the live timeline.
  await answer.getByRole("button", { name: /the cobalt came in on Tuesday/ }).click();
  await expect(cobalt).toBeInViewport();
  await expect(cobalt).toHaveClass(/found/);
  await expect(messages(z).getByText(last)).toHaveCount(0);
  await expect(older).toHaveCount(0);
  await expect(composer(z)).toHaveValue("half a thought about the glaze");
  await toLatest.click();
  await expect(messages(z).getByText("it was the wrong blue")).toBeInViewport();
  await expect(composer(z)).toHaveValue("half a thought about the glaze");
  // Emptied, the box goes from an older part of the room: the banner is there again.
  await goBack();
  await expect(composer(z)).toHaveValue("half a thought about the glaze");
  await composer(z).fill("");
  await expect(older).toBeVisible();
  await expect(composer(z)).toHaveCount(0);
});

// The time beside a message and the picture of who wrote it say more under the pointer; and
// going back through days gone by, the day of what is at the top stays in sight, as in
// WhatsApp, for as long as the reader moves.
test("a message's time and writer say more under the pointer, and going back the day shows above", async ({ browser }) => {
  test.setTimeout(120_000);
  const run = runId();
  const ole = await register(`ole${run}`);
  const una = await register(`una${run}`);
  const token = await apiToken(ole);
  const server = ole.userId.split(":").slice(1).join(":");
  const roomId = await createPublicRoom(token, `Days ${run}`, `days-${run}`, "Said over days");
  for (let n = 1; n <= 60; n++) await sendRaw(token, roomId, { msgtype: "m.text", body: `line ${n} of the day` });
  const u = await openPage(browser);
  await signIn(u, una);
  await startNew(u, "Join a room");
  await u.getByLabel("Room name or address").fill(`#days-${run}:${server}`);
  await u.getByRole("button", { name: `Join #days-${run}:${server}` }).click();
  await expect(composer(u)).toBeEnabled();
  await say(u, "a word of my own");

  // Every message has its time in its ground's bottom right corner, as in Element X: beside
  // a short last line, on the same line. It tells the day and the second when the pointer
  // rests on it.
  const mine = messages(u).locator("li.message").filter({ hasText: "a word of my own" });
  // Once, in time: sent right after joining, the SDK can show its local copy again for a
  // moment beside the sent one, and take it away itself ("Message echo got duplicated,
  // removing the local one"; the soak of 24 November, 1 in 40). One that stays still fails.
  await expect(mine).toHaveCount(1);
  await expect(mine).toHaveAttribute("data-event-id", /^\$/);
  const stamp = mine.locator(".stamp");
  await expect(stamp).toBeVisible();
  const ground = (await mine.locator(".bubble").boundingBox())!;
  const time = (await stamp.boundingBox())!;
  // (The words themselves, not their box, which holds the room kept for the time.)
  const said = await mine.locator(".text").evaluate((el) => {
    const range = document.createRange();
    range.selectNodeContents(el);
    const box = range.getClientRects()[0]!;
    return { right: box.right, bottom: box.bottom };
  });
  expect(ground.x + ground.width - (time.x + time.width)).toBeLessThanOrEqual(12);
  expect(ground.y + ground.height - (time.y + time.height)).toBeLessThanOrEqual(8);
  expect(time.x).toBeGreaterThanOrEqual(said.right);
  expect(time.y).toBeLessThan(said.bottom);
  await expect(stamp).toHaveAttribute("title", new RegExp(`${new Date().getFullYear()}.*\\d:\\d\\d:\\d\\d`));
  // Someone else's picture and name give their Matrix ID.
  await expect(messages(u).locator("li.message.introduced .sender").first()).toHaveAttribute("title", ole.userId);
  // A message that goes on a run has a time of its own as well.
  await say(u, "and another");
  const next = messages(u).locator("li.message").filter({ hasText: "and another" });
  await expect(next).toHaveClass(/continues/);
  await expect(next.locator(".stamp")).toHaveText(/\d:\d\d/);

  // Going back through today, the day shows as any other does: "Today", while the reader
  // moves, and gone a moment after they stop. (It showed nothing there once, which looked
  // the same as its not working.)
  const scroller = u.locator(".messages");
  const chip = u.locator(".day-chip span");
  // (By the wheel, as a reader goes: only a move by hand takes the view from the end. One
  // made from the page's script was undone when the page drew something anew before the
  // word of that scroll came, as in WebKit it did, what was just said still coming in.)
  await wheelUpFromEnd(u, 400);
  await expect(messages(u).getByText("line 60 of the day")).not.toBeInViewport();
  // (And a little further, so that it is looked for while the reader moves.)
  await scroller.evaluate((el) => el.scrollBy(0, -100));
  await expect(chip).toBeVisible();
  await expect(chip).toHaveText("Today");
  if (process.env.SHOTS) {
    // (Once it has faded in.)
    await u.waitForTimeout(200);
    await u.screenshot({ path: "../.lab/shots/day-label-today.png" });
  }
  await expect(chip).toBeHidden({ timeout: 3000 });
  // A day later the same messages were said yesterday, and the day shows while the reader
  // goes back, and goes when they stop.
  await u.clock.setFixedTime(new Date(Date.now() + 24 * 60 * 60 * 1000));
  await scroller.evaluate((el) => el.scrollBy(0, -100));
  await expect(chip).toBeVisible();
  await expect(chip).toHaveText("Yesterday");
  await expect(chip).toBeHidden({ timeout: 3000 });
  await scroller.evaluate((el) => el.scrollBy(0, -100));
  await expect(chip).toBeVisible();
  // Back at the end it does not come.
  await u.getByRole("button", { name: "Jump to the latest message" }).click();
  await expect(messages(u).getByText("and another")).toBeInViewport();
  await expect(chip).toBeHidden({ timeout: 3000 });
  await u.waitForTimeout(500);
  await expect(chip).toBeHidden();
});

// A room keeps messages pinned: pinned from what can be done with a message, listed
// from the room's header as they read now, and gone to with a click.
test("a message is pinned, found among the pinned ones, gone to and unpinned", async ({ browser }) => {
  const run = runId();
  const ilse = await register(`ilse${run}`);
  const i = await openPage(browser);
  await signIn(i, ilse);
  await startNew(i, "New room");
  await i.getByLabel("Room name").fill(`Kiln rules ${run}`);
  await i.getByRole("button", { name: "Create room" }).click();
  await expect(composer(i)).toBeEnabled();
  await say(i, "never open it hot");
  for (let n = 1; n <= 30; n++) await say(i, `small talk ${n}`);
  await expect(messages(i).getByText("small talk 30")).toBeInViewport();
  const rule = messages(i).getByRole("listitem").filter({ hasText: "never open it hot" });
  const header = i.locator(".room > header");
  await expect(header.getByRole("button", { name: /pinned message/ })).toHaveCount(0);

  await rule.scrollIntoViewIfNeeded();
  await rule.locator(".text").first().hover();
  await rule.getByRole("button", { name: "More", exact: true }).click();
  await i.getByRole("menu", { name: "Message actions" }).getByRole("menuitem", { name: "Pin", exact: true }).click();
  await expect(header.getByRole("button", { name: "1 pinned message" })).toBeVisible();

  // The room's info has a row for what is pinned, how many before its chevron, as in Element
  // X: it opens the same list, in the info's place.
  const info = await roomInfo(i);
  const pinnedRow = info.getByRole("button", { name: /^Pinned messages/ });
  await expect(pinnedRow.locator(".list-row-aside")).toHaveText("1");
  await pinnedRow.click();
  await expect(info).toHaveCount(0);
  const pinned = i.getByRole("complementary", { name: "Pinned messages" });
  await expect(pinned.getByRole("listitem")).toContainText("never open it hot");
  await pinned.getByRole("button", { name: "Close" }).click();

  // From the list of what is pinned, a click leads to the message.
  await messages(i).getByText("small talk 30").scrollIntoViewIfNeeded();
  await expect(rule).not.toBeInViewport();
  await header.getByRole("button", { name: "1 pinned message" }).click();
  await expect(pinned.getByRole("listitem")).toHaveCount(1);
  await expect(pinned.getByRole("listitem")).toContainText("never open it hot");
  await pinned.getByRole("button", { name: /never open it hot/ }).click();
  await expect(rule).toBeInViewport();
  await expect(rule).toHaveClass(/found/);

  // Corrected, it is listed as it reads now, marked as corrected as in the conversation:
  // at once, with
  // the list open beside it, and when the list is opened again.
  await rule.locator(".text").first().hover();
  await rule.getByRole("button", { name: "Edit" }).click();
  await expect(composer(i)).toHaveValue("never open it hot");
  await composer(i).fill("never open it while hot");
  await i.getByRole("button", { name: "Save" }).click();
  const corrected = messages(i).getByRole("listitem").filter({ hasText: "never open it while hot" });
  await expect(corrected).toContainText("(edited)");
  await expect(pinned.getByRole("listitem")).toHaveCount(1);
  await expect(pinned.getByRole("listitem")).toContainText("never open it while hot");
  await expect(pinned.getByRole("listitem").locator(".edited")).toHaveText("(edited)");
  await pinned.getByRole("button", { name: "Close" }).click();
  await expect(pinned).toHaveCount(0);
  await header.getByRole("button", { name: "1 pinned message" }).click();
  await expect(pinned.getByRole("button", { name: /never open it while hot/ })).toContainText("(edited)");

  // Unpinned, it is in no list, and the button in the header goes with the last one.
  await pinned.getByRole("button", { name: "Unpin" }).click();
  await expect(pinned.getByText("Nothing is pinned here any more.")).toBeVisible();
  await expect(header.getByRole("button", { name: /pinned message/ })).toHaveCount(0);
  // Nor has the room's info a row for it.
  await roomInfo(i);
  await expect(info.getByRole("button", { name: "Files" })).toBeVisible();
  await expect(info.getByRole("button", { name: /^Pinned messages/ })).toHaveCount(0);
});

// How a room is run is set from its details, by those its rules let; a role is given from
// a member's own panel.
test("a room's settings and a member's role are changed by who may", async ({ browser }) => {
  const run = runId();
  const yke = await register(`ykr${run}`);
  const zoe = await register(`zor${run}`);
  const token = await apiToken(yke);
  const server = yke.userId.split(":").slice(1).join(":");
  const name = `Wheel room ${run}`;
  await createPublicRoom(token, name, `wheel-set-${run}`, "Throwing");
  const y = await openPage(browser);
  const z = await openPage(browser);
  await signIn(y, yke);
  await signIn(z, zoe);
  await row(y, name).click();
  await startNew(z, "Join a room");
  await z.getByLabel("Room name or address").fill(`#wheel-set-${run}:${server}`);
  await z.getByRole("button", { name: `Join #wheel-set-${run}:${server}` }).click();
  await expect(z.locator(".room > header").getByRole("heading", { name })).toBeVisible();
  await say(z, "may I help run this?");
  const settingsOf = (page: Page) => roomInfo(page, "Settings");
  // Who may join and who may read: radio rows under their headers, each a sentence.
  const joining = (settings: Locator) => settings.getByRole("group", { name: "Who may join" });
  const reading = (settings: Locator) => settings.getByRole("group", { name: "Who may read what was said before" });

  // A guest sees how the room is run, and can change none of it.
  const atZoe = await settingsOf(z);
  await expect(joining(atZoe).getByRole("radio", { name: "Anyone who has the address or finds the room" })).toBeChecked();
  for (const choice of await joining(atZoe).getByRole("radio").all()) await expect(choice).toBeDisabled();
  await expect(atZoe.getByLabel("Invite people")).toBeDisabled();
  await atZoe.getByRole("button", { name: "Close" }).click();

  // Yke, whose room it is, changes it: each choice holds at once and is there on a new look.
  let atYke = await settingsOf(y);
  await expect(atYke.getByLabel("Room address")).toHaveValue(`#wheel-set-${run}:${server}`);
  await joining(atYke).getByRole("radio", { name: "Only people who are invited" }).check();
  await expect(joining(atYke).getByRole("radio", { name: "Only people who are invited" })).toBeEnabled();
  await reading(atYke).getByRole("radio", { name: "Members, from when they joined" }).check();
  await expect(reading(atYke).getByRole("radio", { name: "Members, from when they joined" })).toBeEnabled();
  await atYke.getByLabel("Invite people").selectOption("moderator");
  await expect(atYke.getByLabel("Invite people")).toBeEnabled();
  await atYke.getByLabel("Room address").fill(`#wheel-moved-${run}:${server}`);
  await atYke.getByRole("button", { name: "Save address" }).click();
  await expect(atYke.getByRole("button", { name: "Save address" })).toHaveCount(0);
  await expect(atYke.getByText("Not encrypted.")).toBeVisible();
  await atYke.getByRole("button", { name: "Switch encryption on…" }).click();
  await atYke.getByRole("alertdialog", { name: "Switch encryption on?" }).getByRole("button", { name: "Switch on" }).click();
  await expect(atYke.getByText("Encrypted end to end. That cannot be switched off.")).toBeVisible();
  await atYke.getByRole("button", { name: "Close" }).click();
  atYke = await settingsOf(y);
  await expect(joining(atYke).getByRole("radio", { name: "Only people who are invited" })).toBeChecked();
  await expect(reading(atYke).getByRole("radio", { name: "Members, from when they joined" })).toBeChecked();
  await expect(atYke.getByLabel("Invite people")).toHaveValue("moderator");
  await expect(atYke.getByLabel("Room address")).toHaveValue(`#wheel-moved-${run}:${server}`);
  await atYke.getByRole("button", { name: "Close" }).click();

  // Zoe is made a moderator, from her own panel; then some of the room is hers to run.
  await messages(y).getByRole("button", { name: zoe.name }).first().click();
  const about = y.getByRole("complementary", { name: `About ${zoe.name}` });
  await about.getByRole("radiogroup", { name: "Role" }).getByRole("radio", { name: "Moderator" }).click();
  await expect(about.getByText("Moderator", { exact: true }).first()).toBeVisible();
  await expect(async () => {
    const now = await settingsOf(z);
    try {
      await expect(joining(now).getByRole("radio").first()).toBeEnabled({ timeout: 1000 });
      // The levels themselves stay with the admins.
      await expect(now.getByLabel("Invite people")).toBeDisabled();
    } finally {
      await now.getByRole("button", { name: "Close" }).click();
    }
  }).toPass({ timeout: 20_000 });
});

// A poll: asked with a command, voted in with a click, and ended by the one who asked.
test("a poll is asked, voted in and ended", async ({ browser }) => {
  const run = runId();
  const yke = await register(`yke${run}`);
  const zoe = await register(`zoe${run}`);
  const token = await apiToken(yke);
  const name = `Kiln day ${run}`;
  await createPublicRoom(token, name, `kiln-day-${run}`, "Firing");
  const server = yke.userId.split(":").slice(1).join(":");
  const y = await openPage(browser);
  const z = await openPage(browser);
  await signIn(y, yke);
  await signIn(z, zoe);
  await row(y, name).click();
  await startNew(z, "Join a room");
  await z.getByLabel("Room name or address").fill(`#kiln-day-${run}:${server}`);
  await z.getByRole("button", { name: `Join #kiln-day-${run}:${server}` }).click();
  await expect(z.locator(".room > header").getByRole("heading", { name })).toBeVisible();

  // One answer is no poll: the command says what it needs, and nothing is sent.
  await composer(y).fill("/poll Which day? | Friday");
  await composer(y).press("Enter");
  await expect(y.getByText(/needs a question and two to twenty answers/)).toBeVisible();
  await composer(y).fill("/poll Which day? | Friday | Saturday");
  await composer(y).press("Enter");
  await expect(composer(y)).toHaveValue("");

  const asked = y.getByRole("group", { name: "Poll: Which day?" });
  const seen = z.getByRole("group", { name: "Poll: Which day?" });
  await expect(seen.getByRole("button", { name: /Friday/ })).toBeVisible();
  await expect(seen).toContainText("No votes yet.");
  // Only the one who asked may end it.
  await expect(seen.getByRole("button", { name: "End the poll" })).toHaveCount(0);

  await seen.getByRole("button", { name: /Friday/ }).click();
  await expect(seen.getByRole("button", { name: /Friday/ })).toHaveAttribute("aria-pressed", "true");
  await expect(asked).toContainText("1 person voted.");
  await expect(asked.getByRole("button", { name: /Friday/ })).toContainText("1");
  // A second thought takes the place of the first.
  await seen.getByRole("button", { name: /Saturday/ }).click();
  await expect(asked.getByRole("button", { name: /Saturday/ })).toContainText("1");
  await expect(asked.getByRole("button", { name: /Friday/ })).toContainText("0");
  await expect(asked).toContainText("1 person voted.");

  await asked.getByRole("button", { name: "End the poll" }).click();
  await expect(seen).toContainText("The poll has ended. 1 person voted.");
  await expect(seen.getByRole("button", { name: /Saturday/ })).toBeDisabled();
  await expect(asked.getByRole("button", { name: "End the poll" })).toHaveCount(0);

  // One asked from the attach panel, as Element has it: several answers may be chosen, and
  // who chose what is kept until it has ended. A field more comes as the last is filled.
  await y.getByRole("button", { name: "Attach" }).click();
  await y.getByRole("dialog", { name: "Attach" }).getByRole("button", { name: "Poll" }).click();
  const making = y.getByRole("dialog", { name: "Poll" });
  await expect(making.getByRole("button", { name: "Ask" })).toBeDisabled();
  await making.getByLabel("Question", { exact: true }).fill("Which glazes?");
  await making.getByLabel("Answer 1", { exact: true }).fill("celadon");
  await making.getByLabel("Answer 2", { exact: true }).fill("tenmoku");
  await making.getByLabel("Answer 3", { exact: true }).fill("shino");
  await expect(making.getByLabel("Answer 4", { exact: true })).toHaveValue("");
  await making.getByRole("checkbox", { name: "Several answers may be chosen" }).check();
  await making.getByRole("checkbox", { name: /^Results only when the poll has ended/ }).check();
  await making.getByRole("button", { name: "Ask" }).click();
  await expect(making).toHaveCount(0);
  await expect(y.getByRole("group", { name: "Poll: Which glazes?" })).toBeVisible();
  const glazes = z.getByRole("group", { name: "Poll: Which glazes?" });
  await expect(glazes.getByRole("button", { name: /shino/ })).toBeVisible();
  await expect(glazes).toContainText("Who chose what is shown when the poll ends. Choose up to 3.");
});

// The commands of IRC and of other Matrix clients, written where a message is written.
test("commands: /topic, /invite, /kick, /nick, /part, /join and /msg", async ({ browser }) => {
  const run = runId();
  const olga = await register(`olga${run}`);
  const pete = await register(`pete${run}`);
  const o = await openPage(browser);
  const p = await openPage(browser);
  await signIn(o, olga);
  await signIn(p, pete);

  const roomName = `Wheel ${run}`;
  await startNew(o, "New room");
  await o.getByLabel("Room name").fill(roomName);
  await o.getByRole("button", { name: "Create room" }).click();
  await expect(o.getByRole("heading", { name: roomName })).toBeVisible();
  const command = async (page: Page, text: string) => {
    await composer(page).fill(text);
    await composer(page).press("Enter");
    await expect(composer(page)).toHaveValue("");
  };

  // A topic and a new name for the room; neither goes out as a message.
  await command(o, "/topic Throwing on Thursdays");
  await expect(o.getByText("Only you · Throwing on Thursdays")).toBeVisible();
  const renamed = `Wheel and kiln ${run}`;
  await command(o, `/roomname ${renamed}`);
  await expect(o.getByRole("heading", { name: renamed })).toBeVisible();
  await expect(messages(o).getByText("/topic")).toHaveCount(0);

  // "/help" lists them all.
  await command(o, "/help");
  const help = o.getByRole("dialog", { name: "Commands" });
  await expect(help.getByText("/kick @user:server [reason]")).toBeVisible();
  await expect(help.getByText("Says what you do", { exact: false })).toBeVisible();
  await help.getByRole("button", { name: "Close" }).click();
  await expect(help).toHaveCount(0);

  // A command that lacks something says what, and stays in the box.
  await composer(o).fill("/invite pete");
  await composer(o).press("Enter");
  await expect(o.getByText("/invite needs who it is about, by their Matrix ID: @name:server")).toBeVisible();
  await expect(composer(o)).toHaveValue("/invite pete");

  // Pete is invited, joins, and is taken out again with a reason.
  await command(o, `/invite ${pete.userId}`);
  await expandSection(p, "Invites");
  await row(p, renamed).click();
  await p.getByRole("button", { name: "Accept" }).click();
  await expect(composer(p)).toBeEnabled();
  await expect(o.getByText("2 people · Throwing on Thursdays")).toBeVisible();
  await command(o, `/kick ${pete.userId} clay on the ceiling`);
  await expect(messages(o).getByText(`You removed ${pete.name}: clay on the ceiling`)).toBeVisible();
  await expect(o.getByText("Only you · Throwing on Thursdays")).toBeVisible();

  // A name for oneself, as others see it everywhere.
  await command(o, "/nick Olga Wheel");
  await expect(o.getByTitle("Account", { exact: true })).toContainText("Olga Wheel");

  // The conversation with one person, with the first words for it; it is gone to.
  await command(o, `/msg ${pete.userId} sorry about that`);
  await expect(o.locator(".room > header").getByRole("heading", { name: pete.name })).toBeVisible();
  await expect(messages(o).getByText("sorry about that")).toBeVisible();
  await expandSection(p, "Invites");
  await row(p, "Olga Wheel").click();
  await p.getByRole("button", { name: "Accept" }).click();
  await expect(messages(p).getByText("sorry about that")).toBeVisible();

  // Leaving the room one is in leads back to the list, where it is no more.
  await row(o, renamed).click();
  await composer(o).fill("/part");
  await composer(o).press("Enter");
  await expect(row(o, renamed)).toHaveCount(0);
  await expect(o.getByRole("heading", { name: renamed })).toHaveCount(0);
});

// A session the server no longer takes (a tester, 7 December 2026: the page went on asking
// with it, and showed errors, until the browser's storage was cleared by hand). The server
// says which of two it is (M_UNKNOWN_TOKEN): signed out, the device gone, and the account is
// let go of here; or a "soft logout", the device kept, and the user signs in again as the
// same device, which keeps its keys and what it holds. Neither is a failure to reach the
// server, which signs nobody out. The same on Android (SignInAgainTest) and iOS
// (SignInAgainTests); the core's part is in tests/lab.rs (session_end_*).

/** Counts the requests the page's browser profile sends with `token`: the core's worker's among them. */
function requestsWith(page: Page, token: string): () => number {
  let count = 0;
  page.context().on("request", (request) => {
    if (request.headers().authorization === `Bearer ${token}`) count++;
  });
  return () => count;
}

/** Waits a while, and fails if a request with the token `sent` counts went out meanwhile. */
async function noMoreRequests(page: Page, sent: () => number) {
  const before = sent();
  await page.waitForTimeout(5000);
  expect(sent(), "requests with a token the server refused").toBe(before);
}

/** Deletes a device of `user` as another device of theirs does: with the password. */
async function deleteDevice(user: User, deviceId: string) {
  const token = await apiToken(user);
  const url = `${LAB}/_matrix/client/v3/devices/${encodeURIComponent(deviceId)}`;
  const ask = (body: unknown) =>
    fetch(url, { method: "DELETE", headers: { authorization: `Bearer ${token}`, "content-type": "application/json" }, body: JSON.stringify(body) });
  let answer = await ask({});
  if (answer.status === 401) {
    const { session } = (await answer.json()) as { session?: string };
    answer = await ask({ auth: { type: "m.login.password", identifier: { type: "m.id.user", user: user.name }, password: user.password, session } });
  }
  expect(answer.status, await answer.clone().text()).toBe(200);
}

/** The signing key of a device of `user`, as the server gives it to everyone else. */
async function deviceKey(user: User, token: string, deviceId: string): Promise<string | undefined> {
  const answer = await fetch(`${LAB}/_matrix/client/v3/keys/query`, {
    method: "POST",
    headers: { authorization: `Bearer ${token}`, "content-type": "application/json" },
    body: JSON.stringify({ device_keys: { [user.userId]: [deviceId] } }),
  });
  expect(answer.status).toBe(200);
  const body = (await answer.json()) as { device_keys: Record<string, Record<string, { keys: Record<string, string> }>> };
  return body.device_keys[user.userId]?.[deviceId]?.keys[`ed25519:${deviceId}`];
}

/** The devices of `user` whose keys the server gives to everyone else: those that can be sent what is encrypted. */
async function devicesWithKeys(token: string, user: User): Promise<string[]> {
  const answer = await fetch(`${LAB}/_matrix/client/v3/keys/query`, {
    method: "POST",
    headers: { authorization: `Bearer ${token}`, "content-type": "application/json" },
    body: JSON.stringify({ device_keys: { [user.userId]: [] } }),
  });
  expect(answer.status).toBe(200);
  const body = (await answer.json()) as { device_keys: Record<string, Record<string, unknown>> };
  return Object.keys(body.device_keys[user.userId] ?? {});
}

/**
 * Has the lab server's answer to every request with `token` be a soft logout: 401
 * M_UNKNOWN_TOKEN with `soft_logout`. Neither lab server gives that for a session without
 * refresh tokens, as a password sign-in is: only for a token that ran out. Every other
 * token, the one of a new sign-in among them, goes to the server as it is.
 */
async function signOutSoftly(page: Page, token: string): Promise<() => number> {
  let refused = 0;
  await page.context().route(
    (url) => url.origin === new URL(LAB).origin,
    (route) => {
      if (route.request().headers().authorization !== `Bearer ${token}`) return route.continue();
      refused++;
      return route.fulfill({ status: 401, json: { errcode: "M_UNKNOWN_TOKEN", error: "Token expired", soft_logout: true } });
    },
  );
  return () => refused;
}

test("a session whose device was deleted while the page was closed leads to the sign-in form, and nothing more is asked with it", async ({ browser }) => {
  const user = await register(`gone${runId()}`);
  const page = await openPage(browser);
  await signIn(page, user);
  const saved = await keptSession(page);
  await page.evaluate(() => localStorage.setItem("smaltino.test-unrelated", "kept"));
  await page.goto("about:blank");
  await deleteDevice(user, saved.device_id);

  const stale = requestsWith(page, saved.access_token);
  await page.goto("/");
  await expect(page.getByLabel("Password")).toBeVisible();
  await expect(page.getByRole("alert")).toContainText("This device was signed out");
  expect(stale()).toBeGreaterThan(0);
  await noMoreRequests(page, stale);
  // The account is let go of, and its databases with it; nothing else of the site's.
  expect(await page.evaluate(() => Object.keys(JSON.parse(localStorage.getItem("smaltino.sessions") ?? "{}")))).toEqual([]);
  expect(await page.evaluate(() => localStorage.getItem("smaltino.test-unrelated"))).toBe("kept");
  await page.reload();
  await expect(page.getByLabel("Password")).toBeVisible();
  await expect.poll(() => localDatabases(page).then((names) => names.filter((name) => name.includes(saved.store)))).toEqual([]);

  // A new sign-in is a new device, and the old token is not heard of again.
  await signIn(page, user);
  expect((await keptSession(page)).device_id).not.toBe(saved.device_id);
  await noMoreRequests(page, stale);
});

test("after a soft logout the account signs in again as the same device, with its keys and what it holds", async ({ browser }) => {
  const user = await register(`soft${runId()}`);
  await createEncryptedRoom(await apiToken(user), "Glaze notes", []);
  const page = await openPage(browser);
  await signIn(page, user);
  await openRow(page, "Glaze notes");
  await say(page, "fired at cone six");
  await expect(messages(page).getByText("fired at cone six")).toBeVisible();
  const saved = await keptSession(page);
  const own = () => localDatabases(page).then((names) => names.filter((name) => name.includes(saved.store)).sort());
  const databases = await own();
  expect(databases.length).toBeGreaterThan(0);
  const looker = await apiToken(user);
  await expect.poll(() => deviceKey(user, looker, saved.device_id)).toBeTruthy();
  const key = await deviceKey(user, looker, saved.device_id);

  await page.goto("about:blank");
  const refused = await signOutSoftly(page, saved.access_token);
  await page.goto("/");
  // The form for this account only: its server and its name are given, the password asked.
  await expect(page.getByLabel("Password")).toBeVisible();
  await expect(page.getByRole("alert")).toContainText("Sign in again to go on");
  await expect(page.getByLabel("Username")).toHaveValue(user.userId);
  await expect(page.getByLabel("Username")).not.toBeEditable();
  expect(refused()).toBeGreaterThan(0);
  await noMoreRequests(page, refused);
  // Nothing was let go of, and a reload asks the server nothing with the old token.
  expect(await own()).toEqual(databases);
  await page.reload();
  await expect(page.getByRole("alert")).toContainText("Sign in again to go on");
  await noMoreRequests(page, refused);

  await page.getByLabel("Password").fill("not the password");
  await page.getByRole("button", { name: "Sign in", exact: true }).click();
  await expect(page.getByRole("alert")).not.toContainText("Sign in again to go on");
  await page.getByLabel("Password").fill(user.password);
  await page.getByRole("button", { name: "Sign in", exact: true }).click();
  await expect(page.getByRole("navigation", { name: "Rooms" })).toBeVisible();
  const again = await keptSession(page);
  expect(again.device_id).toBe(saved.device_id);
  expect(again.store).toBe(saved.store);
  expect(again.access_token === saved.access_token).toBe(false);
  expect(await own()).toEqual(databases);
  // The same keys: not made anew, nor given to the server again.
  expect(await deviceKey(user, looker, saved.device_id)).toBe(key);
  await openRow(page, "Glaze notes");
  await expect(messages(page).getByText("fired at cone six")).toBeVisible();
  await say(page, "and again at cone five");
  await expect(messages(page).getByText("and again at cone five")).toBeVisible();
  await page.reload();
  await expect(page.getByRole("navigation", { name: "Rooms" })).toBeVisible();
  await noMoreRequests(page, refused);
});

test("a server out of reach, or answering 5xx and 429, signs nobody out", async ({ browser }) => {
  const user = await register(`outage${runId()}`);
  const page = await openPage(browser);
  await signIn(page, user);
  const saved = await keptSession(page);
  await page.goto("about:blank");
  // Unreachable first, then failing in each of the ways a busy server fails, then back.
  const failures = ["unreachable", "unreachable", "unreachable", "503", "502", "500", "429", "429"];
  let failed = 0;
  let back = false;
  await page.context().route(
    (url) => url.origin === new URL(LAB).origin,
    (route) => {
      if (back) return route.continue();
      const how = failures[failed++ % failures.length]!;
      if (how === "unreachable") return route.abort("internetdisconnected");
      if (how === "429") return route.fulfill({ status: 429, headers: { "retry-after": "1" }, json: { errcode: "M_LIMIT_EXCEEDED", error: "Too many requests", retry_after_ms: 1000 } });
      return route.fulfill({ status: Number(how), body: "Bad gateway" });
    },
  );
  await page.goto("/");
  await expect(page.getByRole("navigation", { name: "Rooms" })).toBeVisible();
  await expect.poll(() => failed).toBeGreaterThan(failures.length);
  await page.waitForTimeout(3000);
  await expect(page.getByLabel("Password")).toHaveCount(0);
  back = true;
  // What happens meanwhile comes in without a sign-in or a reload.
  await createPlainRoom(await apiToken(user), "Back online");
  await expect(row(page, "Back online")).toBeVisible({ timeout: 60_000 });
  expect((await keptSession(page)).access_token === saved.access_token).toBe(true);
  await page.reload();
  await expect(page.getByRole("navigation", { name: "Rooms" })).toBeVisible();
  await expect(row(page, "Back online")).toBeVisible();
});

/** Signs `user` in to a further account, from the account on screen. */
async function addAccount(page: Page, user: User) {
  await page.getByTitle("Account", { exact: true }).click();
  await page.getByRole("tab", { name: "Profile" }).click();
  await page.getByRole("button", { name: "Add account" }).click();
  await page.getByLabel("Server").fill(LAB);
  await page.getByLabel("Username").fill(user.name);
  await page.getByLabel("Password").fill(user.password);
  await page.getByRole("button", { name: "Sign in" }).click();
  await expect(page.getByTitle("Account", { exact: true }).locator(".me-name")).toHaveText(user.name, { timeout: 30_000 });
}

test("one account's session ending leaves the browser's other accounts as they are", async ({ browser }) => {
  const run = runId();
  const ann = await register(`ann${run}`), ben = await register(`ben${run}`);
  await createPlainRoom(await apiToken(ann), "Ann's kiln");
  const page = await openPage(browser);
  await signIn(page, ann);
  const annSession = await keptSession(page);
  await addAccount(page, ben);
  const benSession = await keptSession(page);

  // Ben's device deleted, from elsewhere: the sign-in form, with the way back to Ann.
  await page.goto("about:blank");
  await deleteDevice(ben, benSession.device_id);
  const benStale = requestsWith(page, benSession.access_token);
  await page.goto("/");
  await expect(page.getByLabel("Password")).toBeVisible();
  await expect(page.getByRole("alert")).toContainText("This device was signed out");
  // (By her name, or by her user ID where the app had not learned her name yet: a check
  // under load, 8 December.)
  await page.getByRole("button", { name: new RegExp(`^Back to @?${ann.name}`) }).click();
  await expect(page.getByTitle("Account", { exact: true }).locator(".me-name")).toHaveText(ann.name, { timeout: 30_000 });
  await expect(row(page, "Ann's kiln")).toBeVisible();
  expect((await keptSession(page)).access_token === annSession.access_token).toBe(true);
  await page.getByTitle("Account", { exact: true }).click();
  await page.getByRole("tab", { name: "Profile" }).click();
  await expect(page.getByRole("list", { name: "Other accounts" })).toHaveCount(0);
  await page.getByRole("button", { name: "Close" }).click();
  await noMoreRequests(page, benStale);

  // Ben again, and then a soft logout of his: his form, and Ann one step away all the while.
  await addAccount(page, ben);
  const benAgain = await keptSession(page);
  await page.goto("about:blank");
  const refused = await signOutSoftly(page, benAgain.access_token);
  await page.goto("/");
  await expect(page.getByRole("alert")).toContainText("Sign in again to go on");
  await expect(page.getByLabel("Username")).toHaveValue(ben.userId);
  await page.getByRole("button", { name: new RegExp(`^Back to @?${ann.name}`) }).click();
  await expect(page.getByTitle("Account", { exact: true }).locator(".me-name")).toHaveText(ann.name, { timeout: 30_000 });
  await expect(row(page, "Ann's kiln")).toBeVisible();
  expect((await keptSession(page)).access_token === annSession.access_token).toBe(true);
  await noMoreRequests(page, refused);
  // Ben is still among the accounts, and choosing him asks for his password again. (By his
  // name, or by his user ID: the app asks for his name as he comes on screen, and the test
  // takes him away a moment later. Against a quick server the answer is not in by then, and
  // never comes, as his session has ended: 9 December, every time when run alone.)
  await page.getByTitle("Account", { exact: true }).click();
  await page.getByRole("tab", { name: "Profile" }).click();
  await page.getByRole("button", { name: new RegExp(`^Switch to @?${ben.name}`) }).click();
  await expect(page.getByLabel("Username")).toHaveValue(ben.userId);
  await expect(page.getByRole("alert")).toContainText("Sign in again to go on");
  // Or he is let go of instead, and what his device held with him.
  await page.getByRole("button", { name: "Sign out instead" }).click();
  await expect(page.getByTitle("Account", { exact: true }).locator(".me-name")).toHaveText(ann.name, { timeout: 30_000 });
  expect((await keptSession(page)).access_token === annSession.access_token).toBe(true);
  await expect.poll(() => localDatabases(page).then((names) => names.filter((name) => name.includes(benAgain.store)))).toEqual([]);
  expect(await page.evaluate(() => Object.keys(JSON.parse(localStorage.getItem("smaltino.sessions") ?? "{}")))).toEqual([ann.userId]);
  await noMoreRequests(page, refused);
});

test("devices: grouped by whether they are verified, a new sign-in vouched for, several signed out at once", async ({ browser }) => {
  const run = runId();
  const kira = await register(`kira${run}`);
  const first = await openPage(browser);
  await signIn(first, kira);

  // The account's devices: so far only this one, which the account vouches for (green), and
  // which cannot be chosen to be signed out.
  await first.getByTitle("Account", { exact: true }).click();
  await first.getByRole("tab", { name: "Devices" }).click();
  const panel = first.getByRole("tabpanel", { name: "Devices" });
  const here = panel.getByRole("list", { name: "This device" });
  const vouched = panel.getByRole("list", { name: "Verified devices" });
  const others = panel.getByRole("list", { name: "Devices not verified" });
  await expect(here.getByRole("listitem")).toHaveCount(1);
  await expect(here).toContainText("Verified");
  await expect(here.locator(".list-row-mark.good")).toHaveCount(1);
  await expect(here.getByRole("checkbox")).toHaveCount(0);
  await expect(panel.getByText("No other devices are signed in.")).toBeVisible();

  // A second sign-in shows up among those not verified, in red.
  const second = await openPage(browser);
  await signIn(second, kira);
  const other = others.getByRole("listitem");
  await expect(other).toHaveCount(1);
  await expect(other).toContainText("Not verified");
  await expect(other.locator(".list-row-mark.error")).toHaveCount(1);
  const colour = (mark: Locator) => mark.evaluate((el) => getComputedStyle(el).color);
  expect(await colour(other.locator(".list-row-mark"))).not.toBe(await colour(here.locator(".list-row-mark")));

  // The first device offers to compare emoji with it; the second is told and accepts.
  await other.getByRole("button", { name: "Verify: smaltino web" }).click();
  await expect(first.getByRole("dialog").getByRole("status")).toContainText("Accept the request on the device you are verifying");
  await expect(second.getByText("Another device offers to verify this one.")).toBeVisible();
  await second.getByRole("button", { name: "Respond" }).click();
  await expect(second.getByText("offers to verify this one: ")).toContainText("smaltino web");
  await second.getByRole("button", { name: "Accept" }).click();
  const emoji = (page: Page) => page.getByRole("list", { name: "Emoji to compare" }).getByRole("listitem");
  await expect(emoji(first)).toHaveCount(7);
  await expect(emoji(second)).toHaveCount(7);
  expect(await emoji(second).allInnerTexts()).toEqual(await emoji(first).allInnerTexts());
  await first.getByRole("button", { name: "They match" }).click();
  await second.getByRole("button", { name: "They match" }).click();
  for (const page of [first, second]) {
    await expect(page.getByRole("dialog").getByRole("status")).toContainText("verified each other");
    await page.getByRole("button", { name: "Continue" }).click();
  }

  // The second device is among the verified ones now, in green, and is no longer asked to verify.
  await expect(vouched.getByRole("listitem")).toHaveCount(1);
  await expect(vouched.locator(".list-row-mark.good")).toHaveCount(1);
  await expect(others).toHaveCount(0);
  await second.getByRole("button", { name: "Close" }).click();
  await expect(second.getByRole("button", { name: "Verify", exact: true })).toHaveCount(0);

  // A third sign-in, not verified. All that are not verified are chosen at once, and the
  // verified second one besides; signing them out together takes the account's password.
  const third = await openPage(browser);
  await signIn(third, kira);
  await expect(others.getByRole("listitem")).toHaveCount(1);
  await panel.getByRole("checkbox", { name: "Select all" }).check();
  await vouched.getByRole("checkbox", { name: "Select: smaltino web" }).check();
  await expect(panel.getByText("2 devices selected")).toBeVisible();
  if (process.env.SHOTS) await first.screenshot({ path: "../.lab/shots/devices-desktop.png" });
  // Asked in a dialog, with the password (as on Android): a wrong one is refused there, which
  // stays; Cancel leaves the devices chosen.
  await panel.getByRole("button", { name: "Sign out 2 devices" }).click();
  const asked = first.getByRole("alertdialog", { name: "Sign out 2 devices" });
  await expect(asked.getByRole("button", { name: "Sign out", exact: true })).toBeDisabled();
  await asked.getByRole("button", { name: "Cancel" }).click();
  await expect(asked).toHaveCount(0);
  await expect(panel.getByText("2 devices selected")).toBeVisible();
  await panel.getByRole("button", { name: "Sign out 2 devices" }).click();
  const password = asked.getByLabel("Your password, to sign these devices out");
  await password.fill("not the password");
  await password.press("Enter");
  await expect(asked.getByRole("alert")).toContainText("not this account's password");
  await password.fill(kira.password);
  await asked.getByRole("button", { name: "Sign out", exact: true }).click();
  await expect(asked).toHaveCount(0);
  await expect(panel.getByRole("listitem")).toHaveCount(1);
  await expect(panel.getByText("No other devices are signed in.")).toBeVisible();
  await expect(panel.getByRole("group", { name: "Sign out" })).toHaveCount(0);

  // Both notice, and are back at the sign-in form with the reason.
  for (const page of [second, third]) {
    await expect(page.getByLabel("Password")).toBeVisible();
    await expect(page.getByRole("alert")).toContainText("This device was signed out");
    await expect.poll(() => localDatabases(page)).toEqual([]);
  }
});

test("conversation filters keep recent chats together and respect the selected space", async ({ browser }) => {
  const run = runId();
  const ada = await register(`ada${run}`), bo = await register(`bo${run}`);
  const token = await apiToken(ada), other = await apiToken(bo);
  const dm = await createPlainRoom(token, "Direct line", [bo]);
  await joinRoom(other, dm);
  await setAccountData(token, ada.userId, "m.direct", { [bo.userId]: [dm] });
  const kiln = await createPlainRoom(token, "Kiln", [bo]);
  await joinRoom(other, kiln);
  await createSpace(token, "Studio", `studio-${run}`, [kiln], ada.userId.split(":").slice(1).join(":"));
  await createPlainRoom(other, "Invitation to glaze", [ada]);
  await sendRaw(token, dm, { msgtype: "m.text", body: "First" });
  await sendRaw(token, kiln, { msgtype: "m.text", body: "Second" });

  const page = await openPage(browser);
  await signIn(page, ada);
  const quick = (name: typeof conversationFilters[number]) => chooseFilter(page, name);
  const nav = page.getByRole("navigation", { name: "Rooms" });
  await expect(filterButton(page)).toHaveAccessibleName("All conversations");
  await expect(nav.locator(".room-row .list-row-headline")).toHaveText(["Kiln", "Direct line"]);
  await expect(nav.getByTitle("Show Invites")).toContainText("Invites (1)");
  await expandSection(page, "Invites");
  await expect(row(page, "Invitation to glaze")).toBeVisible();

  await row(page, "Direct line").click({ button: "right" });
  await page.getByRole("menuitem", { name: "Add to favourites" }).click();
  await quick("Favourites");
  await expect(nav.locator(".room-row .list-row-headline")).toHaveText(["Direct line"]);
  await quick("DMs");
  await expect(nav.locator(".room-row .list-row-headline")).toHaveText(["Direct line"]);
  await quick("All conversations");
  await expect(nav.getByRole("region", { name: "Conversations" }).locator(".room-row .list-row-headline")).toHaveText(["Kiln", "Direct line"]);
  await quick("DMs");
  const spaces = page.getByRole("group", { name: "Spaces" });
  await spaces.getByRole("button", { name: "Studio" }).click();
  await expect(nav).toContainText("No conversations match this filter.");
  await quick("Rooms");
  await expect(nav.locator(".room-row .list-row-headline")).toHaveText(["Kiln"]);
  await row(page, "Kiln").click();
  await expect(composer(page)).toBeEnabled();

  // A manually marked room belongs under Unread, including when it has no badge count.
  await row(page, "Kiln").click({ button: "right" });
  await page.getByRole("menuitem", { name: "Mark as unread" }).click();
  await quick("Unread");
  await expect(row(page, "Kiln").getByRole("img", { name: "Marked as unread" })).toBeVisible();
  await row(page, "Kiln").click({ button: "right" });
  await page.getByRole("menuitem", { name: "Mark as read" }).click();
  await expect(nav).toContainText("No conversations match this filter.");
  await expect(page.locator(".room > header").getByRole("heading", { name: "Kiln" })).toBeVisible();

  // A real mention outside this space is visible after switching back to all spaces.
  await quick("Mentions");
  await sendRaw(other, dm, { msgtype: "m.text", body: ada.userId, "m.mentions": { user_ids: [ada.userId] } });
  await expect(nav).toContainText("No conversations match this filter.");
  await spaces.getByRole("button", { name: "All spaces", exact: true }).click();
  await expect(nav.locator(".room-row .list-row-headline")).toHaveText(["Direct line"]);
  await row(page, "Direct line").click();
  await expect(composer(page)).toBeEnabled();
  await expect(nav).toContainText("No conversations match this filter.");
  await expect(page.locator(".room > header").getByRole("heading", { name: "Direct line" })).toBeVisible();
});

test("all six room filters are reachable by pointer and keyboard in a narrow sidebar", async ({ browser }) => {
  const ada = await register(`ada${runId()}`);
  const token = await apiToken(ada);
  const page = await openPage(browser);
  await page.addInitScript(() => localStorage.setItem("smaltino.rooms-grouped", "yes"));
  await signIn(page, ada);
  const button = filterButton(page);
  const sidebar = page.locator(".sidebar");
  const menu = page.getByRole("menu", { name: "Conversation filters" });
  const edge = sidebar.getByRole("separator", { name: "Width of the list" });
  const item = (name: string) => menu.getByRole("menuitemradio", { name, exact: true });
  await expect(sidebar.getByText("No conversations yet.")).toBeVisible();
  await chooseFilter(page, "Mentions");
  await expect(sidebar.getByText("No conversations match this filter.")).toBeVisible();
  await chooseFilter(page, "All conversations");
  await expect(sidebar.getByText("No conversations yet.")).toBeVisible();
  await createPlainRoom(token, "Weekend plans");
  await createPlainRoom(token, "Design studio");
  await expect(row(page, "Design studio")).toBeVisible();
  await expect(sidebar.getByRole("region", { name: "Conversations" }).locator(".room-row")).toHaveCount(2);
  await expect(sidebar.getByRole("button", { name: "List layout" })).toHaveCount(0);
  await expect(button).toHaveAccessibleName("All conversations");
  if (process.env.SMALTINO_FILTER_SCREENSHOTS) await page.screenshot({ path: `${process.env.SMALTINO_FILTER_SCREENSHOTS}/desktop-list.png` });

  await edge.press("Home");
  await expect(edge).toHaveAttribute("aria-valuenow", "224");
  await button.click();
  await expect(menu.getByRole("menuitemradio")).toHaveText([...conversationFilters]);
  await expect(menu.getByRole("menuitemradio", { checked: true })).toHaveText("All conversations");
  // The choices form one vertical menu fully visible within the narrow list.
  const sidebarBox = (await sidebar.boundingBox())!;
  let previousBottom = 0;
  for (const option of await menu.getByRole("menuitemradio").all()) {
    await expect(option).toBeInViewport({ ratio: 1 });
    const box = (await option.boundingBox())!;
    expect(box.x).toBeGreaterThanOrEqual(sidebarBox.x);
    expect(box.x + box.width).toBeLessThanOrEqual(sidebarBox.x + sidebarBox.width);
    expect(box.y + 1).toBeGreaterThanOrEqual(previousBottom);
    previousBottom = box.y + box.height;
  }
  if (process.env.SMALTINO_FILTER_SCREENSHOTS) await page.screenshot({ path: `${process.env.SMALTINO_FILTER_SCREENSHOTS}/narrow-menu.png` });
  await item("Mentions").click();
  await expect(menu).toHaveCount(0);
  await expect(button).toHaveAccessibleName("Mentions");
  await expect(button).toBeFocused();
  await button.press("ArrowDown");
  await expect(item("Mentions")).toBeChecked();
  await page.keyboard.press("Home");
  await page.keyboard.press("ArrowDown");
  await expect(item("Unread")).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(button).toHaveAccessibleName("Mentions");
  await button.press("Enter");
  await page.keyboard.press("Home");
  await page.keyboard.press("Enter");
  await expect(button).toHaveAccessibleName("All conversations");
  await expect(row(page, "Design studio")).toBeVisible();
});

test("finding a room by its name", async ({ browser }) => {
  const run = runId();
  const ada = await register(`ada${run}`);
  const token = await apiToken(ada);
  for (const name of ["Mosaic workshop", "Kiln schedule", "Glaze recipes"]) await createEncryptedRoom(token, name, []);
  const page = await openPage(browser);
  await signIn(page, ada);
  await expect(row(page, "Glaze recipes")).toBeVisible();
  await row(page, "Mosaic workshop").click();
  await expect(composer(page)).toBeEnabled();

  // One search, as on Android: the list's search icon opens it on its
  // Chats, the conversations whose name has what is typed, in any case.
  const search = page.getByRole("complementary", { name: "Search" });
  const find = search.getByRole("searchbox", { name: "Search" });
  const chats = search.getByRole("list", { name: "Chats" });
  await page.locator(".sidebar").getByRole("button", { name: "Search", exact: true }).click();
  await find.fill("KILN");
  await expect(search.getByRole("radio", { name: "Chats" })).toBeChecked();
  await expect(chats.getByRole("button")).toHaveCount(1);
  await expect(chats).toContainText("Kiln schedule");
  // The list beside it is narrowed down as well; the room that was open stays open.
  await expect(row(page, "Glaze recipes")).toHaveCount(0);
  await expect(page.getByRole("heading", { name: "Mosaic workshop" })).toBeVisible();
  await expect(composer(page)).toBeEnabled();

  await find.fill("slate");
  await expect(search.getByText("No conversation by that name.")).toBeVisible();

  // Opening what was found closes the search, and the whole list is there again.
  await find.fill("glaze");
  await chats.getByRole("button", { name: /Glaze recipes/ }).click();
  await expect(page.getByRole("heading", { name: "Glaze recipes" })).toBeVisible();
  await expect(search).toHaveCount(0);
  for (const name of ["Mosaic workshop", "Kiln schedule", "Glaze recipes"]) await expect(row(page, name)).toBeVisible();
  await expect(page.getByRole("heading", { name: "Glaze recipes" })).toBeVisible();
  await expect(page.getByRole("button", { name: "Show more rooms" })).toHaveCount(0);

  // Where something was said last stands on top.
  const first = page.locator("nav[aria-label=Rooms] .room-row").first();
  for (const name of ["Mosaic workshop", "Kiln schedule"]) {
    await row(page, name).click();
    // Written once the conversation is there to see. (Something sent in the instant before
    // a conversation's past arrives can end up above that past, and then is not its latest:
    // .lab/findings/room-order-after-reload-2026-11-13. A fault of ours or the SDK's that
    // a person is too slow for, and this test, on a loaded machine, was not.)
    await expect(messages(page).getByText("created the room")).toBeVisible();
    await say(page, `the latest words, in ${name}`);
    await expect(first).toContainText(name);
  }
  // An old grouping preference cannot pull a recent room into a separate section.
  await page.evaluate(() => localStorage.setItem("smaltino.rooms-grouped", "yes"));
  await page.reload();
  await expect(page.getByRole("region", { name: "Conversations" })).toBeVisible();
  await expect(first).toContainText("Kiln schedule");

  // What was typed is looked for in what was said as well: the other tab, with the words.
  await page.locator(".sidebar").getByRole("button", { name: "Search", exact: true }).click();
  await find.fill("latest words");
  await search.getByRole("radio", { name: "Messages" }).click();
  await expect(find).toHaveValue("latest words");
  await expect(search.getByRole("list", { name: "Results" }).getByRole("listitem")).toHaveCount(2);
  await search.getByRole("button", { name: "Close" }).click();

  // The edge between the list and the conversation can be moved: with the pointer, and
  // with the arrow keys; the width is kept when the page is loaded again, and a double
  // click puts it back as it came.
  const list = page.locator(".sidebar");
  const edge = page.getByRole("separator", { name: "Width of the list" });
  const width = async () => Math.round((await list.boundingBox())!.width);
  const came = await width();
  const at = (await edge.boundingBox())!;
  await page.mouse.move(at.x + at.width / 2, at.y + 200);
  await page.mouse.down();
  await page.mouse.move(at.x + at.width / 2 + 120, at.y + 210, { steps: 5 });
  await page.mouse.up();
  await expect.poll(width).toBeGreaterThan(came + 100);
  const dragged = await width();
  await edge.focus();
  await page.keyboard.press("ArrowLeft");
  await expect.poll(width).toBe(dragged - 16);
  await page.reload();
  await expect(page.getByRole("region", { name: "Conversations" })).toBeVisible();
  await expect.poll(width).toBe(dragged - 16);
  await edge.dblclick();
  await expect.poll(width).toBe(came);

  // A section folds away under its heading, which then says how many it holds; that is
  // kept too. A room looked for by name is found all the same.
  await expect(row(page, "Kiln schedule")).toBeVisible();
  await row(page, "Kiln schedule").click({ button: "right" });
  await page.getByRole("menuitem", { name: "Mark as low priority" }).click();
  await expandSection(page, "Low priority");
  await page.getByTitle("Hide Low priority").click();
  await expect(row(page, "Kiln schedule")).toHaveCount(0);
  await expect(page.getByTitle("Show Low priority")).toHaveAttribute("aria-expanded", "false");
  await page.reload();
  await expect(page.getByTitle("Show Low priority")).toBeVisible();
  await expect(row(page, "Kiln schedule")).toHaveCount(0);
  await page.locator(".sidebar").getByRole("button", { name: "Search", exact: true }).click();
  await find.fill("Kiln");
  await expect(chats).toContainText("Kiln schedule");
  await search.getByRole("button", { name: "Close" }).click();
  await expect(row(page, "Kiln schedule")).toHaveCount(0);
  await page.getByTitle("Show Low priority").click();
  await expect(row(page, "Kiln schedule")).toBeVisible();
});

// Finding messages by what they say: a panel beside the conversation, and a click on what
// was found goes to it there. The device searches an encrypted room and says so; the
// server searches an unencrypted one, through history the device never loaded.
test("searching a conversation", async ({ browser }) => {
  // Two rooms are filled until their first message scrolls away, which takes most of the
  // time a test usually gets.
  test.setTimeout(120_000);
  const run = runId();
  const una = await register(`una${run}`);
  const vik = await register(`vik${run}`);
  const u = await openPage(browser);
  const v = await openPage(browser);
  await signIn(u, una);
  await signIn(v, vik);

  // An encrypted conversation between the two, long enough for its start to scroll away.
  await startNew(u, "Chat with someone");
  await u.getByLabel("Who do you want to talk to?").fill(vik.userId);
  await u.getByRole("button", { name: vik.userId }).click();
  await expandSection(v, "Invites");
  await row(v, /Invitation from/).click();
  await v.getByRole("button", { name: "Accept" }).click();
  await expect(messages(u).getByText(`${vik.name} joined`)).toBeVisible();
  await say(u, "The kiln is free on Friday");
  // A long message that says what is searched for only near its end.
  const story = `${"The pots went in early and came out late, ".repeat(10)}and in the last firing the manganese ran.`;
  await say(u, story);
  for (let n = 1; n <= 30; n += 1) await say(u, `shelf ${n} is full`);
  // Thirty-one messages through a server that is busy with other tests take their time.
  await expect(messages(v).getByText("shelf 30 is full")).toBeVisible({ timeout: 60_000 });
  const kiln = messages(v).getByRole("listitem").filter({ hasText: "The kiln is free on Friday" });
  await expect(kiln).not.toBeInViewport();

  // Vik searches: every word, in any order, in capitals or not.
  await v.locator(".room > header").getByRole("button", { name: "Search", exact: true }).click();
  const search = v.getByRole("complementary", { name: "Search" });
  await search.getByRole("searchbox").fill("friday KILN");
  const hits = search.getByRole("list", { name: "Results" }).getByRole("listitem");
  await expect(hits).toHaveCount(1);
  await expect(hits).toContainText("The kiln is free on Friday");
  await expect(hits.locator("mark")).toHaveText(["kiln", "Friday"]);
  await expect(search.getByText(/^Searched on this device/)).toBeVisible();
  // Of a long message, what is shown is where it says it, not cut off before.
  await search.getByRole("searchbox").fill("manganese");
  await expect(hits).toHaveCount(1);
  await expect(hits.locator("mark")).toHaveText(["manganese"]);
  await expect(hits.locator("mark")).toBeVisible();
  await expect(hits.locator(".hit-text")).toHaveText(/^….*the last firing the manganese ran\.$/);
  expect((await hits.locator(".hit-text").innerText()).length).toBeLessThan(story.length);
  await search.getByRole("searchbox").fill("friday KILN");
  await expect(hits).toHaveCount(1);

  // A click on what was found brings it into view in the conversation, marked.
  await hits.getByRole("button").click();
  await expect(kiln).toBeInViewport();
  await expect(kiln).toHaveClass(/found/);
  await expect(hits.getByRole("button")).toHaveAttribute("aria-current", "true");
  const foundColor = await kiln.locator(".bubble").evaluate((bubble) => getComputedStyle(bubble).backgroundColor);
  await expect(hits.getByRole("button")).toHaveCSS("background-color", foundColor);

  await search.getByRole("searchbox").fill("grout");
  await expect(search.getByText("No message says that.")).toBeVisible();
  await search.getByRole("button", { name: "Close" }).click();
  await expect(search).toHaveCount(0);

  // A room that is not encrypted, filled before Vik was in it: the server finds what his
  // device has never held.
  const roomName = `Notices ${run}`;
  await startNew(u, "New room");
  await u.getByLabel("Room name").fill(roomName);
  await u.getByRole("checkbox", { name: "End-to-end encrypted" }).uncheck();
  await u.getByRole("button", { name: "Create room" }).click();
  await expect(u.getByRole("heading", { name: roomName })).toBeVisible();
  await say(u, "The cobalt arrived on Monday");
  for (let n = 1; n <= 30; n += 1) await say(u, `crate ${n} is unpacked`);
  await expect(messages(u).getByRole("listitem").filter({ hasText: "crate 30 is unpacked" }).getByRole("img", { name: "Sent" })).toBeVisible({
    timeout: 60_000,
  });
  await (await roomInfo(u)).getByRole("button", { name: "Invite" }).click();
  await u.getByLabel("Who do you want to invite?").fill(vik.userId);
  await u.getByRole("button", { name: vik.userId }).click();
  await expandSection(v, "Invites");
  await row(v, roomName).click();
  await v.getByRole("button", { name: "Accept" }).click();
  await expect(composer(v)).toBeEnabled();

  await v.locator(".room > header").getByRole("button", { name: "Search", exact: true }).click();
  await search.getByRole("searchbox").fill("cobalt");
  await expect(hits).toHaveCount(1);
  await expect(hits).toContainText("The cobalt arrived on Monday");
  await expect(search.getByText("The server searched all of this room's history.")).toBeVisible();
  // Going to it loads the older messages it is among.
  await hits.getByRole("button").click();
  const cobalt = messages(v).getByRole("listitem").filter({ hasText: "The cobalt arrived on Monday" });
  await expect(cobalt).toBeInViewport();
  await expect(cobalt).toHaveClass(/found/);

  // Across all conversations, from the room list's search, on its Messages: this device
  // finds what it holds of the encrypted one, the server what is in the one it can read,
  // and each find says where it is from.
  await search.getByRole("button", { name: "Close" }).click();
  await v.locator(".sidebar").getByRole("button", { name: "Search", exact: true }).click();
  await search.getByRole("searchbox").fill("kiln");
  await search.getByRole("radio", { name: "Messages" }).click();
  await expect(hits).toHaveCount(1);
  await expect(hits).toContainText("The kiln is free on Friday");
  await expect(hits.locator(".hit-room")).toHaveText(una.name);
  await expect(
    search.getByText(/^The server searched all the history of the 1 conversation it can read\. This device searched the 1 encrypted conversation/),
  ).toBeVisible();
  // A find in another room opens that room at the message, and the search is still there.
  await hits.getByRole("button").click();
  await expect(v.getByRole("heading", { name: una.name })).toBeVisible();
  await expect(kiln).toBeInViewport();
  await expect(kiln).toHaveClass(/found/);
  await expect(search.getByRole("searchbox")).toHaveValue("kiln");
  await expect(hits).toHaveCount(1);
  await expect(hits.getByRole("button")).toHaveAttribute("aria-current", "true");
  // And the other way, to what the server found.
  await search.getByRole("searchbox").fill("cobalt");
  await expect(hits).toHaveCount(1);
  await expect(hits.locator(".hit-room")).toHaveText(roomName);
  await hits.getByRole("button").click();
  await expect(v.getByRole("heading", { name: roomName })).toBeVisible();
  await expect(cobalt).toBeInViewport();
  await expect(cobalt).toHaveClass(/found/);

  // Beside the room list there is a way into the search that does not start from a
  // conversation: it searches all of them.
  await search.getByRole("button", { name: "Close" }).click();
  await expect(search).toHaveCount(0);
  await v.locator(".sidebar").getByRole("button", { name: "Search", exact: true }).click();
  await search.getByRole("searchbox").fill("friday");
  await search.getByRole("radio", { name: "Messages" }).click();
  await expect(hits).toHaveCount(1);
  await expect(hits.locator(".hit-room")).toHaveText(una.name);

  // On a narrow screen the list, the conversation and the search take turns. A find
  // leads into its room, and the way back from there to the search and its finds.
  await v.setViewportSize({ width: 420, height: 800 });
  await hits.getByRole("button").click();
  await expect(v.getByRole("heading", { name: una.name })).toBeVisible();
  await expect(kiln).toBeInViewport();
  await expect(search).toHaveCount(0);
  await v.getByRole("button", { name: "Back to search results" }).click();
  await expect(search.getByRole("searchbox")).toHaveValue("friday");
  await expect(hits).toHaveCount(1);
  await expect(hits.getByRole("button")).toHaveAttribute("aria-current", "true");
  await search.getByRole("button", { name: "Close" }).click();
  await expect(v.getByRole("button", { name: "New chat, room or space" })).toBeVisible();
});

test("returning to the last opened search result", async ({ browser }) => {
  const reader = await register(`reader${runId()}`);
  const token = await apiToken(reader);
  const room = await createPlainRoom(token, "Workshop shelves");
  for (let n = 1; n <= 18; n++) {
    await sendRaw(token, room, { msgtype: "m.text", body: `Glazed pottery on shelf ${n}.` });
  }
  const page = await openPage(browser);
  await signIn(page, reader);
  await page.setViewportSize({ width: 420, height: 640 });
  await row(page, "Workshop shelves").click();
  await page.locator(".room > header").getByRole("button", { name: "Search", exact: true }).click();
  const search = page.getByRole("complementary", { name: "Search" });
  const field = search.getByRole("searchbox");
  await field.fill("pottery");
  const results = search.getByRole("list", { name: "Results" });
  const current = results.locator('[aria-current="true"]');
  const openAndReturn = async (n: number) => {
    const text = `Glazed pottery on shelf ${n}.`;
    const hit = results.getByRole("button").filter({ hasText: text });
    await hit.scrollIntoViewIfNeeded();
    const scroll = await search.evaluate((list) => list.scrollTop);
    expect(scroll).toBeGreaterThan(0);
    await hit.click();
    await expect(search).toHaveCount(0);
    await expect(messages(page).locator(".found")).toContainText(text);
    await page.getByRole("button", { name: "Back to search results" }).click();
    await expect(current).toHaveCount(1);
    await expect(current).toContainText(text);
    await expect(current).toBeInViewport();
    await expect(current).toBeFocused();
    expect(Math.abs((await search.evaluate((list) => list.scrollTop)) - scroll)).toBeLessThanOrEqual(1);
  };
  await openAndReturn(3);
  await openAndReturn(5);
  if (process.env.SHOTS) await page.screenshot({ path: test.info().outputPath("last-opened-search-result.png") });
  // Both queries match the very same events. Opening one under the first query
  // doesn't mark it as visited in a new search.
  await field.fill("glazed");
  await expect(results.getByRole("button")).toHaveCount(18);
  await expect(current).toHaveCount(0);
  await results.getByRole("button").first().click();
  await page.getByRole("button", { name: "Back to search results" }).click();
  await expect(current).toHaveCount(1);
  // The magnifier can dismiss the panel. Back then goes to the room list.
  await page.locator(".room > header").getByRole("button", { name: "Search", exact: true }).click();
  await expect(search).toHaveCount(0);
  await page.getByRole("button", { name: "Back to rooms" }).click();
  await expect(row(page, "Workshop shelves")).toBeInViewport();

  await page.locator(".sidebar").getByRole("button", { name: "Search", exact: true }).click();
  await field.fill("pottery");
  await search.getByRole("radio", { name: "Messages" }).click();
  await expect(results.getByRole("button")).toHaveCount(18);
  await expect(current).toHaveCount(0);
  await openAndReturn(5);
});

test("searching with filters, as the server reads it, and further back", async ({ browser }) => {
  test.setTimeout(90_000);
  const run = runId();
  const una = await register(`oeluna${run}`);
  const vik = await register(`vik${run}`);
  const sharedName = `Pottenbakker${run}`;
  const ownName = `Oele ${sharedName}`;
  await Promise.all([nameAs(await apiToken(vik), vik, ownName), nameAs(await apiToken(una), una, `Una ${sharedName}`)]);
  const u = await openPage(browser);
  const v = await openPage(browser);
  await signIn(u, una);
  await signIn(v, vik);

  // An encrypted conversation, searched on Vik's device: a message of each, both about
  // the kiln's glaze, Vik's with a link.
  await startNew(u, "Chat with someone");
  await u.getByLabel("Who do you want to talk to?").fill(vik.userId);
  await u.getByRole("button", { name: vik.userId }).click();
  await expandSection(v, "Invites");
  await row(v, /Invitation from/).click();
  await v.getByRole("button", { name: "Accept" }).click();
  await expect(messages(u).getByText(`${ownName} joined`)).toBeVisible();
  await say(u, "the kiln glaze is ready");
  await expect(messages(v).getByText("the kiln glaze is ready")).toBeVisible();
  await say(v, "kiln glaze notes at https://example.org/glaze");
  await expect(messages(u).getByText(/kiln glaze notes at/)).toBeVisible();

  await v.locator(".room > header").getByRole("button", { name: "Search", exact: true }).click();
  const search = v.getByRole("complementary", { name: "Search" });
  const hits = search.getByRole("list", { name: "Results" }).getByRole("listitem");
  const filters = search.getByRole("group", { name: "Filters" });
  await search.getByRole("searchbox").fill("kiln glaze");
  await expect(hits).toHaveCount(2);

  // The signed-in account is a local choice, both before typing and alongside directory results.
  await filters.getByRole("button", { name: "From anyone" }).click();
  const senders = search.getByRole("group", { name: "Sender", exact: true });
  const me = senders.getByRole("button", { name: "From me", exact: true });
  const who = search.getByLabel("From whom?");
  const own = search.getByRole("button", { name: vik.userId });
  const other = search.getByRole("button", { name: una.userId });
  await expect(me).toBeVisible();
  await expect(own).toHaveCount(0);
  await who.fill("@");
  await expect(own).toHaveCount(0);
  await who.fill("oEl");
  await expect(own).toContainText(ownName);
  await expect(me).toBeVisible();
  // Both display names match; the signed-in person is first, with their actual profile.
  await who.fill(sharedName);
  await expect(other).toBeVisible();
  await expect(search.locator(".people").getByRole("button").first()).toContainText(ownName);
  // Hold a real directory request while the input changes. Old rows disappear at once,
  // and a late answer cannot replace the results for the current text.
  const missing = `missing${run}`;
  let release = () => {};
  const held = new Promise<void>((done) => { release = done; });
  let waiting = false;
  await v.context().route(/\/user_directory\/search$/, async (route) => {
    if (route.request().method() === "POST" && route.request().postDataJSON().search_term === missing) {
      waiting = true;
      await held;
    }
    await route.continue();
  });
  await who.fill(missing);
  try {
    await expect.poll(() => waiting).toBe(true);
    await expect(own).toHaveCount(0);
    await expect(other).toHaveCount(0);
    await expect(me).toBeVisible();
    await who.fill(una.name);
    await expect(other).toBeVisible();
    await expect(own).toHaveCount(0);
  } finally {
    release();
  }
  await who.fill(`IK${run.slice(0, 4).toUpperCase()}`);
  await expect(own).toContainText(ownName);
  await who.fill(vik.userId);
  await expect(other).toHaveCount(0);
  await expect(own).toHaveCount(1);
  await own.press("Enter");
  const myFilter = filters.getByRole("button", { name: "From me", exact: true });
  await expect(myFilter).toHaveAttribute("aria-pressed", "true");
  await expect(hits).toHaveCount(1);
  await expect(hits).toContainText("kiln glaze notes at");
  await myFilter.click();
  await expect(me).toHaveAttribute("aria-pressed", "true");
  await me.press("Enter");
  await expect(hits).toHaveCount(1);
  await myFilter.click();
  await senders.getByRole("button", { name: "From anyone" }).click();
  await expect(hits).toHaveCount(2);

  // From whom: Una.
  await filters.getByRole("button", { name: "From anyone" }).click();
  await search.getByLabel("From whom?").fill(una.userId);
  await search.getByRole("button", { name: una.userId }).click();
  await expect(filters.getByRole("button", { name: /^From / })).toHaveAttribute("aria-pressed", "true");
  await expect(hits).toHaveCount(1);
  await expect(hits).toContainText("the kiln glaze is ready");

  // What kind: links, from its menu (the chosen one ticked). Una sent none; anyone did.
  const kinds = v.getByRole("menu", { name: "Kind" });
  const periods = v.getByRole("menu", { name: "When" });
  await filters.getByRole("button", { name: "Any kind" }).click();
  await expect(kinds.getByRole("menuitemradio", { name: "Any kind" })).toHaveAttribute("aria-checked", "true");
  await kinds.getByRole("menuitemradio", { name: "Links" }).click();
  await expect(kinds).toHaveCount(0);
  await expect(search.getByText("No message says that.")).toBeVisible();
  await filters.getByRole("button", { name: /^From / }).click();
  await search.getByRole("button", { name: "From anyone" }).click();
  await expect(hits).toHaveCount(1);
  await expect(hits).toContainText("https://example.org/glaze");

  // When: the last 7 days have it; the year before this one does not, and this year
  // does (a year is one of the calendar: "last year" was read as that); up to yesterday
  // does not.
  const thisYear = new Date().getFullYear();
  await filters.getByRole("button", { name: "Any time" }).click();
  await periods.getByRole("menuitemradio", { name: String(thisYear - 1) }).click();
  await expect(filters.getByRole("button", { name: String(thisYear - 1) })).toHaveAttribute("aria-pressed", "true");
  await expect(search.getByText("No message says that.")).toBeVisible();
  await filters.getByRole("button", { name: String(thisYear - 1) }).click();
  await expect(periods.getByRole("menuitemradio", { name: String(thisYear - 1) })).toHaveAttribute("aria-checked", "true");
  await periods.getByRole("menuitemradio", { name: String(thisYear) }).click();
  await expect(hits).toHaveCount(1);
  await filters.getByRole("button", { name: String(thisYear) }).click();
  await periods.getByRole("menuitemradio", { name: "Last 7 days" }).click();
  await expect(filters.getByRole("button", { name: "Last 7 days" })).toHaveAttribute("aria-pressed", "true");
  await expect(hits).toHaveCount(1);
  // Two days of one's own: from the menu, under the chips.
  await filters.getByRole("button", { name: "Last 7 days" }).click();
  await periods.getByRole("menuitemradio", { name: "Between these days…" }).click();
  const yesterday = new Date(Date.now() - 24 * 60 * 60 * 1000).toLocaleDateString("sv");
  await search.getByLabel("To", { exact: true }).fill(yesterday);
  await search.getByRole("button", { name: "Between these days" }).click();
  await expect(search.getByText("No message says that.")).toBeVisible();
  await filters.getByRole("button", { name: /^Until / }).click();
  await expect(periods.getByRole("menuitemradio", { name: "Between these days…" })).toHaveAttribute("aria-checked", "true");
  await periods.getByRole("menuitemradio", { name: "Any time" }).click();
  await filters.getByRole("button", { name: "Links" }).click();
  await kinds.getByRole("menuitemradio", { name: "Any kind" }).click();
  await expect(hits).toHaveCount(2);

  // A filter alone, without words: the device searches what it holds for it.
  await search.getByRole("searchbox").fill("");
  await expect(search.getByText("Type 3 letters or more, or choose a filter.", { exact: true })).toBeVisible();
  await filters.getByRole("button", { name: "Any kind" }).click();
  await kinds.getByRole("menuitemradio", { name: "Links" }).click();
  await expect(hits).toHaveCount(1);
  await expect(hits).toContainText("https://example.org/glaze");
  await filters.getByRole("button", { name: "Links" }).click();
  await kinds.getByRole("menuitemradio", { name: "Any kind" }).click();

  // What is typed, as the server reads it: a phrase, marked whole; a word left out.
  await search.getByRole("searchbox").fill('"glaze is ready"');
  await expect(hits).toHaveCount(1);
  await expect(hits.locator("mark")).toHaveText(["glaze is ready"]);
  await search.getByRole("searchbox").fill("kiln -notes");
  await expect(hits).toHaveCount(1);
  await expect(hits).toContainText("the kiln glaze is ready");
  await search.getByRole("searchbox").fill("ready or notes");
  await expect(hits).toHaveCount(2);

  // Further back: the device loads the rest of the conversation, which is all of it.
  await expect(search.getByText(/^Searched on this device/)).toBeVisible();
  await search.getByRole("button", { name: "Search further back" }).click();
  await expect(search.getByText(/That is all of its history\.$/)).toBeVisible();
  await expect(search.getByRole("button", { name: "Search further back" })).toHaveCount(0);
  await expect(hits).toHaveCount(2);
  await search.getByRole("button", { name: "Close" }).click();

  // A room the server searches offers only what the server applies itself: who said it,
  // and whether it has an attachment; and the period, kinds and links too where the server
  // says it takes them (asaroton's net.oele.search_filters; Synapse does not).
  const roomName = `Open notes ${run}`;
  await startNew(v, "New room");
  await v.getByLabel("Room name").fill(roomName);
  await v.getByRole("checkbox", { name: "End-to-end encrypted" }).uncheck();
  await v.getByRole("button", { name: "Create room" }).click();
  await expect(v.getByRole("heading", { name: roomName })).toBeVisible();
  await v.locator(".room > header").getByRole("button", { name: "Search", exact: true }).click();
  await expect(filters.getByRole("button", { name: "From anyone" })).toBeVisible();
  // A filter alone where the server says it takes that (asaroton #83).
  const wordless = await advertises("net.oele.search_without_words");
  await expect(
    search.getByText(wordless ? "Type 3 letters or more, or choose a filter." : "Type 3 letters or more.", { exact: true }),
  ).toBeVisible();
  if (await advertises("net.oele.search_filters")) {
    await expect(filters.getByRole("button", { name: "Any time" })).toBeVisible();
    await filters.getByRole("button", { name: "Any kind" }).click();
    await expect(kinds.getByRole("menuitemradio")).toHaveCount(4);
    await expect(kinds.getByRole("menuitemradio", { name: "Links" })).toBeVisible();
  } else {
    await expect(filters.getByRole("button", { name: "Any time" })).toHaveCount(0);
    await filters.getByRole("button", { name: "Any kind" }).click();
    await expect(kinds.getByRole("menuitemradio")).toHaveCount(2);
    await expect(kinds.getByRole("menuitemradio", { name: "With an attachment" })).toBeVisible();
  }
});

test("a sync that is never answered is given up, at once when the machine slept", async ({ browser, browserName }) => {
  test.setTimeout(300_000);
  const run = runId();
  const ann = await register(`ann${run}`);
  const ben = await register(`ben${run}`);
  const a = await openPage(browser);
  const b = await openPage(browser);
  await signIn(a, ann);
  await signIn(b, ben);
  await startNew(a, "Chat with someone");
  await a.getByLabel("Who do you want to talk to?").fill(ben.userId);
  await a.getByRole("button", { name: ben.userId }).click();
  await expect(composer(a)).toBeEnabled();
  await expandSection(b, "Invites");
  await b.getByRole("region", { name: "Invites" }).getByRole("button", { name: /Invitation from/ }).click();
  await b.getByRole("button", { name: "Accept" }).click();
  await expect(composer(b)).toBeEnabled();
  await say(a, "before the lid closes");
  await expect(messages(b).getByText("before the lid closes")).toBeVisible();

  // Ben's connection dies without a word: what he asks from now on is never answered,
  // and never fails either. A message ends the polls that are under way, if any are.
  let dead = true;
  let unanswered = 0;
  await b.context().route(/\/sync(\?|$)/, (route) => {
    if (!dead) return route.continue();
    unanswered += 1; // and that is all that happens to it
  });
  await say(a, "the last thing ben saw");
  await expect.poll(() => unanswered, { timeout: 30_000 }).toBeGreaterThan(0);
  await say(a, "said while ben was cut off");
  dead = false;
  // Nothing tells the page. It gives the polls up by itself, after more than a minute,
  // asks again, and has what it missed.
  await expect(messages(b).getByText("said while ben was cut off")).toBeVisible({ timeout: 120_000 });

  // The same with a machine that slept: when it wakes, the clock has leapt, and the polls
  // are given up at once. The browser is put to sleep by stopping its processes, which
  // this test does for Chromium on Linux only.
  if (browserName !== "chromium" || process.platform !== "linux") return;
  dead = true;
  unanswered = 0;
  await say(a, "the last thing before sleep");
  await expect.poll(() => unanswered, { timeout: 30_000 }).toBeGreaterThan(0);
  await say(a, "said before ben slept, and not heard");
  const family = (pid: number): number[] => {
    const children = spawnSync("pgrep", ["-P", String(pid)]).stdout.toString().split("\n").filter(Boolean).map(Number);
    return children.flatMap((child) => [child, ...family(child)]);
  };
  const browsers = family(process.pid).filter((pid) => /chrom/i.test(readFileSync(`/proc/${pid}/cmdline`, "utf8")));
  expect(browsers.length).toBeGreaterThan(0);
  for (const pid of browsers) process.kill(pid, "SIGSTOP");
  await new Promise((done) => setTimeout(done, 32_000));
  dead = false;
  for (const pid of browsers) process.kill(pid, "SIGCONT");
  // Well before the polls' own time is up, which is some forty seconds away.
  await expect(messages(b).getByText("said before ben slept, and not heard")).toBeVisible({ timeout: 20_000 });
});

test("offline and catching up are said over the list and the conversation; what was kept shows at once", async ({ browser }) => {
  test.setTimeout(180_000);
  const run = runId();
  const ann = await register(`ann${run}`);
  const ben = await register(`ben${run}`);
  const a = await openPage(browser);
  const b = await openPage(browser);
  await signIn(a, ann);
  await signIn(b, ben);
  await startNew(a, "Chat with someone");
  await a.getByLabel("Who do you want to talk to?").fill(ben.userId);
  await a.getByRole("button", { name: ben.userId }).click();
  await expect(composer(a)).toBeEnabled();
  await expandSection(b, "Invites");
  await row(b, /Invitation from/).click();
  await b.getByRole("button", { name: "Accept" }).click();
  await expect(composer(b)).toBeEnabled();
  for (const n of [1, 2, 3, 4, 5]) await say(a, `line ${n} of the log`);
  await expect(messages(b).getByText("line 5 of the log")).toBeVisible();

  // Ben's way to the server, as the test wants it: there, cut off, or slow to answer his
  // syncs (each answer held back a while after it came).
  const server = new URL(LAB).origin;
  let way: "there" | "cut off" | "slow" = "there";
  let slowBy = 0;
  await b.context().route(
    (url) => url.origin === server,
    async (route) => {
      if (way === "cut off") return route.abort("internetdisconnected");
      if (way === "there" || !/\/sync$/.test(new URL(route.request().url()).pathname)) return route.continue();
      try {
        const answer = await route.fetch({ timeout: 120_000 });
        await new Promise((done) => setTimeout(done, slowBy));
        await route.fulfill({ response: answer });
      } catch {
        // The page went (a reload) while its answer was held back.
      }
    },
  );
  // The line over the list, beside the conversation on a wide page; and the same line over
  // the conversation, where the page is as narrow as a device's and the list out of sight.
  const overList = b.locator("aside.sidebar .banner.connection");
  const overConversation = b.locator(".room-notices .banner.connection");
  const wide = b.viewportSize()!;
  const narrow = { width: 400, height: 800 };

  // Cut off: said over the list, and over the conversation. (A message from Ann ends the
  // syncs that wait, which brings it on.)
  way = "cut off";
  await say(a, "the last thing before the train went under");
  await expect(overList).toHaveText("Offline. Reconnecting…", { timeout: 60_000 });
  await expect(overList).toBeVisible();
  await expect(overConversation).toBeHidden();
  await b.setViewportSize(narrow);
  await expect(overConversation).toHaveText("Offline. Reconnecting…");
  await expect(overConversation).toBeVisible();
  // (A banner to act on, as far as one can: the warning's tone, with its drawing.)
  await expect(overConversation).toHaveClass(/\bwarning\b/);
  await expect(overConversation.locator(".banner-icon .icon")).toBeVisible();
  for (const n of [1, 2, 3]) await say(a, `while away ${n}`);
  await expect(messages(a).getByText("while away 3")).toBeVisible();

  // Back, with a server that is slow to answer: catching up is said, over both, once it has
  // gone on for a second; then what came meanwhile is there, below what was, and it is said
  // no more.
  slowBy = 6000;
  way = "slow";
  await expect(overConversation).toHaveText("Catching up…", { timeout: 30_000 });
  await expect(overConversation).toBeVisible();
  // (Something to know, with a small spinner in its drawing's place.)
  await expect(overConversation).toHaveClass(/\binfo\b/);
  await expect(overConversation.locator(".banner-icon .spinner")).toBeVisible();
  await expect(messages(b).getByText("while away 3")).toHaveCount(0);
  if (process.env.SHOTS) await b.screenshot({ path: "../.lab/shots/catching-up.png" });
  await b.setViewportSize(wide);
  await expect(overList).toHaveText("Catching up…");
  await expect(overList).toBeVisible();
  await expect(messages(b).getByText("while away 3")).toBeVisible({ timeout: 60_000 });
  await expect(messages(b).getByText("while away 1")).toBeVisible();
  await expect(messages(b).getByText("line 5 of the log")).toBeVisible();
  await expect(overList).toHaveCount(0, { timeout: 30_000 });
  await expect(overConversation).toHaveCount(0);

  // The page opened again, as narrow as a device's, with a server that takes fifteen seconds
  // over every answer of its sync: the conversation shows what the browser kept before any
  // answer could have come, and says that it catches up.
  await b.setViewportSize(narrow);
  slowBy = 15_000;
  const opened = Date.now();
  await b.reload();
  await expect(messages(b).getByText("while away 3")).toBeVisible({ timeout: 12_000 });
  const shownAfter = Date.now() - opened;
  await expect(overConversation).toHaveText("Catching up…", { timeout: 5_000 });
  await expect(overConversation).toBeVisible();
  expect(shownAfter).toBeLessThan(14_000);
  await say(a, "and back on the surface");
  way = "there";
  await expect(messages(b).getByText("and back on the surface")).toBeVisible({ timeout: 60_000 });
  await expect(messages(b).getByText("line 5 of the log")).toBeVisible();
  await expect(overConversation).toHaveCount(0, { timeout: 30_000 });
});

test("a page on an old version loads itself again, once nothing would be lost", async ({ browser }) => {
  const run = runId();
  const ann = await register(`ann${run}`);
  const a = await openPage(browser);
  // The development server tells no version; the site does, in this file.
  let served = "test-built";
  await a.context().route(/\/version\.txt/, (route) => route.fulfill({ body: `${served}\n`, contentType: "text/plain" }));
  await signIn(a, ann);
  await startNew(a, "New room");
  await a.getByLabel("Room name").fill("Kiln");
  await a.getByRole("button", { name: "Create room" }).click();
  await expect(composer(a)).toBeEnabled();
  let loads = 0;
  a.on("load", () => (loads += 1));
  const comeBack = () => a.evaluate(() => document.dispatchEvent(new Event("visibilitychange")));

  // The same version: nothing happens.
  await comeBack();
  await a.waitForTimeout(1500);
  expect(loads).toBe(0);

  // A newer one, while words are being written: not now.
  served = "test-newer";
  await composer(a).fill("half a sentence");
  await comeBack();
  await a.waitForTimeout(2500);
  expect(loads).toBe(0);
  await expect(composer(a)).toHaveValue("half a sentence");
  // Left alone for a while (four seconds, as the tests are built; two minutes as it is
  // published) they hold nothing back: the page loads again, in the same conversation,
  // and the words are there as they were. A forgotten draft does not keep a page old.
  await expect.poll(() => loads, { timeout: 20_000 }).toBe(1);
  await expect(composer(a)).toHaveValue("half a sentence");
  // (Sent once the conversation is there again to send it in.)
  await expect(composer(a)).toBeEnabled();
  await composer(a).press("Enter");
  await expect(messages(a).getByText("half a sentence")).toBeVisible();
  // And once is enough, also when the site goes on naming a version the page is not.
  await comeBack();
  await a.waitForTimeout(7000);
  expect(loads).toBe(1);

  // An answer that was begun does hold it back, however long it lies: what it answers
  // would be lost. Sent, the page loads again.
  served = "test-newest";
  await messages(a).locator("li.message", { hasText: "half a sentence" }).hover();
  await messages(a).locator("li.message", { hasText: "half a sentence" }).getByRole("button", { name: "Reply" }).click();
  await composer(a).fill("an answer begun");
  await comeBack();
  await a.waitForTimeout(11_000);
  expect(loads).toBe(1);
  await expect(a.getByRole("group", { name: /^Replying to/ })).toBeVisible();
  await composer(a).press("Enter");
  await expect.poll(() => loads, { timeout: 20_000 }).toBe(2);
  await expect(messages(a).getByText("an answer begun")).toBeVisible();
});

/** What the browser keeps of what lies ready to be sent (drafts.ts): the size of each list, and the names of the files. */
function laidReadyKept(page: Page): Promise<{ lists: number[]; files: string[] }> {
  return page.evaluate(
    () =>
      new Promise((resolve, reject) => {
        const opening = indexedDB.open("smaltino-drafts", 1);
        // (Made as the page makes it, where the page has not yet.)
        opening.onupgradeneeded = () => opening.result.createObjectStore("laid-ready");
        opening.onerror = () => reject(opening.error);
        opening.onsuccess = () => {
          const db = opening.result;
          const lists: number[] = [];
          const files: string[] = [];
          const cursor = db.transaction("laid-ready").objectStore("laid-ready").openCursor();
          cursor.onerror = () => reject(cursor.error);
          cursor.onsuccess = () => {
            const at = cursor.result;
            if (!at) {
              db.close();
              resolve({ lists, files: files.sort() });
              return;
            }
            if (at.value instanceof File) files.push(at.value.name);
            else lists.push((at.value as { items: unknown[] }).items.length);
            at.continue();
          };
        };
      }),
  );
}

// What lies ready beside the words of a draft (pictures, files, stickers) is kept with them in
// the browser, and is there again, in the same order, after the page was loaded anew. So it no longer keeps a page on an old version from loading the new one. Taken out,
// sent, or signed out, it is no longer kept.
test("what lies ready to be sent is there again after a reload, until it is sent", async ({ browser }) => {
  const run = runId();
  const ann = await register(`ann${run}`);
  const annToken = await apiToken(ann);
  const roomName = `Kiln ${run}`;
  const roomId = await createPlainRoom(annToken, roomName);
  const a = await openPage(browser);
  let served = "test-built";
  await a.context().route(/\/version\.txt/, (route) => route.fulfill({ body: `${served}\n`, contentType: "text/plain" }));
  await signIn(a, ann);
  await row(a, roomName).click();
  await expect(composer(a)).toBeEnabled();
  // A sticker in the room's own pack, to lay ready among the files.
  await openStickers(a);
  const picker = a.getByRole("dialog", { name: "Stickers" });
  const chooser = a.waitForEvent("filechooser");
  await picker.getByRole("group", { name: roomName }).getByRole("button", { name: "Add", exact: true }).click();
  await (await chooser).setFiles(STICKER);
  const sticker = picker.getByRole("button", { name: "Send sticker: sticker" });
  await expect(sticker).toBeVisible();
  await a.keyboard.press("Escape");
  await expect(picker).toHaveCount(0);

  // Three files and the sticker, with a few words.
  await composer(a).fill("from the kiln");
  await a.locator('.composer input[type="file"][multiple]').setInputFiles([PICTURE, WALL, TONE]);
  await openStickers(a);
  await sticker.click();
  await expect(picker).toHaveCount(0);
  const ready = a.getByRole("list", { name: "Files to send" });
  const laid = () => ready.getByRole("listitem").getByRole("button").evaluateAll((all) => all.map((one) => one.getAttribute("aria-label")));
  await expect.poll(laid).toEqual(["Remove picture.png", "Remove wall.png", "Remove tone.ogg", "Remove sticker"]);
  await expect.poll(() => laidReadyKept(a)).toEqual({ lists: [4], files: ["picture.png", "wall.png", "tone.ogg"].sort() });

  // The site has a newer version. Once the words have rested (four seconds as the tests are
  // built) the page loads it: what lies ready holds nothing back, and is there again, in
  // order, the picture shown.
  let loads = 0;
  a.on("load", () => (loads += 1));
  served = "test-newer";
  await a.evaluate(() => document.dispatchEvent(new Event("visibilitychange")));
  await expect.poll(() => loads, { timeout: 30_000 }).toBe(1);
  await expect(composer(a)).toHaveValue("from the kiln");
  await expect.poll(laid).toEqual(["Remove picture.png", "Remove wall.png", "Remove tone.ogg", "Remove sticker"]);
  await expect.poll(() => ready.getByRole("img", { name: "picture.png" }).evaluate((img: HTMLImageElement) => img.naturalWidth)).toBe(64);
  await expect(ready.getByRole("listitem").filter({ has: a.getByRole("button", { name: "Remove sticker" }) }).locator("img")).toBeVisible();

  // One taken out is gone after a reload as well.
  await ready.getByRole("button", { name: "Remove wall.png" }).click();
  await expect.poll(laid).toEqual(["Remove picture.png", "Remove tone.ogg", "Remove sticker"]);
  await expect.poll(() => laidReadyKept(a)).toEqual({ lists: [3], files: ["picture.png", "tone.ogg"].sort() });
  await a.reload();
  await expect(composer(a)).toBeEnabled();
  await expect.poll(laid).toEqual(["Remove picture.png", "Remove tone.ogg", "Remove sticker"]);

  // Sent: the picture with the words under it, the file, the sticker, in that order. Nothing
  // lies ready any more, nor is kept, nor comes back with another reload.
  await composer(a).press("Enter");
  await expect(ready).toHaveCount(0);
  await expect(composer(a)).toHaveValue("");
  const picture = messages(a).getByRole("button", { name: "Show picture: from the kiln" });
  await expect.poll(() => picture.locator("img").evaluate((img: HTMLImageElement) => img.naturalWidth)).toBe(64);
  await expect
    .poll(async () =>
      (await rawEvents(annToken, roomId))
        .reverse()
        .filter((event) => event.type === "m.sticker" || typeof event.content.url === "string")
        .map((event) => `${event.type} ${String(event.content.filename ?? event.content.body)}`),
    )
    .toEqual(["m.room.message picture.png", "m.room.message tone.ogg", "m.sticker sticker"]);
  await expect.poll(() => laidReadyKept(a)).toEqual({ lists: [], files: [] });
  await a.reload();
  await expect(composer(a)).toBeEnabled();
  await expect(messages(a).getByRole("button", { name: "Show picture: from the kiln" })).toBeVisible();
  await expect(ready).toHaveCount(0);

  // Laid ready again and signed out: nothing is kept, the database itself is gone.
  await a.locator('.composer input[type="file"][multiple]').setInputFiles(WALL);
  await expect(ready.getByRole("listitem")).toHaveCount(1);
  await expect.poll(() => laidReadyKept(a)).toEqual({ lists: [1], files: ["wall.png"] });
  await signOut(a);
  await expect(a.getByLabel("Password")).toBeVisible({ timeout: 30_000 });
  await expect.poll(() => localDatabases(a)).not.toContain("smaltino-drafts");
});

test("a link gets a preview, in an encrypted room only once that is switched on", async ({ browser }) => {
  const run = runId();
  const ann = await register(`ann${run}`);
  const a = await openPage(browser);
  // The lab's servers fetch pages from the public internet only; the test answers for them.
  const asked: string[] = [];
  await a.context().route(/\/media\/preview_url/, (route) => {
    asked.push(route.request().url());
    return route.fulfill({
      json: { "og:title": "Smaltino, the pigment", "og:description": "Potash glass coloured with cobalt oxide.", "og:site_name": "Glass Notes" },
    });
  });
  await signIn(a, ann);
  await startNew(a, "New room");
  await a.getByLabel("Room name").fill("Glazes");
  await a.getByRole("button", { name: "Create room" }).click();
  await expect(composer(a)).toBeEnabled();

  // The room is encrypted: the server is not shown the link, and there is no preview.
  await say(a, "it is all on https://glass.example.org/smaltino, have a look");
  await expect(messages(a).getByRole("link", { name: "https://glass.example.org/smaltino" })).toBeVisible();
  await a.waitForTimeout(1500);
  expect(asked).toHaveLength(0);
  await expect(messages(a).getByRole("link", { name: /^Preview:/ })).toHaveCount(0);

  // Switched on, the message gets its preview, which leads to the page.
  await a.getByTitle("Account", { exact: true }).click();
  await a.getByRole("tab", { name: "Settings" }).click();
  await a.getByRole("switch", { name: "Link previews in encrypted rooms" }).check();
  await a.getByRole("button", { name: "Close" }).click();
  const card = messages(a).getByRole("link", { name: "Preview: Smaltino, the pigment" });
  await expect(card).toBeVisible();
  await expect(card).toContainText("Glass Notes");
  await expect(card).toContainText("Potash glass coloured with cobalt oxide.");
  await expect(card).toHaveAttribute("href", "https://glass.example.org/smaltino");
  expect(asked).toHaveLength(1);
  expect(asked[0]).toContain(encodeURIComponent("https://glass.example.org/smaltino"));
});

// What comes and goes around a conversation does not move it: who is typing has a place of
// its own under it, a word on what was done lies over its foot, and a link's preview that
// comes later leaves the message's time where it was, with a place for its picture from the
// start.
test("the conversation stands still as typing, a word said for a moment and a link's preview come and go", async ({ browser }) => {
  const run = runId();
  const ann = await register(`ann${run}`);
  const bo = await register(`bo${run}`);
  const annToken = await apiToken(ann);
  const boToken = await apiToken(bo);
  const name = `Studio ${run}`;
  const roomId = await createPlainRoom(annToken, name, [bo]);
  await joinRoom(boToken, roomId);
  for (let n = 1; n <= 3; n++) await sendRaw(boToken, roomId, { msgtype: "m.text", body: `step ${n} of the glaze` });

  // The page's preview, and then its picture, come when the test lets them.
  let givePreview = () => {};
  let givePicture = () => {};
  const previewGiven = new Promise<void>((resolve) => (givePreview = resolve));
  const pictureGiven = new Promise<void>((resolve) => (givePicture = resolve));
  const a = await openPage(browser);
  await allowClipboard(a);
  await a.context().route(/\/media\/preview_url/, async (route) => {
    await previewGiven;
    await route.fulfill({ json: { "og:title": "Cobalt", "og:site_name": "Glass Notes", "og:image": "mxc://pictures.example.org/kiln" } });
  });
  await a.context().route(/pictures\.example\.org\/kiln/, async (route) => {
    await pictureGiven;
    await route.fulfill({ path: PICTURE, contentType: "image/png" });
  });
  await signIn(a, ann);
  await row(a, name).click();
  const last = messages(a).getByRole("listitem").filter({ hasText: "step 3 of the glaze" });
  await expect(last).toBeVisible();
  // Where the latest message stands on the screen, once what was coming in has come: the
  // one before it among them. (The room opens with its newest message alone, all the list's
  // sync brought of it, under Bo's name; when the one before it comes, it joins it and its
  // name line goes, 28 px. On a busy machine that came more than half a second later on the
  // lab Synapse, 3 December 2026.)
  await expect(messages(a).getByRole("listitem").filter({ hasText: "step 2 of the glaze" })).toBeVisible();
  const top = async () => (await last.boundingBox())!.y;
  let at = await top();
  for (let still = false; !still; ) {
    await a.waitForTimeout(500);
    const now = await top();
    still = now === at;
    at = now;
  }

  // Bo types, and stops.
  const typing = (on: boolean) =>
    fetch(`${LAB}/_matrix/client/v3/rooms/${encodeURIComponent(roomId)}/typing/${encodeURIComponent(bo.userId)}`, {
      method: "PUT",
      headers: { "Content-Type": "application/json", Authorization: `Bearer ${boToken}` },
      body: JSON.stringify({ typing: on, timeout: 30_000 }),
    });
  await typing(true);
  await expect(a.getByText(`${bo.name} is typing`)).toBeVisible();
  expect(await top()).toBe(at);
  // A link to a message is copied: said for a moment, over the foot of the conversation.
  await last.locator(".text").click({ button: "right" });
  await a.getByRole("menuitem", { name: "Copy link to message" }).click();
  await expect(toast(a)).toHaveText("Link copied.");
  expect(await top()).toBe(at);
  await typing(false);
  await expect(a.getByText(`${bo.name} is typing`)).toHaveCount(0);
  expect(await top()).toBe(at);
  await expect(toast(a)).toHaveCount(0, { timeout: 10_000 });
  expect(await top()).toBe(at);

  // A link: its time beside the words, at the ground's right edge, where it stays when the
  // preview comes under them.
  await say(a, "the recipe is on https://glass.example.org/cobalt");
  const linked = messages(a).getByRole("listitem").filter({ hasText: "the recipe is on" });
  await expect(linked.locator(".stamp")).toBeVisible();
  const time = async () => {
    const ground = (await linked.locator(".bubble").boundingBox())!;
    const words = (await linked.locator(".text").boundingBox())!;
    const stamp = (await linked.locator(".stamp").boundingBox())!;
    return { fromEnd: ground.x + ground.width - (stamp.x + stamp.width), belowWords: stamp.y - words.y };
  };
  const beside = await time();
  givePreview();
  const card = linked.getByRole("link", { name: "Preview: Cobalt" });
  await expect(card).toBeVisible();
  const after = await time();
  expect(after.fromEnd).toBeCloseTo(beside.fromEnd, 0);
  expect(after.belowWords).toBeCloseTo(beside.belowWords, 0);
  // The picture's place is there before the picture, and the words beside it stay put.
  const place = card.locator(".link-card-picture");
  await expect(place).toBeVisible();
  await expect(place.locator("img")).toHaveCount(0);
  const cardWords = async () => (await card.locator(".link-card-words").boundingBox())!.x - (await card.boundingBox())!.x;
  const wordsAt = await cardWords();
  givePicture();
  await expect(place.locator("img")).toBeVisible();
  expect(await cardWords()).toBeCloseTo(wordsAt, 0);
});

test("the messages end just above the box, the line of who is typing in their place there", async ({ browser }) => {
  // At the end of the conversation 24 from the latest to the box's edge: the line of who is
  // typing (one line of 16) and the 8 over the box's row, and no band between them; the line
  // comes in that place, moving nothing; scrolled up, the messages reach down to the box's
  // row.
  const run = runId();
  const ann = await register(`ann${run}`);
  const bo = await register(`bo${run}`);
  const annToken = await apiToken(ann);
  const boToken = await apiToken(bo);
  const name = `Kiln log ${run}`;
  const roomId = await createPlainRoom(annToken, name, [bo]);
  await joinRoom(boToken, roomId);
  for (let n = 1; n <= 12; n++) await sendRaw(boToken, roomId, { msgtype: "m.text", body: `Firing ${n} went to cone 6.` });
  const latestWords =
    "Notes from the pottery workshop. Today we fired the new bowls alongside the glazed tiles from last week. " +
    "The second shelf was the warmest, and the blue glaze on the rims turned out particularly well.";
  await sendRaw(boToken, roomId, { msgtype: "m.text", body: latestWords });
  const a = await openPage(browser, undefined, { viewport: { width: 390, height: 844 } });
  await signIn(a, ann);
  await row(a, name).click();
  const latest = messages(a).getByRole("listitem").filter({ hasText: "Notes from the pottery workshop." });
  await expect(latest).toBeVisible();
  // And the one before it: the room opens with its newest message alone, all the list's sync
  // brought of it, under Bo's name; when the one before it comes, it joins it and its name
  // line goes, 28 px. (On a busy machine that came more than half a second later on the lab
  // Synapse, and the latest was measured where it stood alone: 3 December 2026.)
  await expect(messages(a).getByRole("listitem").filter({ hasText: "Firing 12 went to cone 6." })).toBeVisible();
  const box = async () => (await a.locator(".composer .box").boundingBox())!;
  // (The part of the page the messages scroll in, not the list of them.)
  const list = async () => (await a.locator(".messages").boundingBox())!;
  // Where the latest stands, once it stands still. (Its row can be drawn anew while what
  // was coming in comes, and has no place for that moment.)
  const latestAt = async () => {
    let was = await latest.boundingBox();
    for (;;) {
      await a.waitForTimeout(500);
      const now = await latest.boundingBox();
      if (now && was && now.y === was.y && now.height === was.height) return now;
      was = now;
    }
  };
  const at = await latestAt();
  const shots = process.env.SHOTS_TAG;
  if (shots) await a.screenshot({ path: `../.lab/design/shots/web/composer-gap-${shots}.png` });
  const gap = (await box()).y - (at.y + at.height);
  expect(gap, "from the latest to the box").toBeLessThanOrEqual(24 + 1);

  // Bo types: the line between the latest and the box, over neither; the latest stays.
  await fetch(`${LAB}/_matrix/client/v3/rooms/${encodeURIComponent(roomId)}/typing/${encodeURIComponent(bo.userId)}`, {
    method: "PUT",
    headers: { "Content-Type": "application/json", Authorization: `Bearer ${boToken}` },
    body: JSON.stringify({ typing: true, timeout: 30_000 }),
  });
  await expect(a.getByText(`${bo.name} is typing`)).toBeVisible();
  const words = (await a.locator(".typing > span").boundingBox())!;
  expect(words.y, "the typing line under the latest").toBeGreaterThanOrEqual(at.y + at.height - 1);
  expect(words.y + words.height, "the typing line over the box's row").toBeLessThanOrEqual((await box()).y - 8 + 1);
  expect((await latestAt()).y).toBe(at.y);
  if (shots) await a.screenshot({ path: `../.lab/design/shots/web/composer-gap-typing-${shots}.png` });

  // Scrolled up: the list reaches down to the box's row.
  await messages(a).hover();
  await a.mouse.wheel(0, -200);
  await a.waitForTimeout(500);
  if (shots) await a.screenshot({ path: `../.lab/design/shots/web/composer-gap-scrolled-${shots}.png` });
  const band = (await box()).y - 8 - ((await list()).y + (await list()).height);
  expect(band, "between the list and the box's row").toBeLessThanOrEqual(1);
});

/** What moved by script on a page that has its motion on (motion.ts), as `watchMotion` notes it. */
type Moved = { item?: string; flip?: string; chip?: string; frames: string };
/** A row as it came into a conversation: how far the view then stood from the end, and whether it moved. */
type Came = { item: string; text: string; gap: number; moving: number };

/**
 * Lets a page move as it does where nobody asked for less motion (the tests' pages ask for
 * less), and notes what moves by script: every `animate` (motion.ts), by what it moves; and
 * for every row that comes into a conversation, how far the view stood from the end at that
 * moment, with the row already on its way in. Before the page is first loaded.
 */
async function watchMotion(page: Page) {
  await page.emulateMedia({ reducedMotion: "no-preference" });
  await page.addInitScript(() => {
    const noted = window as unknown as { moved: Moved[]; came: Came[] };
    noted.moved = [];
    noted.came = [];
    const animate = Element.prototype.animate;
    Element.prototype.animate = function (this: HTMLElement, keyframes, options) {
      noted.moved.push({
        item: this.dataset.item,
        flip: this.dataset.flip,
        chip: this.classList.contains("reaction") ? (this.textContent ?? "") : undefined,
        frames: JSON.stringify(keyframes),
      });
      return animate.call(this, keyframes, options);
    };
    new MutationObserver((records) => {
      for (const record of records) {
        for (const node of record.addedNodes) {
          const scroller = node instanceof HTMLElement && node.dataset.item ? node.parentElement?.closest(".messages") : null;
          if (!scroller || !(node instanceof HTMLElement)) continue;
          noted.came.push({
            item: node.dataset.item!,
            text: node.textContent ?? "",
            gap: scroller.scrollHeight - scroller.scrollTop - scroller.clientHeight,
            moving: node.getAnimations().filter((a) => !(a instanceof CSSTransition) && !(a instanceof CSSAnimation)).length,
          });
        }
      }
    }).observe(document, { childList: true, subtree: true });
  });
}
const moved = (page: Page) => page.evaluate(() => (window as unknown as { moved: Moved[] }).moved);
const came = (page: Page) => page.evaluate(() => (window as unknown as { came: Came[] }).came);
/** How far the conversation's view stands from its end, in pixels. */
const fromEnd = (page: Page) => page.locator(".messages").first().evaluate((el) => el.scrollHeight - el.scrollTop - el.clientHeight);
/** Whether an element has stopped moving by script, and stands where it is laid out. */
const settled = (element: Locator) =>
  element.evaluate(
    (el) =>
      el.getAnimations().every((a) => a instanceof CSSTransition || a instanceof CSSAnimation || a.playState === "finished") &&
      getComputedStyle(el).transform === "none" &&
      getComputedStyle(el).opacity === "1",
  );

// The design system's motion in the conversation and the list (step 3): a message that comes
// rises into its place, one's own too, while the reader at the end stays there; what was there
// when the room opened does not move; a reaction that comes grows in, and a count that changes
// changes in place; a room with something new slides to the top of the list; the button by
// the box changes its drawing over, staying the same button. All of it where the system has
// not asked for less motion, and none of it where it has.
test("messages, reactions and the room list move into place, and end where they stand", async ({ browser }) => {
  test.setTimeout(120_000);
  const run = runId();
  const ann = await register(`ann${run}`);
  const bo = await register(`bo${run}`);
  const annToken = await apiToken(ann);
  const boToken = await apiToken(bo);
  const shed = `Shed ${run}`;
  const studio = `Studio ${run}`;
  const shedId = await createPlainRoom(annToken, shed, [bo]);
  await joinRoom(boToken, shedId);
  await sendRaw(annToken, shedId, { msgtype: "m.text", body: "the shed is swept" });
  const studioId = await createPlainRoom(annToken, studio, [bo]);
  await joinRoom(boToken, studioId);
  for (let n = 1; n <= 24; n++) await sendRaw(boToken, studioId, { msgtype: "m.text", body: `glaze note ${n}` });

  const a = await openPage(browser);
  await watchMotion(a);
  await signIn(a, ann);
  // The newest room first.
  const rooms = a.getByRole("navigation", { name: "Rooms" }).locator("button.room-row .list-row-headline");
  await expect(rooms).toHaveText([studio, shed]);
  await row(a, studio).click();
  const last = messages(a).getByRole("listitem").filter({ hasText: "glaze note 24" });
  await expect(last).toBeVisible();
  // What was there when the room opened came in as it was, not rising.
  await a.waitForTimeout(1500);
  expect((await moved(a)).filter((m) => m.item)).toEqual([]);
  expect(await fromEnd(a)).toBeLessThan(1);

  // Bo says something: it rises into place, the view at the end as it comes and after.
  await sendRaw(boToken, studioId, { msgtype: "m.text", body: "the kiln is hot" });
  const hot = messages(a).getByRole("listitem").filter({ hasText: "the kiln is hot" });
  await expect(hot).toBeVisible();
  await expect.poll(() => settled(hot)).toBe(true);
  const hotId = await hot.getAttribute("data-item");
  expect((await moved(a)).filter((m) => m.item === hotId).map((m) => m.frames)).toEqual([expect.stringContaining("translateY")]);
  const hotCame = (await came(a)).filter((c) => c.item === hotId);
  expect(hotCame).toHaveLength(1);
  expect(hotCame[0]!.moving).toBe(1);
  expect(hotCame[0]!.gap).toBeLessThan(1);
  expect(await fromEnd(a)).toBeLessThan(1);
  const scroller = (await a.locator(".messages").first().boundingBox())!;
  const hotBox = (await hot.boundingBox())!;
  expect(hotBox.y + hotBox.height).toBeLessThanOrEqual(scroller.y + scroller.height);

  // One's own the same, once: the server's word on it does not bring it in again.
  await say(a, "fire it at dawn");
  const own = messages(a).getByRole("listitem").filter({ hasText: "fire it at dawn" });
  await expect(own).toHaveAttribute("data-event-id", /^\$/);
  await expect.poll(() => settled(own)).toBe(true);
  const ownId = await own.getAttribute("data-item");
  expect((await moved(a)).filter((m) => m.item === ownId)).toHaveLength(1);
  expect((await came(a)).find((c) => c.item === ownId)!.gap).toBeLessThan(1);
  expect(await fromEnd(a)).toBeLessThan(1);

  // Bo's reaction to it grows in; Ann's own to the same changes the count in place.
  const ownEvent = (await own.getAttribute("data-event-id"))!;
  const reacted = await fetch(`${LAB}/_matrix/client/v3/rooms/${encodeURIComponent(studioId)}/send/m.reaction/r-${runId()}`, {
    method: "PUT",
    headers: { authorization: `Bearer ${boToken}`, "content-type": "application/json" },
    body: JSON.stringify({ "m.relates_to": { rel_type: "m.annotation", event_id: ownEvent, key: "👍" } }),
  });
  expect(reacted.ok).toBe(true);
  const chip = own.getByRole("button", { name: "👍, 1" });
  await expect(chip).toBeVisible();
  await expect.poll(() => settled(chip)).toBe(true);
  expect((await moved(a)).filter((m) => m.chip !== undefined).map((m) => m.frames)).toEqual([expect.stringContaining("scale(0.8)")]);
  const chipAt = (await chip.boundingBox())!;
  // (Clicked where it stands. Playwright's click waits for it to stand still, and where it
  // found it not quite still yet, with nothing on the page changing but by a fraction of a
  // pixel, it tried again with the chip scrolled to the foot of the view: it moved the
  // conversation 40 pixels itself, now and then against Synapse.)
  await a.mouse.click(chipAt.x + chipAt.width / 2, chipAt.y + chipAt.height / 2);
  const both = own.getByRole("button", { name: "👍, 2" });
  await expect(both).toHaveAttribute("aria-pressed", "true");
  const bothAt = (await both.boundingBox())!;
  // (To a pixel: the view, kept at the end, may stand a fraction of one elsewhere.)
  for (const side of ["x", "y", "width", "height"] as const) expect(Math.abs(bothAt[side] - chipAt[side]), side).toBeLessThan(1);
  expect((await moved(a)).filter((m) => m.chip !== undefined)).toHaveLength(1);
  await expect.poll(() => fromEnd(a)).toBeLessThan(1);

  // Up in the conversation, something comes below; the way to the latest leads to the end.
  await a.locator(".messages").first().hover();
  await a.mouse.wheel(0, -4000);
  const jump = a.getByRole("button", { name: /^Jump to the latest message/ });
  await expect(jump).toBeVisible();
  await sendRaw(boToken, studioId, { msgtype: "m.text", body: "it cooled overnight" });
  await expect(a.getByRole("button", { name: "Jump to the latest message, 1 unread" })).toBeVisible();
  // (Clicked where it stands, once it has risen into place: Playwright's WebKit, bringing it
  // into view first, scrolled the conversation to where its place of no height lies among
  // the messages, near the end, where the button is not offered.)
  await expect.poll(() => settled(jump)).toBe(true);
  const jumpAt = (await jump.boundingBox())!;
  await a.mouse.click(jumpAt.x + jumpAt.width / 2, jumpAt.y + jumpAt.height / 2);
  await expect.poll(() => fromEnd(a)).toBeLessThan(1);
  const cooled = messages(a).getByRole("listitem").filter({ hasText: "it cooled overnight" });
  await expect.poll(() => settled(cooled)).toBe(true);
  expect(await fromEnd(a)).toBeLessThan(1);

  // Something new in the shed: its row slides up to the top, and the studio's down.
  const studioTop = (await row(a, studio).boundingBox())!.y;
  await sendRaw(boToken, shedId, { msgtype: "m.text", body: "the shed roof leaks" });
  await expect(rooms).toHaveText([shed, studio]);
  const rows = a.getByRole("navigation", { name: "Rooms" }).locator("li[data-flip]");
  await expect
    .poll(async () => (await rows.evaluateAll((all) => all.map((li) => getComputedStyle(li).transform))).every((t) => t === "none"))
    .toBe(true);
  const slid = (await moved(a)).filter((m) => m.flip === shedId || m.flip === studioId).map((m) => m.flip);
  expect(slid).toEqual(expect.arrayContaining([shedId, studioId]));
  expect(Math.abs((await row(a, shed).boundingBox())!.y - studioTop)).toBeLessThan(1);

  // The button beside the box: the microphone, the way to send once there are words, and the
  // microphone again; one and the same button, its drawing changing over. (Where the browser
  // can record: Playwright's WebKit on Linux has no MediaRecorder, and there the app offers no
  // microphone, only the way to send.)
  if (await a.evaluate(() => typeof MediaRecorder !== "undefined")) {
    const record = a.getByRole("button", { name: "Record a voice message" });
    await expect(record).toBeVisible();
    await record.evaluate((button) => button.setAttribute("data-same", "yes"));
    await composer(a).fill("and the next firing");
    const send = a.getByRole("button", { name: "Send", exact: true });
    await expect(send).toHaveAttribute("data-same", "yes");
    await expect(send.locator(".swapped > .coming")).toHaveCount(1);
    await composer(a).fill("");
    await expect(record).toHaveAttribute("data-same", "yes");
  }

  // Where less motion is asked for, nothing moves.
  await a.emulateMedia({ reducedMotion: "reduce" });
  const before = (await moved(a)).length;
  await sendRaw(boToken, studioId, { msgtype: "m.text", body: "quietly now" });
  await expect(messages(a).getByText("quietly now")).toBeVisible();
  await a.waitForTimeout(500);
  expect(await moved(a)).toHaveLength(before);
  expect(await fromEnd(a)).toBeLessThan(1);
});

// A bar over the conversation (here: someone asks to join) opens out as it comes and closes
// as it goes, at the motion token "medium", and the reader at the end stays there through both.
test("a bar over the conversation opens out and closes, and the reader stays at the end", async ({ browser }) => {
  const run = runId();
  const ada = await register(`ada${run}`);
  const bo = await register(`bo${run}`);
  const adaToken = await apiToken(ada);
  const roomId = await createAskingRoom(adaToken, `Glaze course ${run}`, `course${run}`);
  for (let n = 1; n <= 24; n++) await sendRaw(adaToken, roomId, { msgtype: "m.text", body: `course note ${n}` });
  const a = await openPage(browser);
  await watchMotion(a);
  await signIn(a, ada);
  await row(a, `Glaze course ${run}`).click();
  await expect(messages(a).getByText("course note 24")).toBeVisible();
  await expect(composer(a)).toBeEnabled();
  await expect.poll(() => fromEnd(a)).toBeLessThan(1);

  // Bo asks: the bar opens out from nothing; once it stands, the view is at the end.
  await a.evaluate(() => {
    const heights: number[] = [];
    (window as unknown as { heights: number[] }).heights = heights;
    const look = () => {
      const bar = document.querySelector(".unfold:has(.join-requests-bar)");
      if (bar) heights.push(bar.getBoundingClientRect().height);
      if (heights.length < 90) requestAnimationFrame(look);
    };
    requestAnimationFrame(look);
  });
  const knocked = await fetch(`${LAB}/_matrix/client/v3/knock/${encodeURIComponent(roomId)}`, {
    method: "POST",
    headers: { authorization: `Bearer ${await apiToken(bo)}`, "content-type": "application/json" },
    body: JSON.stringify({ reason: "for the course" }),
  });
  expect(knocked.ok).toBe(true);
  const bar = a.getByRole("status").filter({ hasText: "1 person asks to join" });
  await expect(bar).toBeVisible();
  const wrapper = a.locator(".unfold").filter({ has: a.locator(".join-requests-bar") });
  await expect(wrapper).not.toHaveClass(/moving/);
  const heights = await a.evaluate(() => (window as unknown as { heights: number[] }).heights);
  const full = (await wrapper.boundingBox())!.height;
  expect(full).toBeGreaterThan(20);
  expect(heights[0]).toBeLessThan(full);
  expect(heights.at(-1)).toBeCloseTo(full, 1);
  await expect.poll(() => fromEnd(a)).toBeLessThan(1);

  // Let in: the bar closes, is gone, and the view is at the end again.
  await bar.getByRole("button", { name: "View" }).click();
  const asking = a.getByRole("dialog", { name: "Asking to join" });
  await asking.getByRole("button", { name: `Let ${bo.name} in` }).click();
  await expect(asking).toHaveCount(0);
  await expect(bar).toHaveCount(0);
  await expect(wrapper).toHaveCount(0);
  await expect.poll(() => fromEnd(a)).toBeLessThan(1);
});

// A video played at the end of a conversation leaves the view at the end, with all of the
// player in sight, and what comes next is followed. As it starts, its row gives way to a line
// "Loading…" and then to the player: the row shrinks and grows again, and the browser, keeping
// the view within what there is, pulls it up as the row shrinks. Where word of that move came
// only after the row had grown again, it was taken for the reader going up: the view stayed
// above the end with the foot of the row cut off (109 pixels here; about 180 in screens.spec,
// where a sound came after the video, 3 December 2026), and what came was not followed. Whether
// it did depended on when the file came. Here it is made to come so every time: played a second
// time, the file is at hand and the player follows "Loading…" before the next frame, and the
// layout is read in between, as anything on the page may read it, so that the browser pulls the
// view up then. (Six times out of six before the fix.)
test("a video played at the end leaves the view at the end, and what comes next is followed", async ({ browser }) => {
  const run = runId();
  const ann = await register(`ann${run}`);
  const bo = await register(`bo${run}`);
  const token = await apiToken(ann);
  const boToken = await apiToken(bo);
  const reel = `Reel ${run}`;
  const spare = `Spare ${run}`;
  const reelId = await createPlainRoom(token, reel, [bo]);
  await joinRoom(boToken, reelId);
  const spareId = await createPlainRoom(token, spare, [bo]);
  await joinRoom(boToken, spareId);
  await sendRaw(token, spareId, { msgtype: "m.text", body: "the spare reel is empty" });
  for (let n = 1; n <= 16; n++) await sendRaw(token, reelId, { msgtype: "m.text", body: `reel note ${n}` });
  const clip = readFileSync(CLIP);
  const uploaded = await fetch(`${LAB}/_matrix/media/v3/upload?filename=clip.webm`, {
    method: "POST",
    headers: { authorization: `Bearer ${token}`, "content-type": "video/webm" },
    body: new Uint8Array(clip),
  });
  expect(uploaded.ok).toBe(true);
  const { content_uri } = (await uploaded.json()) as { content_uri: string };
  await sendRaw(token, reelId, {
    msgtype: "m.video",
    body: "clip.webm",
    url: content_uri,
    info: { mimetype: "video/webm", size: clip.length, w: 160, h: 120, duration: 1000 },
  });

  const b = await openPage(browser);
  await signIn(b, bo);
  const play = messages(b).getByRole("button", { name: "Play video: clip.webm" });
  const video = messages(b).locator("video");
  /** Plays the video, at the end, as it stands now; once the browser knows its length. */
  const played = async () => {
    await row(b, reel).click();
    await expect(play).toBeInViewport({ ratio: 1 });
    // (With more above the end than the still picture is high: room for the view to be pulled
    // up by all that the row shrinks.)
    await expect.poll(() => messages(b).evaluate((list) => list.closest(".messages")!.scrollTop)).toBeGreaterThan(400);
    await expect.poll(() => fromEnd(b)).toBeLessThan(1);
    await play.click();
    await expect.poll(() => video.evaluate((v: HTMLVideoElement) => v.readyState)).toBeGreaterThanOrEqual(1);
  };
  // The first time, its file is fetched.
  await played();
  // Elsewhere and back: the video is its still picture again, and its file at hand.
  await row(b, spare).click();
  await expect(messages(b).getByText("the spare reel is empty")).toBeVisible();
  // The layout is read as the tile starts to wait for its file (as "Loading…" came, while the
  // tile gave way to that): the browser pulled the view up then, and the player was there before
  // word of that move came.
  await b.evaluate(() => {
    const reading = new MutationObserver((records) => {
      for (const record of records) {
        const tile = record.target instanceof HTMLElement ? record.target : null;
        const scroller = tile?.closest(".messages");
        if (tile?.getAttribute("aria-busy") !== "true" || !scroller) continue;
        (window as unknown as { pulledUp: number }).pulledUp = scroller.scrollHeight - scroller.scrollTop - scroller.clientHeight;
        reading.disconnect();
      }
    });
    reading.observe(document.body, { attributes: true, attributeFilter: ["aria-busy"], subtree: true });
  });
  await played();
  // (It was read, at the end.)
  expect(await b.evaluate(() => (window as unknown as { pulledUp?: number }).pulledUp)).toBeLessThan(1);
  // At the end, with all of the player in sight.
  await expect.poll(() => fromEnd(b)).toBeLessThan(1);
  await expect(video).toBeInViewport({ ratio: 1 });
  // And what comes next is followed.
  await sendRaw(token, reelId, { msgtype: "m.text", body: "the next reel is on its way" });
  await expect(messages(b).getByText("the next reel is on its way")).toBeInViewport();
  await expect.poll(() => fromEnd(b)).toBeLessThan(1);
  // Not against the reader: up by the wheel, the view stays there as more comes.
  await b.locator(".messages").first().hover();
  await b.mouse.wheel(0, -400);
  await expect.poll(() => fromEnd(b)).toBeGreaterThan(300);
  const away = await fromEnd(b);
  await sendRaw(token, reelId, { msgtype: "m.text", body: "and one after it" });
  await expect(b.getByRole("button", { name: "Jump to the latest message, 1 unread" })).toBeVisible();
  expect(await fromEnd(b)).toBeGreaterThan(away);
});

// A video asked to play keeps its place while its file comes: the tile stays as large as it
// was, with its still picture, and a spinner turns where its play button was (after a moment,
// as all of them, said as "Loading…"); then the player takes its place, as large, with the
// still picture until it has drawn its own. Until 3 December 2026 the tile gave way to a line
// "Loading…" some 20 pixels high for as long as the file took to come: for a reader further up
// than the end, what was below the video jumped up by all that the tile was high (278 pixels
// here), and back down as the player came; and the player was smaller than the tile had been
// (324 by 243 where it was 400 by 300). Here the file is held back until the test lets it come.
test("a video keeps its size and its still picture while its file comes, and nothing around it moves", async ({ browser }) => {
  const run = runId();
  const ann = await register(`ann${run}`);
  const bo = await register(`bo${run}`);
  const token = await apiToken(ann);
  const boToken = await apiToken(bo);
  const matinee = `Matinee ${run}`;
  const roomId = await createPlainRoom(token, matinee, [bo]);
  await joinRoom(boToken, roomId);
  for (let n = 1; n <= 20; n++) await sendRaw(token, roomId, { msgtype: "m.text", body: `before the film ${n}` });
  const upload = async (bytes: Buffer, name: string, mime: string) => {
    const uploaded = await fetch(`${LAB}/_matrix/media/v3/upload?filename=${name}`, {
      method: "POST",
      headers: { authorization: `Bearer ${token}`, "content-type": mime },
      body: new Uint8Array(bytes),
    });
    expect(uploaded.ok).toBe(true);
    return ((await uploaded.json()) as { content_uri: string }).content_uri;
  };
  const clip = readFileSync(CLIP);
  const still = readFileSync(PICTURE);
  const film = await upload(clip, "clip.webm", "video/webm");
  await sendRaw(token, roomId, {
    msgtype: "m.video",
    body: "clip.webm",
    url: film,
    info: {
      mimetype: "video/webm",
      size: clip.length,
      w: 160,
      h: 120,
      duration: 1000,
      thumbnail_url: await upload(still, "clip.png", "image/png"),
      thumbnail_info: { mimetype: "image/png", size: still.length, w: 64, h: 48 },
    },
  });
  for (let n = 1; n <= 16; n++) await sendRaw(token, roomId, { msgtype: "m.text", body: `after the film ${n}` });

  const b = await openPage(browser);
  // The video's file comes when the test lets it, not before (its still picture at once).
  const filmId = film.split("/").pop()!;
  let letGo!: () => void;
  const held = new Promise<void>((resolve) => (letGo = resolve));
  let asked = 0;
  await b.context().route(
    (url) => url.pathname.includes("/download/") && url.pathname.includes(`/${filmId}`),
    async (route) => {
      asked += 1;
      await held;
      await route.continue();
    },
  );
  await signIn(b, bo);
  await row(b, matinee).click();
  const play = messages(b).getByRole("button", { name: "Play video: clip.webm" });
  const poster = play.locator("img.poster");
  await expect(poster).toBeVisible();
  const scroller = b.locator(".messages").first();
  // Up to the start of the conversation (all of it there: nothing comes in above while the
  // test measures), and down by the wheel until the video stands in the middle of the view,
  // with messages above it and below it in sight: a reader away from the end.
  await scroller.hover();
  const lastBefore = messages(b).getByText("before the film 20", { exact: true });
  const firstAfter = messages(b).getByText("after the film 1", { exact: true });
  await expect(async () => {
    await b.mouse.wheel(0, -2000);
    await expect(messages(b).getByText("before the film 1", { exact: true })).toBeInViewport({ timeout: 1000 });
  }).toPass();
  /** Where the scroller stands, once it stands still. */
  const settledTop = async () => {
    let last = Number.NaN;
    await expect.poll(async () => last === (last = await scroller.evaluate((el) => el.scrollTop))).toBe(true);
    return last;
  };
  await settledTop();
  const offCentre = await play.evaluate((tile) => {
    const view = tile.closest(".messages")!.getBoundingClientRect();
    const box = tile.getBoundingClientRect();
    return Math.round(box.top + box.height / 2 - (view.top + view.height / 2));
  });
  await b.mouse.wheel(0, offCentre);
  await settledTop();
  await expect(play).toBeInViewport({ ratio: 1 });
  await expect(lastBefore).toBeInViewport({ ratio: 1 });
  await expect(firstAfter).toBeInViewport({ ratio: 1 });
  expect(await fromEnd(b)).toBeGreaterThan(300);
  /** Where the tile (none where it has gone), the message above the video and the one below it stand on the screen. */
  const places = () =>
    scroller.evaluate((el) => {
      const top = (text: string) => {
        const words = document.createTreeWalker(el, NodeFilter.SHOW_TEXT);
        while (words.nextNode()) if (words.currentNode.textContent === text) return words.currentNode.parentElement!.getBoundingClientRect().top;
        return undefined;
      };
      const tile = el.querySelector(".video-tile")?.getBoundingClientRect();
      return { tile: tile && { top: tile.top, height: tile.height }, above: top("before the film 20"), below: top("after the film 1") };
    });
  const before = await places();
  expect(before.tile?.height).toBeGreaterThan(250);
  const stillSrc = await poster.getAttribute("src");
  expect(stillSrc).toMatch(/^blob:/);
  expect(before.above).toBeDefined();
  expect(before.below).toBeDefined();

  await play.click();
  await expect.poll(() => asked).toBe(1);
  // A frame after the file was asked for (which comes after the press was drawn).
  await b.evaluate(() => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done))));
  // While it comes: all as it was, the tile the same size in the same place and the messages
  // around it where they were.
  expect(await places()).toEqual(before);
  // The tile is still the tile, with its still picture; it says it is busy, and after a moment
  // a spinner turns in it and "Loading…" is said. Nothing has moved meanwhile.
  await expect(play).toHaveAttribute("aria-busy", "true");
  await expect(poster).toBeVisible();
  await expect(play.locator(".spinner")).toBeVisible();
  await expect(messages(b).getByRole("status").filter({ hasText: "Loading…" })).toHaveCount(1);
  expect(await places()).toEqual(before);
  // The file comes: the player takes the tile's place, as large as it was, all of it in sight,
  // the still picture on it until it has a picture of its own; what is above it is where it was.
  letGo();
  const video = messages(b).locator("video");
  await expect(video).toHaveAttribute("poster", stillSrc!);
  await expect.poll(() => video.evaluate((v: HTMLVideoElement) => v.readyState)).toBeGreaterThanOrEqual(1);
  await expect(play).toHaveCount(0);
  await expect(messages(b).getByRole("status").filter({ hasText: "Loading…" })).toHaveCount(0);
  expect(Math.abs((await video.evaluate((v) => v.getBoundingClientRect().height)) - before.tile!.height)).toBeLessThanOrEqual(1);
  await expect(video).toBeInViewport({ ratio: 1 });
  expect((await places()).above).toBe(before.above);
});

// A video played at the end of a conversation in a view lower than the player (a device held on
// its side, a low window: here 380 pixels high, with room for some 250 of the conversation under
// a player of 300) leaves the view at the end, and what comes next is followed. Once the browser
// knew the video's length, the player was brought into view by its edges; where it did not fit,
// that put its foot at the foot of the view, which took the view up by all that is under it (its
// message's "Save" line and time, and the room under the last message: 101 pixels here). That
// was taken for the reader going up from the end: nothing that came was followed (3 December
// 2026).
test("a video played at the end of a view lower than the player leaves the view at the end, and what comes next is followed", async ({
  browser,
}) => {
  const run = runId();
  const ann = await register(`ann${run}`);
  const bo = await register(`bo${run}`);
  const token = await apiToken(ann);
  const boToken = await apiToken(bo);
  const sideways = `Sideways ${run}`;
  const roomId = await createPlainRoom(token, sideways, [bo]);
  await joinRoom(boToken, roomId);
  for (let n = 1; n <= 8; n++) await sendRaw(token, roomId, { msgtype: "m.text", body: `sideways note ${n}` });
  const clip = readFileSync(CLIP);
  const uploaded = await fetch(`${LAB}/_matrix/media/v3/upload?filename=clip.webm`, {
    method: "POST",
    headers: { authorization: `Bearer ${token}`, "content-type": "video/webm" },
    body: new Uint8Array(clip),
  });
  expect(uploaded.ok).toBe(true);
  const { content_uri } = (await uploaded.json()) as { content_uri: string };
  await sendRaw(token, roomId, {
    msgtype: "m.video",
    body: "clip.webm",
    url: content_uri,
    info: { mimetype: "video/webm", size: clip.length, w: 160, h: 120, duration: 1000 },
  });

  const b = await openPage(browser, undefined, { viewport: { width: 1280, height: 380 } });
  await signIn(b, bo);
  await row(b, sideways).click();
  const play = messages(b).getByRole("button", { name: "Play video: clip.webm" });
  await expect(play).toBeVisible();
  await expect.poll(() => fromEnd(b)).toBeLessThan(1);
  // (The view is lower than the video.)
  const scroller = b.locator(".messages").first();
  const tall = await play.evaluate((tile) => tile.getBoundingClientRect().height);
  expect(await scroller.evaluate((el) => el.clientHeight)).toBeLessThan(tall);
  // A press on the part of the tile in sight, as a finger or the pointer makes it (Playwright's
  // click would first scroll the middle of the tile into view).
  const spot = await play.evaluate((tile) => {
    const view = tile.closest(".messages")!.getBoundingClientRect();
    const box = tile.getBoundingClientRect();
    return { x: box.left + box.width / 2, y: (Math.max(box.top, view.top) + Math.min(box.bottom, view.bottom)) / 2 };
  });
  await b.mouse.click(spot.x, spot.y);
  const video = messages(b).locator("video");
  await expect.poll(() => video.evaluate((v: HTMLVideoElement) => v.readyState)).toBeGreaterThanOrEqual(1);
  // At the end, with the foot of the message in sight.
  await expect.poll(() => fromEnd(b)).toBeLessThan(1);
  await expect(messages(b).getByRole("button", { name: "Save clip.webm" })).toBeInViewport({ ratio: 1 });
  // And what comes next is followed.
  await sendRaw(token, roomId, { msgtype: "m.text", body: "the film ends here" });
  await expect(messages(b).getByText("the film ends here")).toBeInViewport();
  await expect.poll(() => fromEnd(b)).toBeLessThan(1);
});

// The design system's step 4. A button without a class of its own is also a tab, a chip, an
// emoji or a heading's fold: under the pointer it shows its own component's hover, where
// it took the filled button's (the accent, raised) before; a filled button still has that.
// Whatever is pressed lays Material's layer of its own colour at 10% over its ground, and
// takes it away when let go. What went wrong is said in the error colour in a dialog too.
test("what the pointer is on shows its own hover, and what is pressed a layer over it", async ({ browser }) => {
  const run = runId();
  const ada = await register(`ada${run}`);
  const server = ada.userId.split(":").slice(1).join(":");
  const a = await openPage(browser);
  await signIn(a, ada);
  // A colour as the page has it, written as the styles write it.
  const resolved = (property: "background" | "color", css: string) =>
    a.evaluate(
      ({ property, css }) => {
        const probe = document.createElement("div");
        probe.style.setProperty(property, css);
        document.body.append(probe);
        const style = getComputedStyle(probe);
        const got = property === "color" ? style.color : style.backgroundColor;
        probe.remove();
        return got;
      },
      { property, css },
    );
  const filledHover = await resolved("background", "color-mix(in srgb, var(--md-sys-color-on-primary) 8%, var(--md-sys-color-primary))");
  const look = (target: Locator) =>
    target.evaluate((e) => {
      const style = getComputedStyle(e);
      return { ground: style.backgroundColor, shadow: style.boxShadow, layer: style.backgroundImage, colour: style.color };
    });
  const pointedAt = async (target: Locator) => {
    await target.hover();
    return look(target);
  };
  const showsOwnHover = async (target: Locator, ground: string) => {
    const seen = await pointedAt(target);
    expect(seen.ground).not.toBe(filledHover);
    expect(seen.ground).toBe(ground);
    expect(seen.shadow).toBe("none");
  };
  // Primary tabs (the picker's, the account's, who reacted's): the open one keeps its
  // indicator and its words' colour under the pointer and with the focus, its hover's layer
  // in the primary (the hover took both away before); another one under the pointer has the
  // on-surface's layer and no indicator.
  const keepsIndicator = async (open: Locator, other: Locator) => {
    await expect(open).toHaveAttribute("aria-selected", "true");
    const primary = await resolved("color", "var(--md-sys-color-primary)");
    await a.mouse.move(0, 0);
    const resting = await look(open);
    expect(resting.shadow, "the open tab's indicator").toMatch(/inset/);
    expect(resting.shadow, "the open tab's indicator").toContain(primary);
    const hovered = await pointedAt(open);
    expect(hovered.shadow, "the open tab's indicator, under the pointer").toBe(resting.shadow);
    expect(hovered.colour, "the open tab's words, under the pointer").toBe(primary);
    expect(hovered.ground).toBe(await resolved("background", "color-mix(in srgb, var(--md-sys-color-primary) 8%, transparent)"));
    await a.mouse.move(0, 0);
    await open.focus();
    const focused = await look(open);
    expect(focused.shadow, "the open tab's indicator, with the focus").toBe(resting.shadow);
    expect(focused.colour, "the open tab's words, with the focus").toBe(primary);
    await showsOwnHover(other, await resolved("background", "color-mix(in srgb, var(--md-sys-color-on-surface) 8%, transparent)"));
    expect((await look(open)).shadow, "the open tab's indicator, the pointer on another").toBe(resting.shadow);
  };

  // A filled button keeps the filled button's hover.
  await startNew(a, "New room");
  await a.getByLabel("Room name").fill(`Glazes ${run}`);
  const create = a.getByRole("button", { name: "Create room" });
  const created = await pointedAt(create);
  expect(created.ground).toBe(filledHover);
  expect(created.shadow).not.toBe("none");
  // Pressed, the layer lies over that ground, which stays; let go, it is a click.
  await a.mouse.down();
  const createPressed = await look(create);
  expect(createPressed.ground).toBe(filledHover);
  expect(createPressed.layer).toContain(await resolved("background", `color-mix(in srgb, ${createPressed.colour} 10%, transparent)`));
  await a.mouse.up();
  await expect(composer(a)).toBeEnabled();
  await say(a, "a celadon for the cups");
  await expect(messages(a).getByText("a celadon for the cups")).toBeVisible();

  // The list filter and a foldable invitation heading each have their own hover.
  const listFilter = filterButton(a);
  const filterOutline = (await look(listFilter)).shadow;
  const filterHover = await pointedAt(listFilter);
  expect(filterHover.ground).toBe(await resolved("background", "color-mix(in srgb, var(--md-sys-color-primary) 8%, transparent)"));
  expect(filterHover.shadow).toBe(filterOutline);
  const guest = await register(`bo${run}`);
  await createPlainRoom(await apiToken(guest), "Workshop", [ada]);
  const heading = a.getByRole("navigation", { name: "Rooms" }).locator(".section-header.folds > button").first();
  await showsOwnHover(heading, await resolved("background", "color-mix(in srgb, var(--md-sys-color-on-surface) 8%, transparent)"));
  expect((await look(heading)).colour).toBe(await resolved("color", "var(--md-sys-color-on-surface-variant)"));

  // Pressed: the layer, in the button's own colour, until it is let go.
  const resting = (await look(listFilter)).layer;
  await listFilter.hover();
  await a.mouse.down();
  const pressed = await look(listFilter);
  expect(pressed.layer).not.toBe(resting);
  expect(pressed.layer).toContain(await resolved("background", `color-mix(in srgb, ${pressed.colour} 10%, transparent)`));
  await a.mouse.up();
  await expect.poll(async () => (await look(listFilter)).layer).toBe(resting);

  await a.keyboard.press("Escape");

  // The emoji picker's groups and emoji.
  await a.getByRole("button", { name: "Emoji", exact: true }).click();
  const picker = a.getByRole("dialog", { name: "Emoji, GIFs and stickers" });
  const hover = await resolved("background", "var(--hover)");
  await showsOwnHover(picker.getByRole("tab", { name: "Animals & Nature" }), hover);
  await showsOwnHover(picker.getByRole("button", { name: "grinning face", exact: true }).first(), hover);
  const pickerTabs = picker.getByRole("tablist", { name: "Emoji, GIFs and stickers" });
  await keepsIndicator(pickerTabs.getByRole("tab", { name: "Emoji", exact: true }), pickerTabs.getByRole("tab", { name: "Stickers" }));
  await a.keyboard.press("Escape");
  await expect(picker).toHaveCount(0);

  // The search's tabs and filters.
  await a.getByRole("complementary").getByRole("button", { name: "Search" }).click();
  await a.keyboard.type("celadon");
  const chip = await resolved("background", "color-mix(in srgb, var(--md-sys-color-on-surface-variant) 8%, transparent)");
  const segment = await resolved("background", "color-mix(in srgb, var(--md-sys-color-on-surface) 8%, transparent)");
  await showsOwnHover(a.getByRole("radiogroup", { name: "Search" }).getByRole("radio", { name: "Messages" }), segment);
  await a.getByRole("radiogroup", { name: "Search" }).getByRole("radio", { name: "Messages" }).click();
  await showsOwnHover(a.getByRole("group", { name: "Filters" }).getByRole("button", { name: "From anyone" }), chip);
  await a.keyboard.press("Escape");

  // The account's tabs.
  await a.getByTitle("Account", { exact: true }).click();
  const account = a.getByRole("dialog", { name: "Account" });
  const accountTabs = account.getByRole("tablist", { name: "Account" });
  await accountTabs.getByRole("tab", { name: "Settings" }).click();
  await keepsIndicator(accountTabs.getByRole("tab", { name: "Settings" }), accountTabs.getByRole("tab", { name: "Devices" }));
  await account.getByRole("button", { name: "Close" }).click();
  await expect(account).toHaveCount(0);

  // A room that is not there: said in the dialog in the error colour.
  await startNew(a, "Join a room");
  await a.getByLabel("Room name or address").fill(`#nowhere-${run}:${server}`);
  await a.getByRole("button", { name: `Join #nowhere-${run}:${server}` }).click();
  const problem = a.getByRole("dialog").locator(".error-text");
  await expect(problem).toBeVisible();
  expect((await look(problem)).colour).toBe(await resolved("color", "var(--md-sys-color-error)"));
});

// On a device's touch screen, what is drawn small takes a touch 48 px each way: an area
// around it that moves nothing, and that lies over nothing else that is drawn.
test("on a touch screen, small things take a touch 48 px each way and are drawn as before", async ({ browser }) => {
  const run = runId();
  const ada = await register(`ada${run}`);
  const bo = await register(`bo${run}`);
  const boToken = await apiToken(bo);
  const roomId = await createPlainRoom(boToken, `Kiln ${run}`, [ada]);
  await joinRoom(await apiToken(ada), roomId);
  // A voice message from Bo, for its speed below.
  const uploaded = await fetch(`${LAB}/_matrix/media/v3/upload?filename=tone.ogg`, {
    method: "POST",
    headers: { authorization: `Bearer ${boToken}`, "content-type": "audio/ogg" },
    body: readFileSync(TONE),
  });
  expect(uploaded.ok).toBe(true);
  await sendRaw(boToken, roomId, {
    msgtype: "m.audio",
    body: "Voice message.ogg",
    url: ((await uploaded.json()) as { content_uri: string }).content_uri,
    info: { mimetype: "audio/ogg", duration: 2000 },
    "org.matrix.msc1767.audio": { duration: 2000, waveform: [200, 600, 1000, 600, 200] },
    "org.matrix.msc3245.voice": {},
  });
  const said = await sendRaw(boToken, roomId, { msgtype: "m.text", body: "the kiln is at 1200 degrees" });
  const reacted = await fetch(`${LAB}/_matrix/client/v3/rooms/${encodeURIComponent(roomId)}/send/m.reaction/r${run}`, {
    method: "PUT",
    headers: { authorization: `Bearer ${boToken}`, "content-type": "application/json" },
    body: JSON.stringify({ "m.relates_to": { rel_type: "m.annotation", event_id: said, key: "🔥" } }),
  });
  expect(reacted.ok).toBe(true);
  const a = await openPage(browser, undefined, { hasTouch: true, isMobile: true, viewport: { width: 390, height: 800 } });
  expect(await a.evaluate(() => matchMedia("(pointer: coarse)").matches)).toBe(true);
  await signIn(a, ada);

  // Where a touch lands, at the corners and the sides of a 46 px square around the middle;
  // and the size it is drawn at.
  const touched = (target: Locator, across = 23, down = 23) =>
    target.evaluate(
      (e, { across, down }) => {
        const box = e.getBoundingClientRect();
        const x = box.left + box.width / 2;
        const y = box.top + box.height / 2;
        const missed: string[] = [];
        for (const dx of [-1, 0, 1])
          for (const dy of [-1, 0, 1]) {
            if (dx === 0 && dy === 0) continue;
            const at = document.elementFromPoint(x + dx * across, y + dy * down);
            if (!at || !(at === e || e.contains(at))) missed.push(`${dx},${dy}: ${at?.outerHTML.slice(0, 60)}`);
          }
        return { width: Math.round(box.width), height: Math.round(box.height), missed };
      },
      { across, down },
    );
  // (Again until it holds, where it lands and its size in one look: a message's things are
  // drawn anew as it settles, and the one at hand is then measured out of the page, at 0, 0,
  // and 0 high; who has read comes in a place that opens at the motion token "medium".)
  const takes48 = async (target: Locator, drawn: { width?: number; height: number }) => {
    await expect
      .poll(async () => {
        const seen = await touched(target);
        return { missed: seen.missed, height: seen.height, width: drawn.width === undefined ? undefined : seen.width };
      })
      .toEqual({ missed: [], height: drawn.height, width: drawn.width });
  };

  // Over the list: the search and the filter button.
  const list = a.getByRole("complementary");
  await takes48(list.getByRole("button", { name: "Search" }), { width: 40, height: 40 });
  await takes48(filterButton(a), { height: 40 });
  // (The dots on a row stand at the list's edge, which cuts their area off on that side.)
  const dots = a.getByRole("button", { name: `More about Kiln ${run}` });
  const dotsTouched = await touched(dots, 12, 23);
  expect(dotsTouched.missed).toEqual([]);
  expect([dotsTouched.width, dotsTouched.height]).toEqual([28, 28]);

  // In the room: the bar's buttons and the box's, a reaction, a message's actions, which
  // stand far enough apart for each to have its own.
  await row(a, `Kiln ${run}`).click();
  await expect(messages(a).getByText("the kiln is at 1200 degrees")).toBeVisible();
  await takes48(a.locator(".room > header").getByRole("button", { name: "Search" }), { width: 40, height: 40 });
  await takes48(a.getByRole("button", { name: "Emoji", exact: true }), { width: 40, height: 40 });
  await messages(a).getByText("the kiln is at 1200 degrees").tap();
  const actions = a.locator(".message-actions").filter({ visible: true });
  await expect(actions).toBeVisible();
  for (const name of ["Reply", "React", "Copy text"]) await takes48(actions.getByRole("button", { name, exact: true }), { width: 32, height: 32 });
  const fire = messages(a).getByRole("button", { name: /🔥/ });
  expect((await touched(fire)).missed).toEqual([]);
  await messages(a).getByText("the kiln is at 1200 degrees").tap();

  // What has its area for a finger from the rules under "Touch" (styles.css) alone, being drawn
  // smaller than any icon button: who has read the newest message, a voice message's speed, the
  // day's line over the messages. axe weighs the size of what is clicked (screens.spec.ts) as it
  // is drawn, and does not see these areas: they are held here. (The line of narration under
  // the day's line takes the overlap of their areas, being later in the page: the day's line is
  // touched from above.)
  await say(a, "on Friday then");
  const friday = async () =>
    ((await rawEvents(boToken, roomId)) as { event_id?: string; content: Record<string, unknown> }[]).find((e) => e.content.body === "on Friday then")?.event_id;
  await expect.poll(friday).toBeTruthy();
  const read = await fetch(`${LAB}/_matrix/client/v3/rooms/${encodeURIComponent(roomId)}/receipt/m.read/${encodeURIComponent((await friday())!)}`, {
    method: "POST",
    headers: { authorization: `Bearer ${boToken}`, "content-type": "application/json" },
    body: "{}",
  });
  expect(read.ok).toBe(true);
  const readers = messages(a).getByRole("button", { name: /^Read by/ });
  await expect(readers).toBeVisible();
  await takes48(readers, { width: 20, height: 20 });
  await takes48(messages(a).getByRole("button", { name: /^Playback speed/ }), { width: 40, height: 20 });
  const day = await touched(messages(a).locator(".day-line").first());
  expect(day.missed.filter((miss) => !/^-?\d,1:/.test(miss))).toEqual([]);
  expect(day.height).toBe(20);

  // The lock before the room's name, by the same rules, but for the name and the line under
  // it, which keep their touches for the title, as on Android (RoomLock.kt, besideTheLock): a
  // touch left of the lock or over it is the lock's, one right of it or under it the title's.
  // (Over and under the drawing, in the name's line beside it, the lock's as well. The bar
  // stands at the window's top, past which the lock's area reaches: over the lock, a touch is
  // tried at the window's edge.)
  const lock = a.locator(".room > header").getByRole("button", { name: "Not encrypted", exact: true });
  const middle = await lock.evaluate((e) => e.getBoundingClientRect().top + e.getBoundingClientRect().height / 2);
  const locked = await touched(lock, 23, Math.min(23, Math.floor(middle)));
  expect(locked.missed).toEqual(["0,1", "1,0", "1,1"].map((at) => expect.stringMatching(new RegExp(`^${at}: <button class="title-button"`))));
  expect([locked.width, locked.height]).toEqual([16, 16]);
  expect((await touched(lock, 0, 11)).missed).toEqual([]);
});

// On a device's narrow screen (390 px, and 320), nothing on any tab of the account's dialog is
// wider than the dialog, so that it never scrolls sideways (under the settings it did, by 16 px,
// and the close button's touch area by 4 more); nor does any part of it that scrolls (the tabs
// did, the last one half out of sight).
test("the account's dialog fits a narrow touch screen on every tab", async ({ browser }) => {
  const run = runId();
  const ada = await register(`ada${run}`);
  // Two devices of one account, so that each lists the other too.
  const pages: Page[] = [];
  for (let device = 0; device < 2; device++) {
    const page = await openPage(browser, undefined, { hasTouch: true, isMobile: true, viewport: { width: 390, height: 800 } });
    expect(await page.evaluate(() => matchMedia("(pointer: coarse)").matches)).toBe(true);
    await signIn(page, ada);
    pages.push(page);
  }
  // Each tab, once what it shows has come.
  const shown: Record<string, (panel: Locator) => Promise<void>> = {
    Profile: (panel) => expect(panel.getByRole("button", { name: "Change name" })).toBeEnabled(),
    Settings: (panel) => expect(panel.getByRole("radiogroup", { name: "Groups" })).toBeVisible(),
    // (Until the device is checked: a loader, its words after a moment.)
    Security: (panel) => expect(panel.locator(".loading")).toHaveCount(0),
    Devices: (panel) => expect(panel.locator(".device")).toHaveCount(2),
  };
  for (const [index, page] of pages.entries()) {
    await page.getByTitle("Account", { exact: true }).click();
    const dialog = page.getByRole("dialog", { name: "Account" });
    for (const width of [390, 320]) {
      await page.setViewportSize({ width, height: 800 });
      for (const [name, loaded] of Object.entries(shown)) {
        await dialog.getByRole("tab", { name }).click();
        const panel = dialog.getByRole("tabpanel", { name });
        await expect(panel).toBeVisible();
        await loaded(panel);
        // What scrolls sideways (the dialog itself, and anything in it that scrolls), and what
        // lies past the dialog's sides outside those (what is cut off where it stands aside).
        const wide = await dialog.evaluate((d) => {
          const found: string[] = [];
          const named = (e: Element) => `${e.tagName.toLowerCase()}.${[...e.classList].join(".")} "${(e.textContent ?? "").slice(0, 24)}"`;
          const edge = d.getBoundingClientRect();
          for (const e of [d, ...d.querySelectorAll("*")]) {
            const scrolls = ["auto", "scroll"].includes(getComputedStyle(e).overflowX);
            if ((e === d || scrolls) && e.scrollWidth > e.clientWidth) found.push(`${named(e)} scrolls by ${e.scrollWidth - e.clientWidth}`);
            let held = false;
            for (let up = e.parentElement; up && up !== d; up = up.parentElement) held ||= getComputedStyle(up).overflowX !== "visible";
            const box = e.getBoundingClientRect();
            if (e === d || held || box.width === 0) continue;
            const past = Math.max(edge.left - box.left, box.right - edge.right);
            if (past > 0.5) found.push(`${named(e)} lies ${past.toFixed(1)} past the dialog`);
          }
          return found;
        });
        // (Each one said, not only the first.)
        expect.soft(wide, `device ${index + 1}, ${width} px, ${name}`).toEqual([]);
      }
    }
  }
});

// The design system's list row and section header (ListRow.tsx, SectionHeader.tsx), as the
// Android app's PeopleTest has them: someone with their address is a row of two lines, 72 px
// with a picture of 40, wherever people are listed; a name alone in a dialog is a compact
// row, 48 with 36; in a dialog or a panel a row's picture stands where the title and the
// field begin, and its words 16 px after it; a group's header is title-small, says its count
// in its words, and begins there too.
test("people are listed in one kind of row, in line with the title and the field", async ({ browser }) => {
  const run = runId();
  const ada = await register(`ada${run}`);
  const bo = await register(`bo${run}`);
  const cy = await register(`cy${run}`);
  const adaToken = await apiToken(ada);
  const boToken = await apiToken(bo);
  const cyToken = await apiToken(cy);
  const roomId = await createPlainRoom(adaToken, `Kiln ${run}`, [bo, cy]);
  await createPlainRoom(adaToken, `Glaze ${run}`);
  await joinRoom(boToken, roomId);
  await joinRoom(cyToken, roomId);
  const said = await sendRaw(boToken, roomId, { msgtype: "m.text", body: "the kiln is at 1200 degrees" });
  const as = async (token: string, method: string, path: string, body: unknown) => {
    const answer = await fetch(`${LAB}/_matrix/client/v3/rooms/${encodeURIComponent(roomId)}${path}`, {
      method,
      headers: { authorization: `Bearer ${token}`, "content-type": "application/json" },
      body: JSON.stringify(body),
    });
    expect(answer.ok, `${path}: ${answer.status}`).toBe(true);
  };
  // A thumb from Bo and from Cy, and Ada's own party popper.
  for (const [token, key] of [
    [boToken, "👍"],
    [cyToken, "👍"],
    [adaToken, "🎉"],
  ]) {
    await as(token!, "PUT", `/send/m.reaction/r${runId()}`, { "m.relates_to": { rel_type: "m.annotation", event_id: said, key } });
  }
  await as(boToken, "POST", `/receipt/m.read/${encodeURIComponent(said)}`, {});
  // (Cy a moment after Bo: who read it last is listed first.)
  await new Promise((done) => setTimeout(done, 1100));
  await as(cyToken, "POST", `/receipt/m.read/${encodeURIComponent(said)}`, {});
  const a = await openPage(browser);
  await signIn(a, ada);

  const box = async (target: Locator) => (await target.boundingBox())!;
  // (Within a pixel: sizes in rem land between pixels.)
  const near = (actual: number, expected: number, what: string) => expect(Math.abs(actual - expected), `${what}: ${actual}, not ${expected}`).toBeLessThan(1.01);
  // A row's height, its picture's size, and where its picture and its words begin.
  const measured = async (target: Locator) => {
    const [whole, picture, words] = await Promise.all([box(target), box(target.locator(".avatar")), box(target.locator(".list-row-headline"))]);
    return { height: whole.height, picture: picture.width, at: picture.x, words: words.x };
  };
  const lined = (seen: { at: number; words: number }, edge: number, picture: number, what: string) => {
    near(seen.at, edge, `${what}'s picture, from the edge`);
    near(seen.words, edge + picture + 16, `${what}'s words`);
  };

  // A picker: whoever is found is a row of two lines, its picture where the field and the
  // dialog's title begin.
  await startNew(a, "Chat with someone");
  const starting = a.getByRole("dialog", { name: "Chat with someone" });
  const field = starting.getByLabel("Who do you want to talk to?");
  await field.fill(bo.userId);
  const found = starting.getByRole("button", { name: bo.userId });
  await expect(found).toBeVisible();
  let seen = await measured(found);
  const fieldEdge = (await box(field)).x;
  near(seen.height, 72, "someone found");
  near(seen.picture, 40, "their picture");
  lined(seen, fieldEdge, 40, "someone found");
  near((await box(starting.getByRole("heading", { name: "Chat with someone" }))).x, fieldEdge, "the title");
  await starting.getByRole("button", { name: "Close" }).click();

  // The room's people: in groups under headers, in line with the search field.
  await row(a, `Kiln ${run}`).click();
  await expect(messages(a).getByText("the kiln is at 1200 degrees")).toBeVisible();
  const panel = await roomInfo(a, "People");
  const people = panel.getByRole("list", { name: "People" });
  const admins = people.getByRole("heading", { name: "Admins (1)", level: 4 });
  await expect(admins).toBeVisible();
  await expect(admins).toHaveCSS("font-size", "14px");
  await expect(admins).toHaveCSS("font-weight", "500");
  const searchEdge = (await box(panel.getByLabel("Find someone in this room"))).x;
  near((await box(admins.locator(".section-header-title"))).x, searchEdge, "a group's header");
  seen = await measured(people.getByRole("button", { name: new RegExp(bo.userId) }));
  near(seen.height, 72, "a member");
  near(seen.picture, 40, "a member's picture");
  lined(seen, searchEdge, 40, "a member");
  await panel.getByRole("button", { name: "Close" }).click();

  // Someone to name: a row of two lines too, the one the keys are on chosen.
  await composer(a).pressSequentially(`@${bo.name.slice(0, 4)}`);
  const option = a.getByRole("listbox", { name: "People to mention" }).getByRole("option");
  await expect(option).toHaveCount(1);
  await expect(option).toHaveAttribute("aria-selected", "true");
  seen = await measured(option);
  near(seen.height, 72, "someone to name");
  near(seen.picture, 40, "their picture");
  await composer(a).fill("");

  // Who read it, in the dialog as who reacted is, after Element X's "Seen by" (asked
  // 2026-12-02): the latest first, each as people are listed elsewhere (their picture, their
  // name and their address, a row of two lines in line with the title), and when they read
  // it at the end: the time alone today.
  const readMark = messages(a).getByRole("button", { name: `Read by ${cy.name}, ${bo.name}` });
  await readMark.click();
  const readers = a.getByRole("dialog", { name: "Read by" });
  let titleEdge = (await box(readers.getByRole("heading", { name: "Read by" }))).x;
  const readRows = readers.getByRole("list", { name: "Read by" }).getByRole("button");
  await expect(readRows).toHaveCount(2);
  const readParts = () =>
    readRows.evaluateAll((all) => all.map((row) => ["headline", "supporting", "meta"].map((part) => row.querySelector(`.list-row-${part}`)?.textContent ?? "")));
  const time = /^\d{1,2}:\d{2}(\s?[AP]M)?$/i;
  let read = await readParts();
  expect(read.map(([name, id]) => [name, id])).toEqual([
    [cy.name, cy.userId],
    [bo.name, bo.userId],
  ]);
  for (const [name, , when] of read) expect(when, `when ${name} read it`).toMatch(time);
  seen = await measured(readRows.filter({ hasText: bo.userId }));
  near(seen.height, 72, "a reader");
  near(seen.picture, 40, "a reader's picture");
  lined(seen, titleEdge, 40, "a reader");
  await readers.getByRole("button", { name: "Close" }).click();

  // Who reacted, with a right click on a reaction: tabs, "All" first and then each reaction
  // with how many gave it, in the message's order. In "All" a row of two lines for each
  // reaction of each person: the reaction as large as a picture, where pictures stand, the
  // person's name and under it what the reaction is called; one's own marked as the room's
  // people have it. A reaction's tab lists who gave it as people are listed elsewhere.
  await expect(messages(a).getByRole("button", { name: "🎉, 1" })).toBeVisible();
  // (In the order the message has them, which is the order of its chips.)
  const order = (await messages(a).locator(".reactions.given .reaction").allTextContents()).map((chip) => chip.replace(/\s*\d+$/, ""));
  expect([...order].sort()).toEqual(["🎉", "👍"]);
  await messages(a).getByRole("button", { name: "👍, 2" }).click({ button: "right" });
  const reactions = a.getByRole("dialog", { name: "Reactions" });
  titleEdge = (await box(reactions.getByRole("heading", { name: "Reactions" }))).x;
  const tabs = reactions.getByRole("tablist", { name: "Reactions" }).getByRole("tab");
  await expect(tabs).toHaveCount(3);
  const counted = { "👍": 2, "🎉": 1 } as Record<string, number>;
  for (const [at, name] of ["All 3", ...order.map((emoji) => `${emoji} ${counted[emoji]}`)].entries()) await expect(tabs.nth(at)).toHaveAccessibleName(name);
  await expect(tabs.nth(0)).toHaveAttribute("aria-selected", "true");
  await expect(tabs.nth(0)).toHaveCSS("font-size", "14px");
  let shown = reactions.getByRole("tabpanel", { name: "All" }).getByRole("button");
  await expect(shown).toHaveCount(3);
  // Each reaction of each person, the reactions in the tabs' order, and who gave each as
  // they gave it.
  const rows = await shown.evaluateAll((all) =>
    all.map((row) => ["emoji", "headline", "supporting", "meta"].map((part) => row.querySelector(`.list-row-${part}`)?.textContent ?? "").join(" | ")),
  );
  expect(rows.map((row) => row.split(" | ")[0])).toEqual(order.flatMap((emoji) => Array(counted[emoji]).fill(emoji)));
  expect([...rows].sort()).toEqual(
    [`👍 | ${bo.name} | thumbs up | `, `👍 | ${cy.name} | thumbs up | `, `🎉 | ${ada.name} | party popper | You`].sort(),
  );
  // A row's height, where its reaction stands and how large its room is, how large the
  // emoji is as it is drawn (its ink: the glyph in the row's own font and size, drawn on a
  // canvas and looked over), and where its words begin.
  const reactionRow = async (row: Locator) => {
    const [whole, emoji, words] = await Promise.all([box(row), box(row.locator(".list-row-emoji")), box(row.locator(".list-row-headline"))]);
    const ink = await row.locator(".list-row-emoji").evaluate((element) => {
      const style = getComputedStyle(element);
      const size = parseFloat(style.fontSize);
      const canvas = document.createElement("canvas");
      canvas.width = canvas.height = Math.ceil(size * 3);
      const drawing = canvas.getContext("2d")!;
      drawing.font = `${style.fontSize} ${style.fontFamily}`;
      drawing.textBaseline = "middle";
      drawing.fillText(element.textContent ?? "", size, size * 1.5);
      const { data } = drawing.getImageData(0, 0, canvas.width, canvas.height);
      let [left, right, top, bottom] = [Infinity, -Infinity, Infinity, -Infinity];
      for (let y = 0; y < canvas.height; y++) {
        for (let x = 0; x < canvas.width; x++) {
          if (data[(y * canvas.width + x) * 4 + 3]! > 32) [left, right, top, bottom] = [Math.min(left, x), Math.max(right, x), Math.min(top, y), Math.max(bottom, y)];
        }
      }
      return { width: right - left + 1, height: bottom - top + 1 };
    });
    return { height: whole.height, emoji, ink, at: emoji.x, words: words.x };
  };
  const thumb = await reactionRow(shown.filter({ hasText: bo.name }));
  near(thumb.height, 72, "a reaction in All");
  lined(thumb, titleEdge, 40, "a reaction in All");
  near(thumb.emoji.width, 40, "the emoji's room");
  near(thumb.emoji.height, 40, "the emoji's room, high");
  // The dialog stays as high whichever tab is open: as high as "All" needs, a shorter tab's
  // rows at the top of that room, with room under them (asked 2026-12-01: it jumped between
  // its tabs). Its top stays where it is, and its tabs' first row where "All"'s was.
  const tabPanel = () => reactions.getByRole("tabpanel");
  const onAll = { dialog: await box(reactions), list: await box(tabPanel()), first: await box(shown.first()) };
  near(onAll.list.height, 3 * 72, "All's list, as high as its three rows");
  const held = async (what: string) => {
    const [dialog, list, first] = await Promise.all([box(reactions), box(tabPanel()), box(tabPanel().getByRole("button").first())]);
    near(dialog.height, onAll.dialog.height, `the dialog's height on ${what}`);
    near(dialog.y, onAll.dialog.y, `the dialog's top on ${what}`);
    near(list.height, onAll.list.height, `the list's height on ${what}`);
    near(first.y, onAll.first.y, `the first row on ${what}`);
  };
  await designShot(a, "reactions-height-all");

  // One reaction's tab: who gave it, each with their picture, name and address.
  const thumbsTab = reactions.getByRole("tab", { name: "👍 2" });
  await thumbsTab.click();
  await expect(thumbsTab).toHaveAttribute("aria-selected", "true");
  await expect(tabs.nth(0)).toHaveAttribute("aria-selected", "false");
  shown = reactions.getByRole("tabpanel", { name: "thumbs up" }).getByRole("button");
  await expect(shown).toHaveCount(2);
  for (const person of [bo, cy]) {
    const one = shown.filter({ hasText: person.userId });
    await expect(one.locator(".list-row-headline")).toHaveText(person.name);
    await expect(one.locator(".list-row-supporting")).toHaveText(person.userId);
    await expect(one.locator(".avatar")).toBeVisible();
    await expect(one.locator(".list-row-meta")).toHaveCount(0);
  }
  seen = await measured(shown.first());
  near(seen.height, 72, "one who gave the thumb");
  near(seen.picture, 40, "their picture");
  lined(seen, titleEdge, 40, "one who gave the thumb");
  await held("the thumb's tab");
  // The reaction in All as large as a picture here: its room, and the emoji as drawn, the
  // larger of its sides within a tenth of the picture's (an emoji's own shape: a thumb is
  // taller than it is wide).
  near(thumb.emoji.width, seen.picture, "the emoji's room, beside a picture");
  const drawn = Math.max(thumb.ink.width, thumb.ink.height);
  expect(drawn / seen.picture, `the thumb drawn ${thumb.ink.width} by ${thumb.ink.height} px, a picture ${seen.picture}`).toBeGreaterThan(0.9);
  expect(drawn / seen.picture, `the thumb drawn ${thumb.ink.width} by ${thumb.ink.height} px, a picture ${seen.picture}`).toBeLessThan(1.1);
  await reactions.getByRole("tab", { name: "🎉 1" }).click();
  shown = reactions.getByRole("tabpanel", { name: "party popper" }).getByRole("button");
  await expect(shown).toHaveCount(1);
  await expect(shown.first().locator(".list-row-headline")).toHaveText(ada.name);
  await expect(shown.first().locator(".list-row-meta")).toHaveText("You");
  await held("the party popper's tab");
  await designShot(a, "reactions-height-tab");
  // (Under the pointer, as it is after the click, the open tab keeps its indicator.)
  const partyTab = reactions.getByRole("tab", { name: "🎉 1" });
  await partyTab.hover();
  expect(await partyTab.evaluate((tab) => getComputedStyle(tab).boxShadow), "the open tab's indicator, under the pointer").toMatch(/inset/);
  await tabs.nth(0).click();
  await expect(reactions.getByRole("tabpanel", { name: "All" }).getByRole("button")).toHaveCount(3);
  await held("All again");
  // In a window too low for "All": the dialog as high as a dialog may be (the browser's own
  // limit, 2em and 6px less than the window), on every tab; the list scrolls under the title
  // and the tabs, which stay in sight, and a tab with less in it does not.
  const wide = a.viewportSize()!;
  await a.setViewportSize({ width: wide.width, height: 300 });
  const scrolls = () => tabPanel().evaluate((list) => list.scrollHeight > list.clientHeight + 1);
  const low = await box(reactions);
  const em = await reactions.evaluate((dialog) => parseFloat(getComputedStyle(dialog).fontSize));
  near(low.height, 300 - 2 * em - 6, "the dialog in a low window");
  expect(await scrolls(), "All's list scrolls in a low window").toBe(true);
  for (const name of ["🎉 1", "👍 2", "All 3"]) {
    await reactions.getByRole("tab", { name }).click();
    await expect(reactions.getByRole("tab", { name })).toHaveAttribute("aria-selected", "true");
    const now = await box(reactions);
    near(now.height, low.height, `the dialog in a low window, on ${name}`);
    near(now.y, low.y, `the dialog's top in a low window, on ${name}`);
    await expect(reactions.getByRole("tab", { name })).toBeInViewport({ ratio: 1 });
    expect(await scrolls(), `${name}'s list scrolls in a low window`).toBe(name !== "🎉 1");
  }
  await a.setViewportSize(wide);
  // A click on someone leads to who it is.
  await reactions.getByRole("tabpanel", { name: "All" }).getByRole("button", { name: new RegExp(`^${cy.name} `) }).click();
  await expect(reactions).toHaveCount(0);
  const about = a.getByRole("complementary", { name: `About ${cy.name}` });
  await expect(about).toBeVisible();
  await about.getByRole("button", { name: "Close" }).click();

  // Where to forward to: rooms by name alone, compact as well.
  const line = messages(a).getByRole("listitem").filter({ has: a.locator(".text", { hasText: "the kiln is at 1200 degrees" }) });
  await line.locator(".text").first().hover();
  await line.getByRole("button", { name: "More", exact: true }).click();
  await a.getByRole("menu", { name: "Message actions" }).getByRole("menuitem", { name: "Forward", exact: true }).click();
  const forwarding = a.getByRole("dialog", { name: "Forward to" });
  titleEdge = (await box(forwarding.getByRole("heading", { name: "Forward to" }))).x;
  seen = await measured(forwarding.locator(".list-row", { hasText: `Glaze ${run}` }));
  near(seen.height, 48, "a room to forward to");
  near(seen.picture, 36, "its picture");
  lined(seen, titleEdge, 36, "a room to forward to");
  await forwarding.getByRole("button", { name: "Close" }).click();

  // Who read it, seen a day later: yesterday, and at what time. (Last: the page's clock
  // stands still from here.)
  await a.clock.setFixedTime(new Date(Date.now() + 24 * 60 * 60 * 1000));
  await readMark.click();
  await expect(readRows).toHaveCount(2);
  read = await readParts();
  for (const [name, , when = ""] of read) {
    expect(when, `when ${name} read it, a day later`).toMatch(/^Yesterday, /);
    expect(when.replace(/^Yesterday, /, ""), `when ${name} read it, a day later`).toMatch(time);
  }
  await readers.getByRole("button", { name: "Close" }).click();
});

// The rooms in the same rows and headers (ListRow.tsx, SectionHeader.tsx), as the Android
// app's RoomsLookTest has them: a room is a row of two lines, 72 px with a picture of 40, its
// name in weight 600 while something waits in it; at its end the time, and under it a call
// going on and the badge side by side, 16 px from the words. A section's header is as tall
// as a touch, its chevron in line with the pictures; folded, it counts its rooms and puts
// its badge where the rows' badges end. The search's conversations are the list's own rows,
// in line with the field; a space's room to join is a row with a filled "Join"; a room left
// is a compact row in line with the dialog's title, with its answers under it; a public
// room's topic is a third line of its own (84 px), where the server lists rooms.
test("rooms are listed in one kind of row, their badges in line", async ({ browser }) => {
  const run = runId();
  const ada = await register(`ada${run}`);
  const bo = await register(`bo${run}`);
  const adaToken = await apiToken(ada);
  const boToken = await apiToken(bo);
  const server = ada.userId.split(":").slice(1).join(":");
  // Bo's rooms: one Ada is in, where he says two things and a call goes on; one she is
  // invited to; a space with a room she is in and one she is not, both public.
  const kiln = await createPlainRoom(boToken, `Kiln ${run}`, [ada]);
  await joinRoom(adaToken, kiln);
  await createPlainRoom(boToken, `Glaze ${run}`, [ada]);
  const raku = await createPublicRoom(boToken, `Raku ${run}`, `raku-${run}`, "Smoke and fire");
  const throwing = await createPublicRoom(boToken, `Throwing ${run}`, `throwing-${run}`, "At the wheel");
  const space = await createSpace(boToken, `Studio ${run}`, `studio-${run}`, [raku, throwing], server);
  await joinRoom(adaToken, raku);
  await joinRoom(adaToken, space);
  const who = (await (await fetch(`${LAB}/_matrix/client/v3/account/whoami`, { headers: { Authorization: `Bearer ${boToken}` } })).json()) as { device_id: string };
  const calling = await fetch(`${LAB}/_matrix/client/v3/rooms/${encodeURIComponent(kiln)}/state/org.matrix.msc3401.call.member/${encodeURIComponent(`_${bo.userId}_${who.device_id}`)}`, {
    method: "PUT",
    headers: { "Content-Type": "application/json", Authorization: `Bearer ${boToken}` },
    body: JSON.stringify({
      application: "m.call",
      call_id: "",
      scope: "m.room",
      device_id: who.device_id,
      expires: 3_600_000,
      focus_active: { type: "livekit", focus_selection: "oldest_membership" },
      foci_preferred: [{ type: "livekit", livekit_service_url: "https://sfu.example", livekit_alias: kiln }],
    }),
  });
  expect(calling.ok, String(calling.status)).toBe(true);
  await sendRaw(boToken, kiln, { msgtype: "m.text", body: "the kiln is lit" });
  await sendRaw(boToken, kiln, { msgtype: "m.text", body: "bring your own glaze" });
  const a = await openPage(browser);
  await signIn(a, ada);

  const box = async (target: Locator) => (await target.boundingBox())!;
  // (Within a pixel: sizes in rem land between pixels.)
  const near = (actual: number, expected: number, what: string) => expect(Math.abs(actual - expected), `${what}: ${actual}, not ${expected}`).toBeLessThan(1.01);
  const right = (seen: { x: number; width: number }) => seen.x + seen.width;
  // A row's height, its picture's size, and where its picture and its words begin.
  const measured = async (target: Locator) => {
    const [whole, picture, words] = await Promise.all([box(target), box(target.locator(".avatar")), box(target.locator(".list-row-headline"))]);
    return { height: whole.height, picture: picture.width, at: picture.x, words: words.x, end: right(whole) };
  };
  const lined = (seen: { at: number; words: number }, edge: number, picture: number, what: string) => {
    near(seen.at, edge, `${what}'s picture, from the edge`);
    near(seen.words, edge + picture + 16, `${what}'s words`);
  };

  // The list: a room with something waiting, and a call going on in it.
  const nav = a.getByRole("navigation", { name: "Rooms" });
  const kilnRow = row(a, `Kiln ${run}`);
  await expect(kilnRow).toContainText("bring your own glaze");
  const call = kilnRow.getByRole("img", { name: "A call is going on" });
  await expect(call).toBeVisible();
  // What waits in it: Bo's two messages. Signed in after them, the device holds the room's
  // newest message alone and counts one, until it has paged the room back to Ada's joining
  // and counts both (unread_gaps.rs): the badge is read once it says so, not at its first
  // number. (Read at once, it said 1 where the folded header said 2 a moment later: on a
  // busy machine, 3 December 2026, and 13 times in 20 beside a whole run of the tests.) The
  // lab Synapse gives no counts and pages nothing back without a read receipt: one, there.
  const badge = kilnRow.locator(".badge");
  const waiting = (await countsWhatCameBeforeASignIn()) ? "2" : "1";
  await expect(badge).toHaveText(waiting);
  const edge = (await box(nav)).x + 16;
  let seen = await measured(kilnRow);
  near(seen.height, 72, "a room");
  near(seen.picture, 40, "its picture");
  lined(seen, edge, 40, "a room");
  await expect(kilnRow.locator(".list-row-headline")).toHaveCSS("font-weight", "600");
  await expect(row(a, `Raku ${run}`).locator(".list-row-headline")).toHaveCSS("font-weight", "400");
  near((await box(row(a, `Raku ${run}`))).height, 72, "a room read");
  // At its end the time, the call and the badge side by side under it, all ending 16 px
  // from the list's edge (12 in the row, which stands 4 in), 16 px from the words.
  const meta = kilnRow.locator(".list-row-meta");
  await expect(meta).toHaveCSS("font-variant-numeric", "tabular-nums");
  const [metaBox, timeBox, callBox, badgeBox, wordsBox] = await Promise.all([box(meta), box(kilnRow.locator("time")), box(call), box(badge), box(kilnRow.locator(".list-row-text"))]);
  near(right(metaBox), seen.end - 12, "the end of the row's time and badge");
  near(right(timeBox), right(metaBox), "the time's end");
  near(right(badgeBox), right(metaBox), "the badge's end");
  near(callBox.y + callBox.height / 2, badgeBox.y + badgeBox.height / 2, "the call beside the badge");
  expect(right(callBox)).toBeLessThan(badgeBox.x);
  expect(callBox.y).toBeGreaterThan(timeBox.y + timeBox.height - 1);
  near(metaBox.x, right(wordsBox) + 16, "the time, from the words");
  const rowBadgeEnd = right(badgeBox);

  // A section's header: as tall as a touch, its chevron in line with the pictures.
  await kilnRow.click({ button: "right" });
  await a.getByRole("menuitem", { name: "Mark as low priority" }).click();
  await expandSection(a, "Low priority");
  const header = nav.getByRole("heading", { name: /^Low priority/ }).getByRole("button");
  await expect(header).toHaveAttribute("aria-expanded", "true");
  near((await box(header)).height, 48, "a section's header");
  near((await box(header.locator(".icon"))).x, edge, "its chevron");
  await expect(header).toHaveCSS("font-size", "14px");
  await expect(header).toHaveCSS("font-weight", "500");
  // Folded: how many it holds in its words, and what waits in them at its end, in line.
  await header.click();
  await expect(kilnRow).toHaveCount(0);
  await expect(header).toHaveAttribute("aria-expanded", "false");
  await expect(header.locator(".section-header-title")).toHaveText("Low priority (1)");
  await expect(header.locator(".badge")).toHaveText(waiting);
  near(right(await box(header.locator(".badge"))), rowBadgeEnd, "a folded section's badge");
  await header.click();
  await expect(kilnRow).toBeVisible();

  // A space: its room still to join is a row, with a filled "Join".
  await a.getByRole("group", { name: "Spaces" }).getByRole("button", { name: `Studio ${run}` }).click();
  const offered = a.getByRole("list", { name: "Rooms of this space to join" }).getByRole("listitem");
  await expect(offered).toHaveCount(1);
  seen = await measured(offered.locator(".list-row"));
  near(seen.height, 72, "a room to join");
  lined(seen, edge, 40, "a room to join");
  await expect(offered.getByRole("button", { name: `Join: Throwing ${run}` })).toHaveClass(/filled/);
  near((await box(nav.getByRole("heading", { name: "More in this space" }).locator(".section-header-title"))).x, edge, "its header");
  await a.getByRole("group", { name: "Spaces" }).getByRole("button", { name: "All spaces", exact: true }).click();

  // The search's conversations: the list's own rows, their pictures in line with the field.
  await a.locator(".sidebar").getByRole("button", { name: "Search", exact: true }).click();
  const search = a.getByRole("complementary", { name: "Search" });
  const field = search.getByRole("searchbox");
  await field.fill(`Kiln ${run}`);
  const found = search.getByRole("list", { name: "Chats" }).getByRole("button", { name: new RegExp(`^Kiln ${run}`) });
  await expect(found).toBeVisible();
  await expect(found.getByRole("img", { name: "A call is going on" })).toBeVisible();
  seen = await measured(found);
  near(seen.height, 72, "a conversation found");
  lined(seen, (await box(field)).x, 40, "a conversation found");
  await search.getByRole("button", { name: "Close" }).click();

  // A room left: a compact row in line with the dialog's title, its answers under it, the
  // filled one last.
  await expect(row(a, `Raku ${run}`)).toBeVisible();
  const left = await fetch(`${LAB}/_matrix/client/v3/rooms/${encodeURIComponent(raku)}/leave`, {
    method: "POST",
    headers: { "Content-Type": "application/json", Authorization: `Bearer ${adaToken}` },
    body: "{}",
  });
  expect(left.ok).toBe(true);
  await a.getByRole("button", { name: "Rooms you left (1)" }).click();
  const leftList = a.getByRole("dialog", { name: "Rooms you left" });
  const titleEdge = (await box(leftList.getByRole("heading", { name: "Rooms you left" }))).x;
  seen = await measured(leftList.locator(".list-row"));
  near(seen.height, 48, "a room left");
  near(seen.picture, 36, "its picture");
  lined(seen, titleEdge, 36, "a room left");
  const forget = leftList.getByRole("button", { name: `Forget: Raku ${run}` });
  const again = leftList.getByRole("button", { name: `Join again: Raku ${run}` });
  // (Forgetting in red words, as what cannot be had back: step 6's danger rule.)
  await expect(forget).toHaveClass(/\bdanger\b/);
  await expect(forget).not.toHaveClass(/outlined|filled/);
  await expect(again).toHaveClass(/filled/);
  const [forgetBox, againBox] = await Promise.all([box(forget), box(again)]);
  expect(forgetBox.x).toBeGreaterThanOrEqual(seen.words - 1);
  expect(right(forgetBox)).toBeLessThan(againBox.x);
  expect(forgetBox.y).toBeGreaterThanOrEqual((await box(leftList.locator(".list-row"))).y + seen.height - 1);
  near(right(againBox), seen.end - 12, "the answers' end");
  await leftList.getByRole("button", { name: "Close" }).click();

  // A public room: its topic a third line of its own, the row 84 px high. (The lab's Synapse
  // lists none.)
  if (!(await listsPublicRoom(adaToken, `Throwing ${run}`))) return;
  await startNew(a, "Join a room");
  const joining = a.getByRole("dialog", { name: "Join a room" });
  await joining.getByLabel("Room name or address").fill(`Throwing ${run}`);
  const listed = joining.getByRole("list", { name: "Public rooms" }).getByRole("listitem");
  await expect(listed).toHaveCount(1);
  const publicRow = listed.locator(".list-row");
  await expect(publicRow.locator(".list-row-supporting")).toHaveText([`1 person · #throwing-${run}:${server}`, "At the wheel"]);
  seen = await measured(publicRow);
  near(seen.height, 84, "a public room with a topic");
  lined(seen, (await box(joining.getByRole("heading", { name: "Join a room" }))).x, 40, "a public room");
  await expect(listed.getByRole("button", { name: `Join: Throwing ${run}` })).toHaveClass(/filled/);
});

// What can be done, in the same rows (ListRow.tsx), as the Android app's ActionsLookTest has
// them: on a page a row of one line, 56 px, its drawing of 24 at 16 px from the list's edge
// (in line with the panel's words) and its words 16 after it; a page behind it marked by a
// chevron, the people's with how many are banned before it; a file a row of two lines with its
// thumbnail, the way to its message under the words; a thread a row of three lines with the
// picture of who began it. In a menu the same rows at 48 px, every word in line, where those
// without a drawing keep its room and the one that holds is ticked or chosen there. What cannot
// be undone, takes someone out or tells on them (leave, remove, ban, delete, and every
// "Report") is in the error colour, its words and its drawing, on a menu and on a page alike.
test("what can be done is listed in one kind of row, the red ones red", async ({ browser }) => {
  const run = runId();
  const ada = await register(`ada${run}`);
  const bo = await register(`bo${run}`);
  const cy = await register(`cy${run}`);
  const adaToken = await apiToken(ada);
  const boToken = await apiToken(bo);
  // Ada's room, where Bo speaks, shares a picture and begins a thread that Ada answers; Cy is
  // banned from it.
  const roomId = await createPlainRoom(adaToken, `Kiln ${run}`, [bo]);
  await joinRoom(boToken, roomId);
  const banned = await fetch(`${LAB}/_matrix/client/v3/rooms/${encodeURIComponent(roomId)}/ban`, {
    method: "POST",
    headers: { authorization: `Bearer ${adaToken}`, "content-type": "application/json" },
    body: JSON.stringify({ user_id: cy.userId }),
  });
  expect(banned.ok, String(banned.status)).toBe(true);
  const uploaded = await fetch(`${LAB}/_matrix/media/v3/upload?filename=picture.png`, {
    method: "POST",
    headers: { authorization: `Bearer ${boToken}`, "content-type": "image/png" },
    body: readFileSync(PICTURE),
  });
  const { content_uri } = (await uploaded.json()) as { content_uri: string };
  await sendRaw(boToken, roomId, { msgtype: "m.image", body: "glaze.png", url: content_uri, info: { mimetype: "image/png", w: 64, h: 48 } });
  const root = await sendRaw(boToken, roomId, { msgtype: "m.text", body: "a glaze test on Friday" });
  await sendRaw(adaToken, roomId, {
    msgtype: "m.text",
    body: "I will bring the cones",
    "m.relates_to": { rel_type: "m.thread", event_id: root, is_falling_back: true, "m.in_reply_to": { event_id: root } },
  });
  await sendRaw(boToken, roomId, { msgtype: "m.text", body: "the kiln is at 1200 degrees" });
  const a = await openPage(browser);
  await signIn(a, ada);

  const box = async (target: Locator) => (await target.boundingBox())!;
  const right = (seen: { x: number; width: number }) => seen.x + seen.width;
  // (Within a pixel: sizes in rem land between pixels.)
  const near = (actual: number, expected: number, what: string) => expect(Math.abs(actual - expected), `${what}: ${actual}, not ${expected}`).toBeLessThan(1.01);
  // The colours of the theme's roles, as the browser computes them.
  const role = (name: string) =>
    a.evaluate((name) => {
      const probe = document.createElement("span");
      probe.style.color = `var(${name})`;
      document.body.append(probe);
      const colour = getComputedStyle(probe).color;
      probe.remove();
      return colour;
    }, name);
  const error = await role("--md-sys-color-error");
  const primary = await role("--md-sys-color-primary");
  const colour = (target: Locator) => target.evaluate((el) => getComputedStyle(el).color);
  /**
   * A row of what can be done: how high it is, where its drawing (or what stands in its place)
   * and its words begin, and whether the two are in the error colour.
   */
  const measured = async (target: Locator) => {
    const lead = target.locator(":scope > .icon, :scope > .list-row-radio, :scope > .avatar, :scope > .list-row-thumbnail").first();
    const words = target.locator(".list-row-headline");
    const [whole, drawing, headline] = await Promise.all([box(target), box(lead), box(words)]);
    const red = (await colour(words)) === error && (await colour(lead)) === error;
    const plain = (await colour(words)) !== error && (await colour(lead)) !== error;
    return { height: whole.height, at: drawing.x, size: drawing.width, words: headline.x, end: right(whole), red, plain };
  };
  /** Rows of what can be done at `edge`, `height` high, their drawings of 24 there and the words 16 after them; those named in `red` red, the rest not. */
  const lined = async (rows: Locator, edge: number, height: number, red: string[], what: string) => {
    const names = await rows.locator(".list-row-headline").allTextContents();
    expect(names.length, `${what}: rows`).toBeGreaterThan(0);
    for (const [index, name] of names.entries()) {
      const seen = await measured(rows.nth(index));
      near(seen.height, height, `${what}: "${name}"'s height`);
      near(seen.at, edge, `${what}: "${name}"'s drawing`);
      near(seen.size, 24, `${what}: "${name}"'s drawing's size`);
      near(seen.words, edge + 24 + 16, `${what}: "${name}"'s words`);
      expect(red.includes(name) ? seen.red : seen.plain, `${what}: "${name}" ${red.includes(name) ? "in" : "not in"} the error colour`).toBe(true);
    }
    return names;
  };

  // The room's info: its pages, and what is done from it. Its drawings stand in line with the
  // panel's title; the people's row says how many are banned 8 px before its chevron, which
  // ends 16 px from the list's edge (12 in the row, which stands 4 in).
  await row(a, `Kiln ${run}`).click();
  await expect(messages(a).getByText("the kiln is at 1200 degrees")).toBeVisible();
  const panel = await roomInfo(a);
  const edge = (await box(panel.getByRole("heading", { name: "Room info" }))).x;
  const people = panel.getByRole("button", { name: /^People/ });
  await expect(people.locator(".list-row-aside")).toHaveText("1 banned");
  // (Once everyone in it is known.)
  await expect(people.locator(".list-row-headline")).toHaveText("People (2)");
  const info = panel.locator(".room-info-rows .list-row");
  expect(await lined(info, edge, 56, ["Report room", "Leave room"], "the room's info")).toEqual([
    "People (2)",
    "Files",
    "Threads",
    "Settings",
    "All messages",
    "Mentions only",
    "Mute",
    "Favourite",
    "Export conversation",
    "Report room",
    "Leave room",
  ]);
  // How much is heard: under a header in line with the drawings, as in the room's menu, the
  // one that holds in the primary.
  const hearingHeader = panel.locator(".room-info-rows > .section-header");
  await expect(hearingHeader).toHaveText("Notifications");
  await expect(hearingHeader).toHaveCSS("font-size", "14px");
  near((await box(hearingHeader.locator(".section-header-title"))).x, edge, "the header over how much is heard");
  expect(await colour(panel.getByRole("radio", { checked: true }).locator(".list-row-radio"))).toBe(primary);
  expect(await colour(panel.getByRole("radio", { checked: false }).first().locator(".list-row-radio"))).not.toBe(primary);
  const [peopleBox, asideBox, chevronBox] = await Promise.all([box(people), box(people.locator(".list-row-aside")), box(people.locator(".list-row-chevron .icon"))]);
  near(right(asideBox), chevronBox.x - 8, "the end of what is known of the people");
  near(right(chevronBox), right(peopleBox) - 12, "the chevron's end");
  for (const page of ["Files", "Threads", "Settings"]) await expect(panel.getByRole("button", { name: new RegExp(`^${page}`) }).locator(".list-row-chevron .icon")).toBeVisible();
  await expect(panel.getByRole("button", { name: "Export conversation" }).locator(".list-row-chevron")).toHaveCount(0);
  // Kept among the favourites or not: a switch at the row's end, as Element X has it, which
  // the room's menu in the list follows.
  const favourite = panel.getByRole("switch", { name: "Favourite" });
  await expect(favourite).toHaveAttribute("aria-checked", "false");
  await favourite.click();
  await expect(favourite).toHaveAttribute("aria-checked", "true");
  const tags = async () => {
    const response = await fetch(`${LAB}/_matrix/client/v3/user/${encodeURIComponent(ada.userId)}/rooms/${encodeURIComponent(roomId)}/tags`, {
      headers: { authorization: `Bearer ${adaToken}` },
    });
    return Object.keys(((await response.json()) as { tags: Record<string, unknown> }).tags);
  };
  await expect.poll(tags).toContain("m.favourite");
  // And off again, as it was.
  await favourite.click();
  await expect(favourite).toHaveAttribute("aria-checked", "false");
  await expect.poll(tags).not.toContain("m.favourite");

  // Its files: a row of two lines with the thumbnail of 56 in line with the title, and the way
  // to the message under its words, in line with them.
  await panel.getByRole("button", { name: /^Files/ }).click();
  const files = a.getByRole("complementary", { name: "Files" });
  const file = files.getByRole("list", { name: "Files" }).getByRole("listitem");
  await expect(file).toHaveCount(1);
  await expect(file.locator("img")).toBeVisible();
  let seen = await measured(file.getByRole("button", { name: /^glaze\.png/ }));
  near(seen.height, 72, "a file");
  near(seen.size, 56, "its thumbnail");
  near(seen.at, edge, "its thumbnail, from the edge");
  near(seen.words, edge + 56 + 16, "its words");
  const showIt = file.getByRole("button", { name: "Show in conversation" });
  const wordsAt = await showIt.evaluate((el) => {
    const range = document.createRange();
    range.selectNodeContents(el);
    return range.getBoundingClientRect().x;
  });
  near(wordsAt, seen.words, "the way to its message, under its words");
  expect((await box(showIt)).y).toBeGreaterThanOrEqual((await box(file.locator(".list-row"))).y + seen.height - 1);

  // Its threads: a row of three lines with the picture of who began it.
  await files.getByRole("button", { name: "Back to the room info" }).click();
  await panel.getByRole("button", { name: /^Threads/ }).click();
  const threads = a.getByRole("complementary", { name: "Threads" });
  const thread = threads.getByRole("list", { name: "Threads" }).getByRole("button");
  await expect(thread).toHaveCount(1);
  await expect(thread.locator(".list-row-supporting")).toHaveText(["a glaze test on Friday", /^1 reply · .*I will bring the cones$/]);
  seen = await measured(thread);
  near(seen.height, 84, "a thread");
  near(seen.size, 40, "the picture of who began it");
  near(seen.at, edge, "the picture, from the edge");
  near(seen.words, edge + 40 + 16, "its words");

  // Someone looked at closely: what can be done about them, in line with the panel's words,
  // taking them out, banning them and reporting them red.
  await threads.getByRole("button", { name: "Back to the room info" }).click();
  await panel.getByRole("button", { name: /^People/ }).click();
  await a.getByRole("list", { name: "People" }).getByRole("button", { name: new RegExp(bo.userId) }).click();
  const about = a.getByRole("complementary", { name: `About ${bo.name}` });
  await expect(about.getByRole("button", { name: "Ban from room" })).toBeVisible();
  await expect(about.getByRole("button", { name: "Ignore", exact: true })).toBeVisible();
  // (Once all of them are there: what can be done about them as a member, slapping and taking
  // them out, comes with what is known of them in the room, which in WebKit can come after
  // what the room lets Ada do, banning.)
  await expect(about.locator(".person-rows .list-row .list-row-headline")).toHaveText(["Slap", "Remove from room", "Ban from room", "Ignore", "Report"]);
  expect(await lined(about.locator(".person-rows .list-row"), edge, 56, ["Remove from room", "Ban from room", "Report"], "someone looked at")).toEqual([
    "Slap",
    "Remove from room",
    "Ban from room",
    "Ignore",
    "Report",
  ]);
  await about.getByRole("button", { name: "Close" }).click();

  // The message's menu: rows of 48 at 16 and 56 from its edge, reporting and deleting red; the
  // same from "More" as from a right click.
  const menu = a.getByRole("menu", { name: "Message actions" });
  const words = messages(a).locator(".text", { hasText: "the kiln is at 1200 degrees" });
  await words.click({ button: "right", position: { x: 6, y: 6 } });
  await expect(menu).toBeVisible();
  const entries = await lined(menu.getByRole("menuitem"), (await box(menu)).x + 16, 48, ["Report", "Delete"], "the message's menu");
  expect(entries).toContain("Copy link to message");
  await a.keyboard.press("Escape");
  await expect(menu).toHaveCount(0);
  const line = messages(a).getByRole("listitem").filter({ has: a.locator(".text", { hasText: "the kiln is at 1200 degrees" }) });
  await words.hover();
  await line.getByRole("button", { name: "More", exact: true }).click();
  await expect(menu.getByRole("menuitem")).toHaveText(entries);
  await expect(line.getByRole("button", { name: "More", exact: true })).toHaveAttribute("aria-expanded", "true");
  // (Its right edge at the button's; under it, or moved up as far as it must be to be seen
  // whole, as at the foot of the conversation here.)
  const [moreBox, menuBox] = await Promise.all([box(line.getByRole("button", { name: "More", exact: true })), box(menu)]);
  near(right(menuBox), right(moreBox), "the menu's end, under More");
  const height = a.viewportSize()!.height;
  expect(menuBox.y + menuBox.height).toBeLessThanOrEqual(height);
  if (moreBox.y + moreBox.height + 4 + menuBox.height <= height - 8) expect(menuBox.y).toBeGreaterThan(moreBox.y + moreBox.height - 1);
  await a.keyboard.press("Escape");
  await expect(menu).toHaveCount(0);
  await expect(line.getByRole("button", { name: "More", exact: true })).toBeFocused();

  // Someone's menu: every word in line, the roles too, the one that holds ticked in the primary.
  const theirs = a.getByRole("menu", { name: `Actions for ${bo.name}` });
  await messages(a).getByRole("button", { name: `About ${bo.name}` }).first().click({ button: "right" });
  await expect(theirs.getByRole("menuitem", { name: "Report", exact: true })).toBeVisible();
  const theirEntries = theirs.locator('[role^="menuitem"]');
  expect(await lined(theirEntries, (await box(theirs)).x + 16, 48, ["Remove from room", "Ban from room", "Report"], "someone's menu")).toEqual([
    `About ${bo.name}`,
    "Mention",
    "Message",
    "Slap",
    "Member",
    "Moderator",
    "Admin",
    "Remove from room",
    "Ban from room",
    "Ignore",
    "Report",
  ]);
  const member = theirs.getByRole("menuitemradio", { name: "Member" });
  await expect(member).toHaveAttribute("aria-checked", "true");
  expect(await colour(member.locator(".icon"))).toBe(primary);
  await a.keyboard.press("Escape");

  // The menu of a room in the list: its head a row with the room's picture; how much is heard
  // a choice of three under its header, the one that holds in the primary; leaving red.
  await row(a, `Kiln ${run}`).hover();
  await a.getByRole("button", { name: `More about Kiln ${run}` }).click();
  const roomMenu = a.getByRole("menu", { name: `Kiln ${run}` });
  const chosen = roomMenu.getByRole("menuitemradio", { checked: true });
  await expect(chosen).toHaveCount(1);
  const menuEdge = (await box(roomMenu)).x + 16;
  const head = roomMenu.locator(".list-row").first();
  seen = await measured(head);
  near(seen.height, 56, "the menu's head");
  near(seen.size, 40, "the room's picture");
  near(seen.at, menuEdge, "the room's picture, from the edge");
  near(seen.words, menuEdge + 40 + 16, "the room's name");
  await expect(head.locator(".list-row-headline")).toHaveCSS("font-weight", "600");
  // (Read or not as the server has it by now: the room was opened.)
  expect((await lined(roomMenu.locator('[role^="menuitem"]'), menuEdge, 48, ["Leave room"], "the room's menu")).join(" | ")).toMatch(
    /^Add to favourites \| Mark as low priority \| Mark as (un)?read \| All messages \| Mentions only \| Mute \| Leave room$/,
  );
  const header = roomMenu.locator(".section-header");
  await expect(header).toHaveText("Notifications");
  await expect(header).toHaveCSS("font-size", "14px");
  near((await box(header.locator(".section-header-title"))).x, menuEdge, "the header over how much is heard");
  expect(await colour(chosen.locator(".list-row-radio"))).toBe(primary);
  expect(await colour(roomMenu.getByRole("menuitemradio", { checked: false }).first().locator(".list-row-radio"))).not.toBe(primary);
  await a.keyboard.press("Escape");

  // The "+": rows of 48 as well.
  await a.getByRole("button", { name: "New chat, room or space" }).click();
  const starting = a.getByRole("menu", { name: "New chat, room or space" });
  expect(await lined(starting.getByRole("menuitem"), (await box(starting)).x + 16, 48, [], "the + menu")).toEqual([
    "Chat with someone",
    "New room",
    "New space",
    "Join a room",
  ]);
  await a.keyboard.press("Escape");
});

// The design system's settings rows (ListRow.tsx, SectionHeader.tsx), as the Android app's
// SettingsLookTest has them: a setting is a row that is one switch, which a click anywhere on
// it (or Space and Enter) turns, at least 72 px high with what it means under it in full; a
// row that does something is 56 px, its drawing 16 px into its card and its words 16 after
// it, red where it cannot be undone; what is known is a row with its value under it, which
// can be selected; a group's header is in the primary colour, its words in line with the
// card's. The devices are rows with their box, their trust as a mark under the name and
// "Verify" at their end; the forms that choose have their boxes and choices as rows in line
// with the dialog's title or the field; a row out of reach is faded and does nothing.
test("settings are rows: a switch the whole row turns, what does something red where it cannot be undone, headers in the primary", async ({
  browser,
}) => {
  test.setTimeout(240_000);
  const run = runId();
  const kai = await register(`kai${run}`);
  const bo = await register(`bo${run}`);
  const kaiToken = await apiToken(kai);
  const boToken = await apiToken(bo);
  // Kai's room, not encrypted (so that it can be), Bo in it; a space to put rooms in.
  const kiln = await createPlainRoom(kaiToken, `Kiln ${run}`, [bo]);
  await joinRoom(boToken, kiln);
  await createSpace(kaiToken, `Pottery ${run}`, `pottery-${run}`, [], kai.userId.split(":").slice(1).join(":"));
  const a = await openPage(browser);
  // A browser that blocks notifications from the page, as headless Chromium does: WebKit and
  // Firefox would ask.
  await a.addInitScript(() => Object.defineProperty(Notification, "permission", { get: () => "denied" }));
  await signIn(a, kai);

  const box = async (target: Locator) => (await target.boundingBox())!;
  const right = (seen: { x: number; width: number }) => seen.x + seen.width;
  // (Within a pixel: sizes in rem land between pixels.)
  const near = (actual: number, expected: number, what: string) => expect(Math.abs(actual - expected), `${what}: ${actual}, not ${expected}`).toBeLessThan(1.01);
  const role = (name: string) =>
    a.evaluate((name) => {
      const probe = document.createElement("span");
      probe.style.color = `var(${name})`;
      document.body.append(probe);
      const colour = getComputedStyle(probe).color;
      probe.remove();
      return colour;
    }, name);
  const error = await role("--md-sys-color-error");
  const primary = await role("--md-sys-color-primary");
  const colour = (target: Locator) => target.evaluate((el) => getComputedStyle(el).color);
  /** A header in the primary colour, its words at `at`. */
  const header = async (scope: Locator, title: string | RegExp, at: number) => {
    const heading = scope.getByRole("heading", { name: title, exact: typeof title === "string" });
    await expect(heading).toHaveClass(/section-header/);
    const words = heading.locator(".section-header-title");
    expect(await colour(words), `${title}: its colour`).toBe(primary);
    near((await box(words)).x, at, `the header ${title}`);
  };
  /** A row that does something: `height` high, its drawing of 24 at `at` and its words 16 after it, red or not. */
  const action = async (row: Locator, at: number, red = false, height = 56) => {
    const name = await row.locator(".list-row-headline").innerText();
    const [whole, drawing, words] = await Promise.all([box(row), box(row.locator(":scope > .icon")), box(row.locator(".list-row-headline"))]);
    near(whole.height, height, `${name}: its height`);
    near(drawing.x, at, `${name}: its drawing`);
    near(drawing.width, 24, `${name}: its drawing's size`);
    near(words.x, at + 40, `${name}: its words`);
    const reds = [await colour(row.locator(".list-row-headline")), await colour(row.locator(":scope > .icon"))].map((c) => c === error);
    expect(reds, `${name}: ${red ? "in" : "not in"} the error colour`).toEqual([red, red]);
  };
  /** A box or a choice that the whole row ticks: at `at` (its room of 24), its words 16 after it, at least `height` high. */
  const choice = async (row: Locator, at: number, height: number) => {
    const name = await row.locator(".list-row-headline").innerText();
    expect(await row.evaluate((el) => el.tagName), `${name}: the whole row is the box's label`).toBe("LABEL");
    const [whole, lead, words] = await Promise.all([box(row), box(row.locator(".list-row-box")), box(row.locator(".list-row-headline"))]);
    expect(whole.height, `${name}: its height`).toBeGreaterThan(height - 1);
    near(lead.x, at, `${name}: its box`);
    near(lead.width, 24, `${name}: its box's room`);
    near(words.x, at + 40, `${name}: its words`);
  };

  // The settings: one card of rows. Each setting a row that is one switch, named by what it
  // is and described by what that means, said in full; its words where the card's begin.
  await a.getByTitle("Account", { exact: true }).click();
  const dialog = a.getByRole("dialog", { name: "Account" });
  await dialog.getByRole("tab", { name: "Settings" }).click();
  const settings = dialog.getByRole("tabpanel", { name: "Settings" });
  await expect(settings.getByRole("switch", { name: "Messages to everyone (@room)" })).toBeVisible();
  const inCard = (await box(settings)).x + 16;
  for (const name of ["Notifications", "Messages to everyone (@room)", "Invitations", "Read receipts", "Online status", "Link previews in encrypted rooms", "Maps in encrypted rooms", "Pictures in invitations", "Send pictures smaller", "Effects", "Developer mode"]) {
    const setting = settings.getByRole("switch", { name, exact: true });
    await expect(setting, name).toHaveClass(/list-row/);
    await expect(setting, name).toHaveAttribute("aria-checked", /^(true|false)$/);
    // (Nothing in it is a control of its own: the switch at its end is drawn.)
    await expect(setting.locator("input, button, [role]"), name).toHaveCount(0);
    await expect(setting.locator(".list-row-switch"), name).toHaveAttribute("aria-hidden", "true");
    const meaning = setting.locator(".list-row-supporting");
    await expect(setting, name).toHaveAccessibleDescription((await meaning.innerText()).replace(/\s+/g, " "));
    await expect(meaning, `${name}: what it means, in full`).toHaveCSS("white-space", "normal");
    expect((await box(setting)).height, `${name}: its height`).toBeGreaterThan(72 - 1);
    near((await box(setting.locator(".list-row-headline"))).x, inCard, `${name}: its words`);
    near(right(await box(setting.locator(".list-row-switch"))), right(await box(settings)) - 16, `${name}: its switch's end`);
  }
  // A click on its words turns it, and so do Space and Enter, with the keyboard's ring on the row.
  const effects = settings.getByRole("switch", { name: "Effects", exact: true });
  const was = await effects.getAttribute("aria-checked");
  const other = was === "true" ? "false" : "true";
  await effects.locator(".list-row-supporting").click();
  await expect(effects).toHaveAttribute("aria-checked", other);
  await effects.focus();
  await a.keyboard.press("Space");
  await expect(effects).toHaveAttribute("aria-checked", was!);
  await a.keyboard.press("Enter");
  await expect(effects).toHaveAttribute("aria-checked", other);
  await expect(effects).toHaveCSS("outline-style", "solid");
  await effects.click();
  await expect(effects).toHaveAttribute("aria-checked", was!);
  // Out of reach (the browser blocks notifications from the page): faded, and not turned.
  const notifications = settings.getByRole("switch", { name: "Notifications", exact: true });
  await expect(notifications).toBeDisabled();
  await expect(notifications).toHaveCSS("opacity", "0.38");
  // What is known (push) is a row too, and the headers over the choices are the primary's, in line.
  near((await box(settings.getByRole("group", { name: "Push" }).locator(".list-row-headline"))).x, inCard, "push");
  for (const title of ["Conversations of two", "Groups", "Keywords", "Show pictures and videos", "Language", "Appearance", "Text size", "Typeface of the interface"]) {
    await header(settings, title, inCard);
  }
  await action(settings.getByRole("button", { name: "Keyboard shortcuts" }), inCard);

  // Who one is: each part's header in line with its card's words; the facts rows of what each
  // is and its value, which can be selected; adding an account, changing the password and
  // deleting the account rows that do something, the last red.
  await dialog.getByRole("tab", { name: "Profile" }).click();
  const profile = dialog.getByRole("tabpanel", { name: "Profile" });
  await expect(profile.getByRole("button", { name: "Delete account" })).toBeVisible();
  const cardEdge = (await box(profile.locator("section.group").first())).x + 16;
  // (Each card on surface-container, as Android's.)
  const card = await profile.locator("section.group").first().evaluate((el) => getComputedStyle(el).backgroundColor);
  expect(card, "a card's ground").toBe(await a.evaluate(() => {
    const probe = document.createElement("span");
    probe.style.backgroundColor = "var(--md-sys-color-surface-container)";
    document.body.append(probe);
    const ground = getComputedStyle(probe).backgroundColor;
    probe.remove();
    return ground;
  }));
  for (const title of ["Accounts", "About", "Account"]) await header(profile, title, cardEdge);
  await action(profile.getByRole("button", { name: "Add account" }), cardEdge);
  await action(profile.getByRole("button", { name: "Change password" }), cardEdge);
  await action(profile.getByRole("button", { name: "Delete account" }), cardEdge, true);
  const about = profile.locator("section.about");
  const facts = about.locator(".list-row");
  await expect(facts.locator(".list-row-headline")).toHaveText(["Account", "This device", "Version"]);
  for (const fact of await facts.all()) {
    expect((await box(fact)).height).toBeGreaterThan(72 - 1);
    near((await box(fact.locator(".list-row-headline"))).x, cardEdge, "a fact's words");
  }
  await expect(facts.first()).not.toHaveAttribute("role");
  const selected = await facts.first().locator(".list-row-supporting").evaluate((el) => {
    const range = document.createRange();
    range.selectNodeContents(el);
    const selection = getSelection()!;
    selection.removeAllRanges();
    selection.addRange(range);
    const text = selection.toString();
    selection.removeAllRanges();
    return text;
  });
  expect(selected).toBe(kai.userId);
  const thisDevice = (await facts.nth(1).locator(".list-row-supporting").innerText()).trim();

  // Deleting the account asks once more: forgetting what was sent is a box the whole row ticks,
  // in line with the dialog's title.
  await profile.getByRole("button", { name: "Delete account" }).click();
  const deleting = a.getByRole("alertdialog", { name: "Delete your account?" });
  const forget = deleting.locator(".list-row");
  await choice(forget, (await box(deleting.getByRole("heading", { name: "Delete your account?" }))).x, 48);
  await forget.locator(".list-row-headline").click();
  await expect(deleting.getByRole("checkbox", { name: "Also ask the server to forget what you sent" })).toBeChecked();
  await deleting.getByRole("button", { name: "Cancel" }).click();

  // Security: verified once recovery is set up, a new key offered as a row with its key.
  await dialog.getByRole("button", { name: "Close" }).click();
  await a.getByRole("button", { name: "Set up recovery" }).click();
  await a.getByRole("button", { name: "Create recovery key" }).click();
  const key = (await a.getByLabel("Recovery key").innerText()).trim();
  await a.getByRole("button", { name: "I have saved it" }).click();
  await a.getByTitle("Account", { exact: true }).click();
  await dialog.getByRole("tab", { name: "Security" }).click();
  const security = dialog.getByRole("tabpanel", { name: "Security" });
  await action(security.getByRole("button", { name: "Create a new recovery key" }), (await box(security)).x + 16);

  // A second sign-in, not verified: the other ways to verify it are rows, starting over red.
  const b = await openPage(browser);
  await signIn(b, kai);
  await b.getByRole("button", { name: "Verify", exact: true }).click();
  const bSecurity = b.getByRole("tabpanel", { name: "Security" });
  const bEdge = (await box(bSecurity)).x + 16;
  await action(bSecurity.getByRole("button", { name: "Verify with another device" }), bEdge);
  await action(bSecurity.getByRole("button", { name: "Start over with a new identity" }), bEdge, true);

  // The devices, as the first sees them: this one; the second not verified (and the sign-in the
  // test's own calls made), a row with its box, its trust a mark under its name in the error
  // colour, and "Verify" at its end, a button of its own; a click on the row's words ticks its
  // box. "Select all" is a row over them.
  await dialog.getByRole("tab", { name: "Devices" }).click();
  const devices = dialog.getByRole("tabpanel", { name: "Devices" });
  const others = devices.getByRole("list", { name: "Devices not verified" });
  await expect(others.getByRole("listitem")).toHaveCount(2, { timeout: 30_000 });
  const devicesEdge = (await box(devices.locator("section.group").nth(1))).x + 16;
  await header(devices, "This device", devicesEdge);
  await header(devices, "Not verified (2)", devicesEdge);
  const here = devices.getByRole("list", { name: "This device" }).locator(".list-row");
  await expect(here.locator(".list-row-supporting")).toContainText(thisDevice);
  near((await box(here.locator(".list-row-headline"))).x, devicesEdge, "this device's words");
  await expect(here.locator(".list-row-mark.good")).toHaveText("Verified");
  const second = others.locator(".list-row").filter({ hasText: "smaltino web" });
  await choice(second.locator(".list-row-hit"), devicesEdge, 0);
  expect((await box(second)).height, "a device: its three lines").toBeGreaterThan(84 - 1);
  const mark = second.locator(".list-row-mark");
  await expect(mark).toHaveText("Not verified");
  expect(await colour(mark)).toBe(error);
  near((await box(mark.locator(".icon"))).width, 16, "the mark's drawing");
  const verify = second.getByRole("button", { name: "Verify: smaltino web" });
  near(right(await box(verify)), right(await box(second)) - 12, "Verify, at the row's end");
  await second.locator(".list-row-headline").click();
  await expect(others.getByRole("checkbox", { name: "Select: smaltino web" })).toBeChecked();
  await expect(devices.getByText("1 device selected")).toBeVisible();
  await second.locator(".list-row-headline").click();
  await expect(devices.getByRole("group", { name: "Sign out" })).toHaveCount(0);
  const all = devices.locator(".list-row.select-all");
  await choice(all, devicesEdge, 56);
  near((await box(all)).height, 56, "Select all: its height");
  // Verified with the key, it is counted among the verified, its mark not in the error colour.
  await bSecurity.getByLabel("Recovery key").fill(key);
  await bSecurity.getByRole("button", { name: "Verify this device" }).click();
  const vouched = devices.getByRole("list", { name: "Verified devices" }).locator(".list-row");
  await expect(vouched).toHaveCount(1, { timeout: 30_000 });
  await header(devices, "Verified (1)", devicesEdge);
  await expect(vouched.locator(".list-row-mark.good")).toHaveText("Verified");
  expect(await colour(vouched.locator(".list-row-mark"))).not.toBe(error);
  await dialog.getByRole("button", { name: "Close" }).click();

  // The room's settings: being listed a box the whole row ticks, switching encryption on a row
  // with its drawing, both in line with the address's field; "Who may…" a header there too.
  await row(a, `Kiln ${run}`).click();
  const roomSettings = await roomInfo(a, "Settings");
  const field = (await box(roomSettings.getByLabel("Room address"))).x;
  const listed = roomSettings.locator(".list-row").filter({ hasText: "Listed in the server's room directory" });
  await choice(listed, field, 56);
  await action(roomSettings.getByRole("button", { name: "Switch encryption on…" }), field);
  await header(roomSettings, "Who may…", field);
  // To Bo, who may not change it, being listed is out of reach: faded, and not ticked by a click.
  const c = await openPage(browser);
  await signIn(c, bo);
  await row(c, `Kiln ${run}`).click();
  const hisSettings = await roomInfo(c, "Settings");
  const notHis = hisSettings.locator(".list-row").filter({ hasText: "Listed in the server's room directory" });
  await expect(notHis).toHaveCSS("opacity", "0.38");
  await expect(notHis.getByRole("checkbox")).toBeDisabled();
  await notHis.locator(".list-row-headline").click({ force: true });
  await expect(notHis.getByRole("checkbox")).not.toBeChecked();
  await roomSettings.getByRole("button", { name: "Back to the room info" }).click();

  // Exporting: its choices rows of 48 in line with the title, under their headers.
  await a.getByRole("complementary", { name: "Room info" }).getByRole("button", { name: "Export conversation" }).click();
  const exporting = a.getByRole("dialog", { name: "Export conversation" });
  const exportTitle = (await box(exporting.getByRole("heading", { name: "Export conversation" }))).x;
  for (const name of ["Text, to read", "JSON, for programs", "All of it", "Only a period"]) {
    const option = exporting.locator(".list-row").filter({ hasText: name });
    await choice(option, exportTitle, 48);
    near((await box(option)).height, 48, `${name}: its height`);
  }
  for (const title of ["Form", "Period"]) await header(exporting, title, exportTitle);
  await exporting.locator(".list-row").filter({ hasText: "JSON, for programs" }).locator(".list-row-headline").click();
  await expect(exporting.getByLabel("JSON, for programs")).toBeChecked();
  await exporting.getByRole("button", { name: "Cancel" }).click();
  await a.locator("aside.side").getByRole("button", { name: "Close" }).first().click();

  // A poll: its two boxes, in line with the question's field.
  await a.getByRole("button", { name: "Attach" }).click();
  await a.getByRole("dialog", { name: "Attach" }).getByRole("button", { name: "Poll" }).click();
  const poll = a.getByRole("dialog", { name: "Poll" });
  const question = (await box(poll.getByLabel("Question"))).x;
  for (const name of ["Several answers may be chosen", "Results only when the poll has ended"]) {
    await choice(poll.locator(".list-row").filter({ hasText: name }), question, 48);
  }
  await poll.locator(".list-row").filter({ hasText: "Several answers may be chosen" }).locator(".list-row-headline").click();
  await expect(poll.getByRole("checkbox", { name: "Several answers may be chosen" })).toBeChecked();
  await poll.getByRole("button", { name: "Cancel" }).click();

  // An emoji of one's own: for whom, and as what, under their headers.
  await a.getByRole("button", { name: "Emoji", exact: true }).click();
  const picker = a.getByRole("dialog", { name: "Emoji, GIFs and stickers" });
  await picker.getByRole("tab", { name: "Emoji" }).click();
  await picker.getByRole("button", { name: "Add emoji", exact: true }).click();
  const adding = a.getByRole("dialog", { name: "Add emoji" });
  await expect(adding.getByRole("radio", { name: "Everyone in this room" })).toBeEnabled();
  const addTitle = (await box(adding.getByRole("heading", { name: "Add emoji" }))).x;
  for (const name of ["Me, in every room", "Everyone in this room", "An emoji", "An emoji and a sticker"]) {
    await choice(adding.locator(".list-row").filter({ hasText: new RegExp(`^${name}$`) }), addTitle, 48);
  }
  for (const title of ["For whom", "As"]) await header(adding, title, addTitle);
  await adding.getByRole("button", { name: "Cancel" }).click();
  if (await picker.isVisible()) await a.keyboard.press("Escape");

  // A new room: encrypted a box the whole row ticks, with what that means under it, in line
  // with the name's field; "In space" a select there, as wide as the name's field.
  await startNew(a, "New room");
  const making = a.getByRole("dialog", { name: "New room" });
  await expect(making.getByLabel("In space")).toBeVisible();
  const nameBox = await box(making.getByLabel("Room name"));
  const nameField = nameBox.x;
  await choice(making.locator(".list-row").filter({ hasText: "End-to-end encrypted" }), nameField, 72);
  const spaceBox = await box(making.getByLabel("In space"));
  expect(spaceBox.x).toBeCloseTo(nameField, 0);
  expect(spaceBox.width).toBeCloseTo(nameBox.width, 0);
});

// The design system's buttons and dialogs (Button.tsx, Dialog.tsx), as Android's look tests
// have them: one kind of button for each kind of action. A dialog's answers are text buttons,
// 40 high (Material's), on one line at its end, the way out first and the answer last; what
// takes something away is in the error colour, in words, and no button anywhere is filled red;
// an invitation is answered "Decline" and then "Accept", the main answer filled and last; and
// what was a character (⋯, ▾, ▶) is a drawing.
test("buttons and dialogs: answers last at the end, red ones in words, drawings for marks", async ({ browser }) => {
  const run = runId();
  const ada = await register(`ada${run}`);
  const bo = await register(`bo${run}`);
  const adaToken = await apiToken(ada);
  const boToken = await apiToken(bo);
  // Kiln: Ada's, not encrypted, Bo in it, who sends a voice message and says something.
  const kiln = await createPlainRoom(adaToken, `Kiln ${run}`, [bo]);
  await joinRoom(boToken, kiln);
  const uploaded = await fetch(`${LAB}/_matrix/media/v3/upload?filename=tone.ogg`, {
    method: "POST",
    headers: { authorization: `Bearer ${boToken}`, "content-type": "audio/ogg" },
    body: readFileSync(resolve("../tests/fixtures/tone.ogg")),
  });
  const { content_uri } = (await uploaded.json()) as { content_uri: string };
  await sendRaw(boToken, kiln, {
    msgtype: "m.audio",
    body: "Voice message.ogg",
    url: content_uri,
    info: { mimetype: "audio/ogg", duration: 2000 },
    "org.matrix.msc1767.audio": { duration: 2000, waveform: [200, 600, 1000, 600, 200] },
    "org.matrix.msc3245.voice": {},
  });
  await sendRaw(boToken, kiln, { msgtype: "m.text", body: "the kiln is at 1200 degrees" });
  // An invitation from Bo; a room of his Ada is in, and leaves once she is signed in.
  await createPlainRoom(boToken, `Glaze ${run}`, [ada]);
  const studio = await createPlainRoom(boToken, `Studio ${run}`, [ada]);
  await joinRoom(adaToken, studio);
  // (Ada's sign-in for the server's API above is her other device, the one chosen among her
  // devices to be signed out.)
  const a = await openPage(browser);
  await signIn(a, ada);

  const box = async (target: Locator) => (await target.boundingBox())!;
  const right = (seen: { x: number; width: number }) => seen.x + seen.width;
  // (Within a pixel: sizes in rem land between pixels.)
  const near = (actual: number, expected: number, what: string) => expect(Math.abs(actual - expected), `${what}: ${actual}, not ${expected}`).toBeLessThan(1.01);
  // The colours of the theme's roles, as the browser computes them.
  const role = (name: string) =>
    a.evaluate((name) => {
      const probe = document.createElement("span");
      probe.style.color = `var(${name})`;
      document.body.append(probe);
      const colour = getComputedStyle(probe).color;
      probe.remove();
      return colour;
    }, name);
  const error = await role("--md-sys-color-error");
  const primary = await role("--md-sys-color-primary");
  const clear = "rgba(0, 0, 0, 0)";
  const look = (target: Locator) =>
    target.evaluate((el) => {
      const style = getComputedStyle(el);
      return { colour: style.color, ground: style.backgroundColor, filled: el.classList.contains("filled") };
    });
  /** No button on the page, open or behind a dialog, is filled in the error colour. */
  const noneFilledRed = async (what: string) => {
    const red = await a.evaluate((error) => [...document.querySelectorAll("button")].filter((b) => getComputedStyle(b).backgroundColor === error).map((b) => b.outerHTML.slice(0, 80)), error);
    expect(red, `${what}: buttons filled in the error colour`).toEqual([]);
  };
  /**
   * A dialog's answers, as named and in that order: text buttons (no ground), 40 high, on one
   * line, the last at the dialog's end (its padding, 24, from its edge); those in `red` in the
   * error colour, the others in the primary.
   */
  const answered = async (dialog: Locator, names: string[], red: string[], what: string) => {
    const answers = dialog.locator(".dialog-actions > button");
    await expect(answers).toHaveText(names);
    let before = -Infinity;
    let line: number | undefined;
    for (const [index, name] of names.entries()) {
      const answer = answers.nth(index);
      const [seen, at] = await Promise.all([look(answer), box(answer)]);
      near(at.height, 40, `${what}: "${name}"'s height`);
      expect(seen.ground, `${what}: "${name}" has no ground of its own`).toBe(clear);
      expect(seen.colour, `${what}: "${name}" ${red.includes(name) ? "in the error colour" : "in the primary"}`).toBe(red.includes(name) ? error : primary);
      expect(at.x, `${what}: "${name}" after the answer before it`).toBeGreaterThan(before);
      line ??= at.y;
      near(at.y, line, `${what}: "${name}" on the answers' line`);
      before = at.x;
    }
    near(right(await box(answers.last())), right(await box(dialog)) - 24, `${what}: the last answer at the dialog's end`);
    await noneFilledRed(what);
  };

  // An invitation: "Decline", then "Accept", filled, on one line; declining and ignoring its
  // sender in red words under them.
  await expandSection(a, "Invites");
  await row(a, `Glaze ${run}`).click();
  const decline = a.getByRole("button", { name: "Decline", exact: true });
  const accept = a.getByRole("button", { name: "Accept", exact: true });
  await expect(accept).toBeVisible();
  await expect(a.getByRole("button", { name: "Join", exact: true })).toHaveCount(0);
  const [declineBox, acceptBox] = [await box(decline), await box(accept)];
  near(declineBox.y, acceptBox.y, "Decline and Accept on one line");
  expect(acceptBox.x, "Accept after Decline").toBeGreaterThan(declineBox.x);
  near(declineBox.height, 40, "Decline's height");
  near(acceptBox.height, 40, "Accept's height");
  expect((await look(accept)).filled, "Accept filled").toBe(true);
  expect((await look(decline)).ground, "Decline: a text button").toBe(clear);
  const ignoring = a.getByRole("button", { name: "Decline and ignore" });
  expect(await look(ignoring)).toEqual({ colour: error, ground: clear, filled: false });
  expect((await box(ignoring)).y, "Decline and ignore under the answers").toBeGreaterThanOrEqual(acceptBox.y + acceptBox.height - 1);
  await noneFilledRed("an invitation");

  // Someone, from the room's people: banning them and taking them out asked in a dialog,
  // Cancel and then the red answer.
  await row(a, `Kiln ${run}`).click();
  await expect(messages(a).getByText("the kiln is at 1200 degrees")).toBeVisible();
  await (await roomInfo(a, "People")).getByRole("listitem").filter({ hasText: bo.userId }).click();
  const about = a.getByRole("complementary", { name: `About ${bo.name}` });
  await about.getByRole("button", { name: "Ban from room" }).click();
  const banning = a.getByRole("alertdialog", { name: `Ban from room: ${bo.name}?` });
  await expect(banning.getByLabel("Reason (optional)")).toBeFocused();
  await answered(banning, ["Cancel", "Ban"], ["Ban"], "the ban's question");
  await banning.getByRole("button", { name: "Cancel" }).click();
  await expect(banning).toHaveCount(0);
  await about.getByRole("button", { name: "Remove from room" }).click();
  const removing = a.getByRole("alertdialog", { name: `Remove from room: ${bo.name}?` });
  await answered(removing, ["Cancel", "Remove"], ["Remove"], "the removal's question");
  await removing.getByRole("button", { name: "Cancel" }).click();
  await expect(removing).toHaveCount(0);
  await about.getByRole("button", { name: "Close" }).click();

  // Switching encryption on: asked in a dialog too, a plain answer (it takes nothing away).
  const settings = await roomInfo(a, "Settings");
  await settings.getByRole("button", { name: "Switch encryption on…" }).click();
  const encrypting = a.getByRole("alertdialog", { name: "Switch encryption on?" });
  await expect(encrypting).toContainText("It cannot be switched off again");
  await answered(encrypting, ["Cancel", "Switch on"], [], "switching encryption on");
  await encrypting.getByRole("button", { name: "Cancel" }).click();
  await expect(encrypting).toHaveCount(0);
  await a.locator("aside.side").getByRole("button", { name: "Close" }).first().click();

  // What were characters are drawings: playing a voice message (a filled round button of 40),
  // the way to all the reactions, a room's menu in the list, a search filter's mark.
  const play = messages(a).getByRole("group", { name: /^Voice message/ }).getByRole("button", { name: "Play voice message" });
  await expect(play.locator("svg.icon")).toHaveCount(1);
  await expect(play).toHaveText("");
  const playBox = await box(play);
  near(playBox.width, 40, "the voice message's play: its width");
  near(playBox.height, 40, "the voice message's play: its height");
  expect((await look(play)).ground, "the voice message's play: filled").toBe(primary);
  const said = messages(a).locator("li.message").filter({ hasText: "the kiln is at 1200 degrees" });
  await said.locator(".text").first().hover();
  await said.getByRole("button", { name: "React", exact: true }).click();
  const more = said.getByRole("group", { name: "Pick a reaction" }).getByRole("button", { name: "More reactions" });
  await expect(more.locator("svg.icon")).toHaveCount(1);
  await expect(more).toHaveText("");
  await said.getByRole("button", { name: "React", exact: true }).click();
  await row(a, `Kiln ${run}`).hover();
  const dots = a.getByRole("button", { name: `More about Kiln ${run}` });
  await expect(dots.locator("svg.icon")).toHaveCount(1);
  await expect(dots).toHaveText("");
  // The list's search, over it: an icon button as the others are, 40 round with no padding of
  // its own and its drawing in the middle. (A rule for the text buttons that once stood beside
  // it gave it one, until step 10 of the design system.)
  const searching = a.locator(".sidebar > header").getByRole("button", { name: "Search", exact: true });
  const [searchBox, searchDrawing] = [await box(searching), await box(searching.locator("svg.icon"))];
  near(searchBox.width, 40, "the list's search: its width");
  near(searchBox.height, 40, "the list's search: its height");
  expect(await searching.evaluate((el) => getComputedStyle(el).padding), "the list's search: no padding").toBe("0px");
  near(searchDrawing.x + searchDrawing.width / 2, searchBox.x + searchBox.width / 2, "the list's search: its drawing across the middle");
  near(searchDrawing.y + searchDrawing.height / 2, searchBox.y + searchBox.height / 2, "the list's search: its drawing down the middle");
  await a.locator(".room > header").getByRole("button", { name: "Search" }).click();
  await a.keyboard.type("kiln");
  const chips = a.getByRole("group", { name: "Filters" }).getByRole("button");
  await expect(chips.first()).toBeVisible();
  for (const chip of await chips.all()) {
    await expect(chip.locator("svg.icon")).toHaveCount(1);
    expect(await chip.evaluate((el) => getComputedStyle(el, "::after").content), "no mark written after a chip").toMatch(/^(none|normal)$/);
    expect(await chip.textContent()).not.toContain("▾");
  }
  await a.locator("aside.side").getByRole("button", { name: "Close" }).first().click();

  // The rooms left: forgetting one in red words, joining it again filled, last.
  await expect(row(a, `Studio ${run}`)).toBeVisible();
  const left = await fetch(`${LAB}/_matrix/client/v3/rooms/${encodeURIComponent(studio)}/leave`, {
    method: "POST",
    headers: { authorization: `Bearer ${adaToken}`, "content-type": "application/json" },
    body: "{}",
  });
  expect(left.ok).toBe(true);
  await a.getByRole("button", { name: "Rooms you left (1)" }).click();
  const leftList = a.getByRole("dialog", { name: "Rooms you left" });
  const forget = leftList.getByRole("button", { name: `Forget: Studio ${run}` });
  const again = leftList.getByRole("button", { name: `Join again: Studio ${run}` });
  expect(await look(forget)).toEqual({ colour: error, ground: clear, filled: false });
  expect((await look(again)).filled, "Join again filled").toBe(true);
  expect((await box(again)).x, "Join again after Forget").toBeGreaterThan((await box(forget)).x);
  near((await box(forget)).height, 40, "Forget's height");
  await noneFilledRed("the rooms left");
  await leftList.getByRole("button", { name: "Close" }).click();

  // The account: one's name and status asked in dialogs with text answers; the devices chosen
  // to be signed out, the way to in red words, asked in a dialog with the password.
  await a.getByTitle("Account", { exact: true }).click();
  const account = a.getByRole("dialog", { name: "Account" });
  await account.getByRole("tab", { name: "Profile" }).click();
  await account.getByRole("button", { name: "Change name" }).click();
  const naming = a.getByRole("dialog", { name: "Your name" });
  await answered(naming, ["Cancel", "Save"], [], "one's name");
  await naming.getByRole("button", { name: "Cancel" }).click();
  await account.getByRole("button", { name: "Set a status" }).click();
  const status = a.getByRole("dialog", { name: "Your status" });
  await status.getByLabel("Status").fill("Glazing");
  await answered(status, ["Cancel", "Save"], [], "one's status");
  await status.getByRole("button", { name: "Cancel" }).click();
  await account.getByRole("tab", { name: "Devices" }).click();
  const devices = account.getByRole("tabpanel", { name: "Devices" });
  await expect(devices.getByRole("list", { name: "Devices not verified" }).getByRole("listitem")).toHaveCount(1, { timeout: 30_000 });
  await devices.getByRole("checkbox", { name: "Select all" }).check();
  const signOut = devices.getByRole("group", { name: "Sign out" }).getByRole("button", { name: "Sign out 1 device" });
  expect(await look(signOut)).toEqual({ colour: error, ground: clear, filled: false });
  near((await box(signOut)).height, 40, "Sign out 1 device: its height");
  await noneFilledRed("the devices chosen");
  await signOut.click();
  const signing = a.getByRole("alertdialog", { name: "Sign out 1 device" });
  await expect(signing.getByRole("button", { name: "Sign out", exact: true })).toBeDisabled();
  await signing.getByLabel("Your password, to sign this device out").fill(ada.password);
  await answered(signing, ["Cancel", "Sign out"], ["Sign out"], "signing a device out");
  await signing.getByRole("button", { name: "Cancel" }).click();
  await expect(signing).toHaveCount(0);
  await expect(devices.getByText("1 device selected")).toBeVisible();
});

// The design system's banners (step 7): one band across the list or the conversation, in one
// of three tones by Material's roles, in light, dark and black: info on surface-container-high,
// warning on primary-container, error on error-container, each with its own ink and actions;
// in the box's place, on the conversation's own surfaces, with its main action filled. Words
// and actions share one line of 56 where they fit, else the actions go under the words, at
// the end; "Not now" first and the main action last; a drawing of 24, 16 from the words; one
// polite status to a screen reader, its actions in it; each in an Unfold; every action 48 px to
// a finger.
test("banners are one band in three tones", async ({ browser }) => {
  test.setTimeout(180_000);
  const run = runId();
  const una = await register(`una${run}`);
  const vic = await register(`vic${run}`);
  const unaToken = await apiToken(una);
  const vicToken = await apiToken(vic);
  // Glazes: Vic's, encrypted, Una in it, the conversation of the two (where a verification
  // between them is asked); and Una's course, which Vic asks to join.
  const glazes = await createEncryptedRoom(vicToken, `Glazes ${run}`, [una]);
  await joinRoom(unaToken, glazes);
  await setAccountData(unaToken, una.userId, "m.direct", { [vic.userId]: [glazes] });
  await setAccountData(vicToken, vic.userId, "m.direct", { [una.userId]: [glazes] });
  // (A room of Vic's own besides: messages are only chosen where there is a room to send them on to.)
  await createPlainRoom(vicToken, `Notes ${run}`);
  const course = await createAskingRoom(unaToken, `Course ${run}`, `course${run}`);
  const knocked = await fetch(`${LAB}/_matrix/client/v3/knock/${encodeURIComponent(course)}`, {
    method: "POST",
    headers: { authorization: `Bearer ${vicToken}`, "content-type": "application/json" },
    body: JSON.stringify({ reason: "to learn" }),
  });
  expect(knocked.ok).toBe(true);
  // Una on a device's touch screen; Vic at a desk.
  const u = await openPage(browser, undefined, { hasTouch: true, isMobile: true, viewport: { width: 390, height: 800 } });
  expect(await u.evaluate(() => matchMedia("(pointer: coarse)").matches)).toBe(true);
  // (A browser that has not been asked about notifications yet: the offer is there.)
  await recordNotifications(u);
  await signIn(u, una);
  const v = await openPage(browser);
  await signIn(v, vic);

  const box = async (target: Locator) => (await target.boundingBox())!;
  const right = (seen: { x: number; width: number }) => seen.x + seen.width;
  const bottom = (seen: { y: number; height: number }) => seen.y + seen.height;
  // (Within a pixel: sizes in rem land between pixels.)
  const near = (actual: number, expected: number, what: string) => expect(Math.abs(actual - expected), `${what}: ${actual}, not ${expected}`).toBeLessThan(1.01);
  const rgb = (hex: string) => `rgb(${[1, 3, 5].map((at) => Number.parseInt(hex.slice(at, at + 2), 16)).join(", ")})`;
  const clear = "rgba(0, 0, 0, 0)";
  type Theme = "light" | "dark" | "black";
  // Each tone's ground, words and actions (theme.css; black keeps the dark tones, on its own
  // raised surface).
  const TONES: Record<"info" | "warning" | "error", Record<Theme, [ground: string, ink: string, action: string]>> = {
    info: { light: ["#e8e8e8", "#1b1b1b", "#7e570f"], dark: ["#2a2a2a", "#e2e2e2", "#f3bd6e"], black: ["#1a1a1a", "#e2e2e2", "#f3bd6e"] },
    warning: { light: ["#ffddb1", "#614000", "#614000"], dark: ["#614000", "#ffddb1", "#ffddb1"], black: ["#614000", "#ffddb1", "#ffddb1"] },
    error: { light: ["#ffdad6", "#93000a", "#93000a"], dark: ["#93000a", "#ffdad6", "#ffdad6"], black: ["#93000a", "#ffdad6", "#ffdad6"] },
  };
  /** Light, dark or black, as the settings put them on the page (appearance.ts). */
  const theme = (page: Page, which: Theme) =>
    page.evaluate((which) => {
      const root = document.documentElement;
      root.dataset.theme = which === "black" ? "dark" : which;
      if (which === "black") root.dataset.black = "";
      else delete root.dataset.black;
    }, which);
  /** A banner's tone, in each theme: its ground, its words' colour and its text buttons'. */
  const toned = async (page: Page, banner: Locator, tone: keyof typeof TONES, what: string) => {
    await expect(banner).toHaveClass(new RegExp(`\\b${tone}\\b`));
    for (const which of ["light", "dark", "black"] as const) {
      await theme(page, which);
      const seen = await banner.evaluate((el) => ({
        ground: getComputedStyle(el).backgroundColor,
        ink: getComputedStyle(el.querySelector(".banner-text")!).color,
        actions: [...el.querySelectorAll("button.link")].map((b) => getComputedStyle(b).color),
      }));
      const [ground, ink, action] = TONES[tone][which];
      expect(seen.ground, `${what} (${which}): its ground`).toBe(rgb(ground));
      expect(seen.ink, `${what} (${which}): its words`).toBe(rgb(ink));
      for (const colour of seen.actions) expect(colour, `${what} (${which}): its actions`).toBe(rgb(action));
    }
    await theme(page, "light");
  };
  /** One polite status to a screen reader, full width with no corners, in an Unfold. */
  const band = async (banner: Locator, what: string) => {
    await expect(banner, what).toHaveAttribute("role", "status");
    expect(await banner.getAttribute("aria-live"), `${what}: polite`).toBeNull();
    await expect(banner.locator("xpath=../.."), `${what}: in an Unfold`).toHaveClass(/\bunfold\b/);
    expect(await banner.evaluate((el) => getComputedStyle(el).borderRadius), `${what}: no corners`).toBe("0px");
    const [seen, around] = [await box(banner), await box(banner.locator("xpath=../.."))];
    near(seen.width, around.width, `${what}: full width`);
  };
  /** Its actions: as named and in that order, text buttons 40 high, the last 8 from its end. */
  const acting = async (banner: Locator, names: string[], what: string) => {
    const actions = banner.locator(".banner-actions > button");
    await expect(actions).toHaveText(names);
    for (const [index, name] of names.entries()) near((await box(actions.nth(index))).height, 40, `${what}: "${name}"'s height`);
    near(right(await box(actions.last())), right(await box(banner)) - 8, `${what}: the last action at its end`);
    return actions;
  };
  /** Where a touch lands, at the corners and the sides of a 46 px square around the middle. */
  const missed = (target: Locator) =>
    target.evaluate((e) => {
      const seen = e.getBoundingClientRect();
      const [x, y] = [seen.left + seen.width / 2, seen.top + seen.height / 2];
      const off: string[] = [];
      for (const dx of [-1, 0, 1])
        for (const dy of [-1, 0, 1]) {
          const at = document.elementFromPoint(x + dx * 23, y + dy * 23);
          if (!at || !(at === e || e.contains(at))) off.push(`${dx},${dy}: ${at?.outerHTML.slice(0, 60)}`);
        }
      return off;
    });

  // Over the list: the notifications offer (something to know) and the advice to set up
  // recovery (something to act on), each its words over its actions on a device's width.
  const offer = u.locator(".banner.notify-offer");
  const advice = u.locator(".banner.security-advice");
  await expect(offer).toBeVisible();
  await expect(advice).toBeVisible({ timeout: 30_000 });
  await band(offer, "the offer");
  await band(advice, "the advice");
  const offered = await acting(offer, ["Not now", "Turn on"], "the offer");
  for (const action of await offered.all()) expect(await action.evaluate((b) => getComputedStyle(b).backgroundColor), "the offer's actions: text").toBe(clear);
  const [offerBox, offerWords, offerActions] = [await box(offer), await box(offer.locator(".banner-words")), await box(offer.locator(".banner-actions"))];
  near(offerWords.x, offerBox.x + 16, "the offer's words 16 from its start");
  near(offerWords.y, offerBox.y + 8, "the offer's words 8 from its top");
  near(offerActions.y, bottom(offerWords) + 8, "the offer's actions 8 under its words");
  near(bottom(offerBox), bottom(offerActions) + 8, "8 under the offer's actions");
  const [adviceIcon, adviceWords] = [await box(advice.locator(".banner-icon")), await box(advice.locator(".banner-words"))];
  near(adviceIcon.width, 24, "the advice's drawing");
  near(adviceIcon.x, (await box(advice)).x + 16, "the advice's drawing 16 from its start");
  near(adviceWords.x, right(adviceIcon) + 16, "the advice's words 16 from its drawing");
  await acting(advice, ["Set up recovery"], "the advice");
  await toned(u, offer, "info", "the offer");
  await toned(u, advice, "warning", "the advice");
  for (const name of ["Not now", "Turn on", "Set up recovery"]) expect(await missed(u.getByRole("button", { name, exact: true })), `${name}: 48 px to a finger`).toEqual([]);

  // Over a conversation: who asks to join, on one line of 56 with its drawing and "View".
  await row(u, `Course ${run}`).click();
  const asking = u.locator(".banner.join-requests-bar");
  await expect(asking).toContainText("1 person asks to join");
  await band(asking, "the requests");
  const seenAsking = await box(asking);
  near(seenAsking.height, 56, "the requests' height");
  const middle = (seen: { y: number; height: number }) => seen.y + seen.height / 2;
  for (const part of [".banner-icon", ".banner-text", ".banner-actions > button"]) near(middle(await box(asking.locator(part))), middle(seenAsking), `the requests: ${part} on its line`);
  await acting(asking, ["View"], "the requests");
  await toned(u, asking, "info", "the requests");
  expect(await missed(asking.getByRole("button", { name: "View" })), "View: 48 px to a finger").toEqual([]);

  // Una verifies Vic, which he is asked over his list (something to know, "Respond" its main).
  await u.getByRole("button", { name: "Back to rooms" }).first().click();
  await row(u, `Glazes ${run}`).click();
  await expect(composer(u)).toBeEnabled();
  const people = await roomInfo(u, "People");
  await people.getByRole("listitem").filter({ hasText: vic.userId }).click();
  await u.getByRole("complementary", { name: `About ${vic.name}` }).getByRole("button", { name: "Verify", exact: true }).click();
  const mine = u.getByRole("dialog", { name: `Verify ${vic.name}` });
  const asked = v.locator(".banner.verification-asked");
  await expect(asked).toContainText(`${una.name} asks to verify with you.`);
  await band(asked, "the request to verify");
  await acting(asked, ["Respond"], "the request to verify");
  await toned(v, asked, "info", "the request to verify");
  await asked.getByRole("button", { name: "Respond" }).click();
  const his = v.getByRole("dialog", { name: `Verify ${una.name}` });
  await his.getByRole("button", { name: "Accept" }).click();
  await expect(u.getByRole("list", { name: "Emoji to compare" }).getByRole("listitem")).toHaveCount(7);
  await u.getByRole("button", { name: "They match" }).click();
  await v.getByRole("button", { name: "They match" }).click();
  await expect(mine).toContainText(`you and ${vic.name} have verified each other`);
  await mine.getByRole("button", { name: "Continue" }).click();
  await his.getByRole("button", { name: "Continue" }).click();
  await u.locator("aside.side").getByRole("button", { name: "Close" }).first().click();

  // In Vic's conversation, messages chosen: in the box's place, on the conversation's own
  // surfaces, "Cancel" and then "Forward", filled.
  await row(v, `Glazes ${run}`).click();
  await say(v, "a note to choose");
  const line = messages(v).getByRole("listitem").filter({ has: v.locator(".text", { hasText: "a note to choose" }) });
  await line.locator(".text").first().hover();
  await line.getByRole("button", { name: "More", exact: true }).click();
  await v.getByRole("menu", { name: "Message actions" }).getByRole("menuitem", { name: "Select" }).click();
  const chosen = v.getByRole("status", { name: "Messages chosen" });
  await expect(chosen).toContainText("1 message chosen");
  await expect(chosen).toHaveClass(/\bfoot\b/);
  await band(chosen, "the messages chosen");
  const choices = chosen.locator(".banner-actions > button");
  await expect(choices).toHaveText(["Cancel", "Forward"]);
  await expect(choices.last()).toHaveClass(/\bfilled\b/);
  near(right(await box(choices.last())), right(await box(chosen)) - 8, "Forward at the end");
  for (const [which, ground] of [
    ["light", "#ececec"],
    ["dark", "#242424"],
    ["black", "#242424"],
  ] as const) {
    await theme(v, which);
    expect(await chosen.evaluate((el) => getComputedStyle(el).backgroundColor), `the messages chosen (${which}): the conversation's surface`).toBe(rgb(ground));
  }
  await theme(v, "light");
  await v.keyboard.press("Escape");
  await expect(chosen).toHaveCount(0);

  // Vic starts over with a new identity on another device: for Una, who had verified him,
  // that is wrong now. Its name is the title; its action under the words on a device's width.
  const v2 = await openPage(browser);
  await signIn(v2, vic);
  await v2.getByRole("button", { name: "Verify", exact: true }).click();
  await v2.getByRole("button", { name: "Start over with a new identity" }).click();
  await v2.getByRole("alertdialog", { name: "Start over with a new identity?" }).getByRole("button", { name: "Start over" }).click();
  const confirming = v2.getByRole("dialog", { name: "Start over with a new identity" });
  await confirming.getByLabel("Password").fill(vic.password);
  await confirming.getByRole("button", { name: "Continue" }).click();
  await expect(confirming).toHaveCount(0);
  const changed = u.locator(".banner.identity-notice");
  await expect(changed.locator(".banner-title")).toHaveText(`${vic.name}'s identity has changed since you verified them.`, { timeout: 30_000 });
  await band(changed, "the changed identity");
  await acting(changed, ["Withdraw verification"], "the changed identity");
  expect((await box(changed.locator(".banner-actions"))).y, "the changed identity: its action under its words").toBeGreaterThanOrEqual(bottom(await box(changed.locator(".banner-words"))) - 1);
  await toned(u, changed, "error", "the changed identity");
  expect(await missed(changed.getByRole("button", { name: "Withdraw verification" })), "Withdraw verification: 48 px to a finger").toEqual([]);
});

// What has not come waits in placeholder rows in the shape of the rows that replace them, at
// their heights and in their place, so that nothing moves when they come; a room's threads and
// files, where there are none, are pages of their own; a conversation that cannot be opened
// says so in its place, and "Try again" asks the server again and opens it (design step 7b).
// The server's answers are held back, or refused, by the page's own routes.
test("lists wait in rows of their own shape, and a conversation that does not open is asked for again", async ({ browser }) => {
  const run = runId();
  const ida = await register(`ida${run}`);
  const jo = await register(`jo${run}`);
  const idaToken = await apiToken(ida);
  const joToken = await apiToken(jo);
  const quiet = await createPlainRoom(joToken, `Quiet ${run}`, [ida]);
  await joinRoom(idaToken, quiet);
  // A workshop: two threads, two files, and much said after its first word.
  const shop = await createPlainRoom(joToken, `Workshop ${run}`, [ida]);
  await joinRoom(idaToken, shop);
  await sendRaw(joToken, shop, { msgtype: "m.text", body: "the cobalt came in on Tuesday" });
  for (const n of [1, 2]) {
    const root = await sendRaw(joToken, shop, { msgtype: "m.text", body: `a glaze test, round ${n}` });
    const answer = { msgtype: "m.text", body: `answer ${n}`, "m.relates_to": { rel_type: "m.thread", event_id: root, is_falling_back: true, "m.in_reply_to": { event_id: root } } };
    await sendRaw(idaToken, shop, answer);
  }
  for (const name of ["glazes.pdf", "kiln-log.pdf"]) {
    await sendRaw(joToken, shop, { msgtype: "m.file", body: name, url: `mxc://example.org/${name.replace(/\W/g, "")}${run}`, info: { mimetype: "application/pdf", size: 24_000 } });
  }
  let newest = "";
  for (let n = 1; n <= 100; n++) newest = await sendRaw(joToken, shop, { msgtype: "m.text", body: `filler ${n} of many` });
  // Ida has read all of it, so that its first word is not at hand when she goes to it: in a
  // room she had not read, the device paged back right after she signed in, as far as her
  // own latest event (the filling of gaps on /v4/sync, unread_gaps.rs), and held the first
  // word too; the search then went to it without asking the server (one to three times in
  // four on asaroton, December 2026). With her receipt on the newest event, which the sync
  // brings, nothing is paged back but what fills the screen (to "filler 21" at most).
  const read = await fetch(`${LAB}/_matrix/client/v3/rooms/${encodeURIComponent(shop)}/receipt/m.read/${encodeURIComponent(newest)}`, {
    method: "POST",
    headers: { authorization: `Bearer ${idaToken}`, "content-type": "application/json" },
    body: "{}",
  });
  expect(read.ok, `Ida's receipt: ${read.status}`).toBe(true);

  const a = await openPage(browser);
  // Requests to the server whose path a rule names: held back until let go, or refused.
  type Rule = { path: RegExp; mode: "hold" | "fail" | "pass"; status: number; waiting: (() => void)[]; asked: number };
  const rules: Rule[] = [];
  const rule = (path: RegExp, mode: "hold" | "fail", status = 403): Rule => {
    const made: Rule = { path, mode, status, waiting: [], asked: 0 };
    rules.push(made);
    return made;
  };
  const letGo = (which: Rule, mode: "pass" | "fail" | "hold" = "pass", status = which.status) => {
    which.mode = mode;
    which.status = status;
    if (mode !== "hold") for (const go of which.waiting.splice(0)) go();
  };
  await a.route(
    (url) => url.origin === new URL(LAB).origin,
    async (route: Route) => {
      const found = rules.find((r) => r.mode !== "pass" && r.path.test(new URL(route.request().url()).pathname));
      if (!found) return route.continue().catch(() => undefined);
      found.asked += 1;
      if (found.mode === "hold") await new Promise<void>((go) => found.waiting.push(go));
      if (found.mode === "fail") {
        const body = JSON.stringify(found.status === 404 ? { errcode: "M_NOT_FOUND", error: "Event not found." } : { errcode: "M_FORBIDDEN", error: "Not for you." });
        return route.fulfill({ status: found.status, contentType: "application/json", body }).catch(() => undefined);
      }
      return route.continue().catch(() => undefined);
    },
  );
  await signIn(a, ida);
  const close = (panel: Locator) => panel.getByRole("button", { name: "Close" }).first().click();
  const height = async (target: Locator) => (await target.boundingBox())!.height;
  const top = async (target: Locator) => (await target.boundingBox())!.y;

  // Nothing in a room: its threads and its files are pages of their own, each with a drawing.
  await row(a, `Quiet ${run}`).click();
  const none = await roomInfo(a, "Threads");
  await expect(none.locator(".empty-state.page").getByText("No threads in this room yet.")).toBeVisible();
  await expect(none.locator(".empty-state.page .empty-state-icon")).toBeVisible();
  await close(none);
  const nothing = await roomInfo(a, "Files");
  await expect(nothing.locator(".empty-state.page").getByText("Nothing has been shared here yet.")).toBeVisible();
  await close(nothing);

  // The room's people asked for as it opens, and held back: their list ends in a loader that
  // says so, which goes when they come.
  const members = rule(/\/members$/, "hold");
  await row(a, `Workshop ${run}`).click();
  await expect(messages(a).getByText("filler 100 of many")).toBeVisible();
  const people = await roomInfo(a, "People");
  if (members.asked > 0 || members.waiting.length > 0) {
    await expect(people.locator(".loading.inline")).toHaveText("Fetching the full list…");
  }
  letGo(members);
  await expect(people.getByRole("listitem").filter({ hasText: jo.userId })).toBeVisible();
  await expect(people.locator(".loading.inline")).toHaveCount(0);
  await close(people);

  // Threads held back: three placeholder rows of three lines, one thing to a screen reader;
  // then the threads, in the same place, as high as they were.
  const threadsAsked = rule(/\/threads$/, "hold");
  const threads = await roomInfo(a, "Threads");
  await expect.poll(() => threadsAsked.asked).toBeGreaterThan(0);
  const waitingThreads = threads.locator(".loading-rows");
  await expect(waitingThreads).toHaveAttribute("aria-busy", "true");
  await expect(waitingThreads.locator(".list-row.placeholder")).toHaveCount(3);
  await expect(waitingThreads).toContainText("Loading threads…");
  const placeholder = waitingThreads.locator(".list-row.placeholder").first();
  const [placeholderHeight, placeholderTop] = [await height(placeholder), await top(placeholder)];
  letGo(threadsAsked);
  const threadRow = threads.getByRole("list", { name: "Threads" }).getByRole("listitem").first().locator(".list-row");
  await expect(threads.getByRole("list", { name: "Threads" }).getByRole("listitem")).toHaveCount(2);
  await expect(waitingThreads).toHaveCount(0);
  expect(Math.abs((await height(threadRow)) - placeholderHeight), "a thread's row as high as its placeholder").toBeLessThan(1);
  expect(Math.abs((await top(threadRow)) - placeholderTop), "the first thread where its placeholder was").toBeLessThan(1);
  await close(threads);

  // Files held back: placeholder rows with a square picture, then the files, as high.
  const filesAsked = rule(/\/messages$/, "hold");
  const files = await roomInfo(a, "Files");
  await expect.poll(() => filesAsked.asked).toBeGreaterThan(0);
  const waitingFiles = files.locator(".loading-rows");
  await expect(waitingFiles.locator(".list-row.placeholder.thumbnail")).toHaveCount(3);
  await expect(waitingFiles).toContainText("Looking for files…");
  const filePlaceholder = waitingFiles.locator(".list-row.placeholder").first();
  const [fileHeight, fileTop] = [await height(filePlaceholder), await top(filePlaceholder)];
  letGo(filesAsked);
  await expect(files.getByText("glazes.pdf")).toBeVisible();
  const fileRow = files.getByRole("list", { name: "Files" }).getByRole("listitem").first().locator(".list-row");
  expect(Math.abs((await height(fileRow)) - fileHeight), "a file's row as high as its placeholder").toBeLessThan(1);
  expect(Math.abs((await top(fileRow)) - fileTop), "the first file where its placeholder was").toBeLessThan(1);
  await close(files);

  // Gone to from a search, the first message is not among those at hand, and older ones are
  // refused: the room is opened at it, which is held back (a spinner where the messages will
  // be), then refused (the view says so, with the server's words, and "Try again", outlined).
  await a.locator(".room > header").getByRole("button", { name: "Search", exact: true }).click();
  const search = a.getByRole("complementary", { name: "Search" });
  await search.getByRole("searchbox").fill("cobalt tuesday");
  const hits = search.getByRole("list", { name: "Results" }).getByRole("listitem");
  await expect(hits).toHaveCount(1);
  const older = rule(/\/messages$/, "fail", 403);
  const around = rule(/\/context\//, "hold");
  await hits.getByRole("button").click();
  await expect.poll(() => around.asked, { timeout: 30_000, message: "the room opened at the message: was it at hand after all?" }).toBeGreaterThan(0);
  const opening = a.locator(".conversation-frame > .loading.view");
  await expect(opening).toHaveText("Opening…");
  await expect(opening.locator(".spinner.large")).toBeVisible();
  letGo(around, "fail", 404);
  const failed = a.locator(".error-view");
  await expect(failed.getByText("Could not open the conversation")).toBeVisible();
  await expect(failed.locator(".reason")).not.toBeEmpty();
  const again = failed.getByRole("button", { name: "Try again" });
  await expect(again).toHaveClass(/\boutlined\b/);
  await expect(composer(a)).toHaveCount(0);

  // Asked again, the server is asked again: the spinner at once while it answers, then the
  // message, in the part of the room around it.
  letGo(older);
  letGo(around, "hold");
  const before = around.asked;
  await again.click();
  await expect.poll(() => around.asked, { timeout: 30_000 }).toBeGreaterThan(before);
  await expect(opening.locator(".spinner.large")).toBeVisible();
  letGo(around);
  await expect(messages(a).getByText("the cobalt came in on Tuesday")).toBeVisible({ timeout: 30_000 });
  await expect(failed).toHaveCount(0);
  await expect(a.getByText("You are looking at older messages.")).toBeVisible();
});

// The design system's fields (step 8a): what is written in is one outlined field, 56 high, its
// label above it, help or an error under it and a count from 80% of a limit; what is sought in
// is one pill, 48 high (40 in the pickers), with a magnifier and our own × that empties it and
// keeps the focus in it, there only while there are words. Also run in Firefox
// (SMALTINO_E2E_BROWSER=firefox), which has no × of its own.
test("fields are one outlined field and one search pill", async ({ browser }) => {
  test.setTimeout(180_000);
  const run = runId();
  const ines = await register(`ines${run}`);
  const joop = await register(`joop${run}`);
  const inesToken = await apiToken(ines);
  const joopToken = await apiToken(joop);
  const room = await createPlainRoom(inesToken, `Fields ${run}`, [joop]);
  await joinRoom(joopToken, room);
  await sendRaw(inesToken, room, { msgtype: "m.text", body: "the kiln is free on friday" });

  const box = async (target: Locator) => (await target.boundingBox())!;
  const bottom = (seen: { y: number; height: number }) => seen.y + seen.height;
  const right = (seen: { x: number; width: number }) => seen.x + seen.width;
  // (Within a pixel: sizes in rem land between pixels.)
  const near = (actual: number, expected: number, what: string) => expect(Math.abs(actual - expected), `${what}: ${actual}, not ${expected}`).toBeLessThan(1.01);
  type Theme = "light" | "dark" | "black";
  const theme = (page: Page, which: Theme) =>
    page.evaluate((which) => {
      const root = document.documentElement;
      root.dataset.theme = which === "black" ? "dark" : which;
      if (which === "black") root.dataset.black = "";
      else delete root.dataset.black;
    }, which);
  /** What a colour of the theme (or a mix of them) comes to here, as the browser writes it. */
  const colour = (page: Page, value: string) =>
    page.evaluate((value) => {
      const probe = document.createElement("span");
      probe.style.color = value;
      document.body.append(probe);
      const seen = getComputedStyle(probe).color;
      probe.remove();
      return seen;
    }, value);
  const style = (target: Locator) =>
    target.evaluate((el) => {
      const seen = getComputedStyle(el);
      return {
        border: seen.borderTopColor,
        borderWidth: seen.borderTopWidth,
        radius: seen.borderTopLeftRadius,
        shadow: seen.boxShadow,
        ground: seen.backgroundColor,
        colour: seen.color,
        font: seen.fontSize,
        start: seen.paddingLeft,
      };
    });
  const labelOf = (field: Locator) => field.evaluate((el) => (el.id ? getComputedStyle(document.querySelector(`label[for="${el.id}"]`)!).color : ""));
  /** An outlined field: 56 high, its label above it, an edge of 1 in the outline, `--radius-xs`. */
  const outlined = async (page: Page, field: Locator, what: string) => {
    const seen = await box(field);
    near(seen.height, 56, `${what}: its height`);
    const label = page.locator(`label[for="${await field.getAttribute("id")}"]`);
    await expect(label, `${what}: a label of its own`).toHaveCount(1);
    const above = await box(label);
    near(seen.y - bottom(above), 4, `${what}: its label 4 above it`);
    near(above.x, seen.x, `${what}: its label at its start`);
    const look = await style(field);
    expect(look.borderWidth, `${what}: its edge`).toBe("1px");
    expect(look.radius, `${what}: its corners`).toBe("4px");
    expect(look.font, `${what}: body-large`).toBe("16px");
    expect(await label.evaluate((el) => getComputedStyle(el).fontSize), `${what}: its label in body-small`).toBe("12px");
    return seen;
  };

  // ── The sign-in page: three fields, at rest, hovered and focused ─────────────────────────
  const i = await openPage(browser);
  await openSignInForm(i);
  const server = i.getByLabel("Server");
  const username = i.getByLabel("Username");
  const password = i.getByLabel("Password");
  for (const [field, name] of [
    [server, "Server"],
    [username, "Username"],
    [password, "Password"],
  ] as const)
    await outlined(i, field, name);
  await expect(password).toHaveAttribute("type", "password");
  // Fields a gap of 16 apart: one's foot to the next one's label.
  near((await box(i.locator('label[for]').filter({ hasText: "Username" }))).y - bottom(await box(server)), 16, "between two fields");
  await i.mouse.move(1, 1);
  await server.evaluate((el: HTMLElement) => el.blur());
  for (const which of ["light", "dark", "black"] as const) {
    await theme(i, which);
    const rest = await style(username);
    expect(rest.border, `at rest (${which}): the outline`).toBe(await colour(i, "var(--md-sys-color-outline)"));
    expect(await labelOf(username), `at rest (${which}): the label`).toBe(await colour(i, "var(--md-sys-color-on-surface-variant)"));
  }
  await theme(i, "light");
  await username.hover();
  expect((await style(username)).border, "hovered: on-surface").toBe(await colour(i, "var(--md-sys-color-on-surface)"));
  await username.focus();
  const focused = await style(username);
  const primary = await colour(i, "var(--md-sys-color-primary)");
  expect(focused.border, "focused: the edge in the primary").toBe(primary);
  expect(focused.shadow, "focused: a second pixel of it inside").toContain("inset");
  expect(await labelOf(username), "focused: the label in the primary").toBe(primary);

  await signIn(i, ines);
  const j = await openPage(browser);
  await signIn(j, joop);

  // ── An error under its field: two new passwords that differ ──────────────────────────────
  await i.getByTitle("Account", { exact: true }).click();
  await i.getByRole("tab", { name: "Profile" }).click();
  await i.getByRole("button", { name: "Change password" }).click();
  const changing = i.getByRole("dialog", { name: "Change password" });
  const again = changing.getByLabel("New password again");
  await changing.getByLabel("Current password").fill("the old one");
  await changing.getByLabel("New password", { exact: true }).fill("a new secret");
  await again.fill("a new secrex");
  const seenAgain = await outlined(i, again, "New password again");
  await expect(again).toHaveAttribute("aria-invalid", "true");
  await expect(again).toHaveAccessibleDescription("The two new passwords are not the same.");
  const error = changing.getByText("The two new passwords are not the same.");
  const under = await box(error);
  near(under.y - bottom(seenAgain), 4, "the error: 4 under its field");
  near(under.x, seenAgain.x + 16, "the error: in line with the field's words");
  expect(await error.evaluate((el) => getComputedStyle(el).fontSize), "the error: body-small").toBe("12px");
  const red = await colour(i, "var(--md-sys-color-error)");
  expect(await error.evaluate((el) => getComputedStyle(el).color), "the error: in the error colour").toBe(red);
  await again.blur();
  expect((await style(again)).border, "in error: its edge").toBe(red);
  expect(await labelOf(again), "in error: its label").toBe(red);
  await again.focus();
  expect((await style(again)).shadow, "in error and focused: the second pixel in the error colour").toContain("inset");
  expect((await style(again)).border, "in error and focused: still the error's edge").toBe(red);
  // Put right, it is an ordinary field again.
  await again.fill("a new secret");
  await expect(again).not.toHaveAttribute("aria-invalid");
  await expect(error).toHaveCount(0);
  await changing.getByRole("button", { name: "Cancel" }).click();

  // ── Help under a field, and the count from 80% of a limit ────────────────────────────────
  await i.getByRole("dialog", { name: "Account" }).getByRole("button", { name: "Set a status" }).click();
  const status = i.getByRole("dialog", { name: "Your status" });
  const words = status.getByLabel("Status");
  const help = status.getByText("Everyone who shares a room with you can see your status. It is not encrypted.");
  const seenStatus = await outlined(i, words, "Status");
  near((await box(help)).y - bottom(seenStatus), 4, "help: 4 under its field");
  near((await box(help)).x, seenStatus.x + 16, "help: in line with the field's words");
  expect(await help.evaluate((el) => getComputedStyle(el).fontSize), "help: body-small").toBe("12px");
  await expect(words).toHaveAccessibleDescription(/^Everyone who shares a room with you/);
  const count = status.locator(".text-input-count");
  await words.fill("x".repeat(63));
  await expect(count).toHaveCount(0);
  await words.fill("x".repeat(64));
  await expect(count).toHaveText(/^64\/80/);
  await expect(words).toHaveAccessibleDescription(/64 of 80 characters$/);
  near(right(await box(count)), right(seenStatus) - 16, "the count: at the line's end");
  near((await box(count)).y, (await box(help)).y, "the count: on the help's line");
  // Typing stops at the limit.
  await words.fill("x".repeat(80));
  await words.press("End");
  await words.press("y");
  await expect(words).toHaveValue("x".repeat(80));
  await expect(count).toHaveText(/^80\/80/);
  await status.getByRole("button", { name: "Cancel" }).click();
  await i.getByRole("dialog", { name: "Account" }).getByRole("button", { name: "Close" }).first().click();

  // ── Several lines: a poll's question grows from one line to four, then scrolls ──────────
  await row(i, `Fields ${run}`).click();
  await expect(composer(i)).toBeEnabled();
  await i.getByRole("button", { name: "Attach" }).click();
  await i.getByRole("dialog", { name: "Attach" }).getByRole("button", { name: "Poll" }).click();
  const making = i.getByRole("dialog", { name: "Poll" });
  const question = making.getByLabel("Question", { exact: true });
  await outlined(i, question, "Question");
  await question.press("W");
  await question.press("Enter");
  await expect(making, "Enter: a new line, not the poll sent").toBeVisible();
  await expect(question).toHaveValue("W\n");
  near((await box(question)).height, 80, "two lines");
  await question.fill(["one", "two", "three", "four", "five", "six"].join("\n"));
  near((await box(question)).height, 128, "four lines at most");
  expect(await question.evaluate((el) => el.scrollHeight > el.clientHeight), "then it scrolls").toBe(true);
  await making.getByRole("button", { name: "Cancel" }).click();

  // ── Disabled: the room's address, which Joop may not set ─────────────────────────────────
  await row(j, `Fields ${run}`).click();
  const settings = await roomInfo(j, "Settings");
  const address = settings.getByLabel("Room address");
  await expect(address).toBeDisabled();
  await outlined(j, address, "Room address");
  expect((await style(address)).border, "disabled: its edge at 12%").toBe(await colour(j, "color-mix(in srgb, var(--md-sys-color-on-surface) 12%, transparent)"));
  const faded = await colour(j, "color-mix(in srgb, var(--md-sys-color-on-surface) 38%, transparent)");
  expect((await style(address)).colour, "disabled: its words at 38%").toBe(faded);
  expect(await labelOf(address), "disabled: its label at 38%").toBe(faded);
  await settings.getByRole("button", { name: "Close" }).first().click();

  // ── The searches: a pill with a magnifier, and our × only while there are words ──────────
  /** A pill of `height` on surface-container-high (highest focused), the magnifier at its start, words 56 (compact 48) in. */
  const pill = async (page: Page, field: Locator, height: number, what: string) => {
    const seen = await box(field);
    near(seen.height, height, `${what}: its height`);
    const look = await style(field);
    expect(look.radius, `${what}: a pill`).toBe("9999px");
    expect(look.borderWidth, `${what}: no edge`).toBe("0px");
    expect(look.start, `${what}: its words after the magnifier`).toBe(height === 48 ? "56px" : "48px");
    const glass = field.locator("xpath=..").locator(":scope > svg.icon");
    near((await box(glass)).x, seen.x + (height === 48 ? 16 : 12), `${what}: the magnifier at its start`);
    near((await box(glass)).width, 24, `${what}: the magnifier 24`);
    for (const which of ["light", "dark", "black"] as const) {
      await theme(page, which);
      await field.evaluate((el: HTMLElement) => el.blur());
      expect((await style(field)).ground, `${what} (${which}): its ground`).toBe(await colour(page, "var(--md-sys-color-surface-container-high)"));
      await field.focus();
      expect((await style(field)).ground, `${what} (${which}): focused`).toBe(await colour(page, "var(--md-sys-color-surface-container-highest)"));
    }
    await theme(page, "light");
  };
  /** The × only with words: it empties the field and leaves the focus in it. */
  const clears = async (field: Locator, what: string) => {
    const clear = field.locator("xpath=..").getByRole("button", { name: "Clear" });
    await field.fill("");
    await expect(clear, `${what}: no × while it is empty`).toBeHidden();
    await field.fill("kiln");
    await expect(clear, `${what}: a × once there are words`).toBeVisible();
    const seen = await box(field);
    const cross = await box(clear);
    near(cross.height, 40, `${what}: the × 40`);
    near(cross.y + cross.height / 2, seen.y + seen.height / 2, `${what}: the × in its middle`);
    expect(right(cross), `${what}: the × inside its end`).toBeLessThanOrEqual(right(seen) + 0.5);
    near((await box(field)).height, seen.height, `${what}: the field keeps its size`);
    await clear.click();
    await expect(field, `${what}: emptied`).toHaveValue("");
    await expect(field, `${what}: the focus kept`).toBeFocused();
    await expect(clear, `${what}: the × gone with the words`).toBeHidden();
  };

  // The one search, in the list's side panel: emptied, it shows what it shows with nothing sought.
  await i.getByRole("complementary").getByRole("button", { name: "Search" }).first().click();
  const searching = i.getByRole("complementary", { name: "Search" });
  const find = searching.getByRole("searchbox", { name: "Search" });
  await pill(i, find, 48, "the search");
  await clears(find, "the search");
  await find.fill("kiln");
  await expect(searching.getByRole("radiogroup", { name: "Search" })).toBeVisible();
  await searching.getByRole("button", { name: "Clear" }).click();
  await expect(searching.getByRole("radiogroup", { name: "Search" })).toHaveCount(0);
  await searching.getByRole("button", { name: "Close" }).first().click();

  // A room's people: narrowed at once, and all of them back after the ×.
  const people = await roomInfo(i, "People");
  const someone = people.getByRole("searchbox", { name: "Find someone in this room" });
  await pill(i, someone, 48, "a room's people");
  await clears(someone, "a room's people");
  await someone.fill(joop.name);
  await expect(people.getByText(ines.name, { exact: true })).toHaveCount(0);
  await people.getByRole("button", { name: "Clear" }).click();
  await expect(people.getByText(ines.name).first()).toBeVisible();
  await people.getByRole("button", { name: "Close" }).first().click();

  // The emoji picker's: compact; Enter still takes the first found.
  await i.getByRole("button", { name: "Emoji", exact: true }).click();
  const picker = i.getByRole("dialog", { name: "Emoji, GIFs and stickers" });
  const emoji = picker.getByRole("searchbox", { name: "Search emoji" });
  await pill(i, emoji, 40, "the emoji search");
  await clears(emoji, "the emoji search");
  await emoji.fill("fire engine");
  await emoji.press("Enter");
  await expect(composer(i)).toHaveValue("🚒");
});

// The design system's choices (step 8b, Choices.tsx): a select is the field's outlined look,
// 56 high, its label above it and a `down` of 24 at its end; segmented buttons are 40 high,
// fully round at their ends, the chosen one on the secondary container with a tick, and the
// arrows go through them choosing; chips are 32 high with the small radius, outlined, chosen
// on the secondary container with a tick, Space and Enter choosing them, and take a touch of 48
// on a touch screen; who may join is radio rows the arrows go through. Also run in Firefox
// (SMALTINO_E2E_BROWSER=firefox).
test("selects, segments and chips are one look each", async ({ browser }) => {
  test.setTimeout(180_000);
  const run = runId();
  const ines = await register(`ines${run}`);
  const joop = await register(`joop${run}`);
  const inesToken = await apiToken(ines);
  const joopToken = await apiToken(joop);
  const room = await createPlainRoom(inesToken, `Choices ${run}`, [joop]);
  await joinRoom(joopToken, room);
  await sendRaw(joopToken, room, { msgtype: "m.text", body: "the kiln is free on friday" });
  await createSpace(inesToken, `Studio ${run}`, `studio-${run}`, [room], ines.userId.split(":").slice(1).join(":"));

  const box = async (target: Locator) => (await target.boundingBox())!;
  const bottom = (seen: { y: number; height: number }) => seen.y + seen.height;
  const right = (seen: { x: number; width: number }) => seen.x + seen.width;
  // (Within a pixel: sizes in rem land between pixels.)
  const near = (actual: number, expected: number, what: string) => expect(Math.abs(actual - expected), `${what}: ${actual}, not ${expected}`).toBeLessThan(1.01);
  const theme = (page: Page, which: "light" | "dark" | "black") =>
    page.evaluate((which) => {
      const root = document.documentElement;
      root.dataset.theme = which === "black" ? "dark" : which;
      if (which === "black") root.dataset.black = "";
      else delete root.dataset.black;
    }, which);
  /** What a colour of the theme (or a mix of them) comes to here, as the browser writes it. */
  const colour = (page: Page, value: string) =>
    page.evaluate((value) => {
      const probe = document.createElement("span");
      probe.style.color = value;
      document.body.append(probe);
      const seen = getComputedStyle(probe).color;
      probe.remove();
      return seen;
    }, value);
  const style = (target: Locator) =>
    target.evaluate((el) => {
      const seen = getComputedStyle(el);
      return {
        border: seen.borderTopColor,
        borderWidth: seen.borderTopWidth,
        start: seen.borderTopLeftRadius,
        end: seen.borderTopRightRadius,
        ground: seen.backgroundColor,
        colour: seen.color,
        font: seen.fontSize,
        weight: seen.fontWeight,
      };
    });
  // (Those drawn: a segment's tick is there, unseen, for its chip at a large size of text.)
  const ticks = (target: Locator) => target.locator("svg.icon:visible");
  /** A chip: 32 high, the small radius, label-large; chosen on the secondary container, else outlined; never a tick (as on Android). */
  const chip = async (page: Page, target: Locator, chosen: boolean, what: string, drawings = 0) => {
    near((await box(target)).height, 32, `${what}: 32 high`);
    const look = await style(target);
    expect(look.start, `${what}: the small radius`).toBe("8px");
    expect(look.font, `${what}: label-large`).toBe("14px");
    expect(look.weight, `${what}: label-large`).toBe("500");
    if (chosen) {
      expect(look.ground, `${what}: chosen, on the secondary container`).toBe(await colour(page, "var(--md-sys-color-secondary-container)"));
      expect(look.colour, `${what}: chosen, its words`).toBe(await colour(page, "var(--md-sys-color-on-secondary-container)"));
      await expect(ticks(target), `${what}: chosen, no tick`).toHaveCount(drawings);
    } else {
      expect(look.border, `${what}: outlined`).toBe(await colour(page, "var(--md-sys-color-outline-variant)"));
      expect(look.borderWidth, `${what}: an edge of 1`).toBe("1px");
      await expect(ticks(target), `${what}: no tick`).toHaveCount(drawings);
    }
  };
  /** Segmented buttons: 40 high, round at the ends, as wide as each other, the chosen one tonal, no tick (as on Android). */
  const segmented = async (page: Page, group: Locator, chosen: string, what: string) => {
    await expect(group.getByRole("radio").first()).toBeVisible();
    const all = await group.getByRole("radio").all();
    expect(all.length, `${what}: segments`).toBeGreaterThan(1);
    const first = await box(all[0]!);
    for (const [index, one] of all.entries()) {
      const seen = await box(one);
      near(seen.height, 40, `${what} ${index}: 40 high`);
      near(seen.y, first.y, `${what} ${index}: side by side`);
      const look = await style(one);
      expect(look.font, `${what} ${index}: label-large`).toBe("14px");
      expect(look.border, `${what} ${index}: outlined`).toBe(await colour(page, "var(--md-sys-color-outline)"));
      const name = (await one.textContent()) ?? "";
      if (name === chosen) {
        await expect(one).toHaveAttribute("aria-checked", "true");
        await expect(one).toHaveAttribute("tabindex", "0");
        expect(look.ground, `${what} ${name}: chosen, on the secondary container`).toBe(await colour(page, "var(--md-sys-color-secondary-container)"));
        await expect(ticks(one), `${what} ${name}: chosen, no tick`).toHaveCount(0);
      } else {
        await expect(one).toHaveAttribute("aria-checked", "false");
        await expect(one, `${what} ${name}: not a stop for Tab`).toHaveAttribute("tabindex", "-1");
        expect(look.ground, `${what} ${name}: not chosen, no ground`).toBe("rgba(0, 0, 0, 0)");
        await expect(ticks(one), `${what} ${name}: no tick`).toHaveCount(0);
      }
    }
    expect((await style(all[0]!)).start, `${what}: round at its start`).toBe("9999px");
    expect((await style(all[all.length - 1]!)).end, `${what}: round at its end`).toBe("9999px");
    expect((await style(all[0]!)).end, `${what}: square inside`).toBe("0px");
  };

  const i = await openPage(browser);
  await signIn(i, ines);

  // ── Choice chips: the spaces above the list ────────────────────────────────────────────
  const spaces = i.getByRole("group", { name: "Spaces" });
  const all = spaces.getByRole("button", { name: "All spaces", exact: true });
  const studio = spaces.getByRole("button", { name: `Studio ${run}` });
  await expect(studio).toBeVisible({ timeout: 30_000 });
  for (const which of ["light", "dark", "black"] as const) {
    await theme(i, which);
    await chip(i, all, true, `All (${which})`);
    await chip(i, studio, false, `the space (${which})`);
  }
  await theme(i, "light");
  near((await box(studio)).x - right(await box(all)), 8, "chips 8 apart");
  // Enter and Space choose one.
  await studio.focus();
  await i.keyboard.press("Enter");
  await expect(studio).toHaveAttribute("aria-pressed", "true");
  await expect(all).toHaveAttribute("aria-pressed", "false");
  await chip(i, studio, true, "the space, chosen");
  await chip(i, all, false, "All, no longer chosen");
  await all.focus();
  await i.keyboard.press(" ");
  await expect(all).toHaveAttribute("aria-pressed", "true");

  // The filter menu uses checked menu rows under each theme.
  const quick = filterButton(i);
  const choices = i.getByRole("menu", { name: "Conversation filters" });
  for (const which of ["light", "dark", "black"] as const) {
    await theme(i, which);
    await quick.click();
    await expect(choices.getByRole("menuitemradio", { checked: true })).toHaveText("All conversations");
    await expect(choices.getByRole("menuitemradio", { checked: false })).toHaveCount(5);
    await i.keyboard.press("Escape");
  }
  await theme(i, "light");

  // ── Radio rows: who may join, each a sentence; the arrows go through them, choosing ──────
  await row(i, `Choices ${run}`).click();
  await expect(composer(i)).toBeEnabled();
  let settings = await roomInfo(i, "Settings");
  const joining = settings.getByRole("group", { name: "Who may join" });
  await expect(joining.getByRole("radio")).toHaveCount(3);
  const invited = joining.getByRole("radio", { name: "Only people who are invited" });
  await expect(invited).toBeChecked();
  for (const one of await joining.locator(".list-row").all()) expect((await box(one)).height, "a row of one line at least").toBeGreaterThanOrEqual(55.5);
  await invited.focus();
  await i.keyboard.press("ArrowDown");
  const anyone = joining.getByRole("radio", { name: "Anyone who has the address or finds the room" });
  await expect(anyone).toBeChecked();
  await expect(anyone).toBeEnabled();
  await expect(settings.getByRole("group", { name: "Who may read what was said before" }).getByRole("radio")).toHaveCount(4);

  // ── A select: who may invite, the field's look with a `down` at its end ─────────────────
  const inviting = settings.getByLabel("Invite people");
  // (The pointer out of the way: under it, the edge is the hover's.)
  await i.mouse.move(1, 1);
  await inviting.scrollIntoViewIfNeeded();
  const seen = await box(inviting);
  near(seen.height, 56, "a select: 56 high");
  const label = settings.locator(`label[for="${await inviting.getAttribute("id")}"]`);
  near(seen.y - bottom(await box(label)), 4, "a select: its label 4 above it");
  near((await box(label)).x, seen.x, "a select: its label at its start");
  const look = await style(inviting);
  expect(look.borderWidth, "a select: an edge of 1").toBe("1px");
  expect(look.border, "a select: in the outline").toBe(await colour(i, "var(--md-sys-color-outline)"));
  expect(look.start, "a select: the field's corners").toBe("4px");
  expect(look.font, "a select: body-large").toBe("16px");
  expect(await inviting.evaluate((el) => getComputedStyle(el).appearance), "a select: drawn by us, not the browser").toBe("none");
  const down = inviting.locator("xpath=..").locator(":scope > svg.icon");
  const chevron = await box(down);
  near(chevron.width, 24, "a select's down: 24");
  near(right(chevron), right(seen) - 12, "a select's down: 12 from its end");
  near(chevron.y + chevron.height / 2, seen.y + seen.height / 2, "a select's down: in its middle");
  await inviting.focus();
  expect((await style(inviting)).border, "a select, focused: the edge in the primary").toBe(await colour(i, "var(--md-sys-color-primary)"));
  await inviting.selectOption({ label: "Moderators and admins" });
  await expect(inviting).toHaveValue("moderator");
  await expect(inviting).toBeEnabled();
  await settings.getByRole("button", { name: "Close" }).first().click();

  // ── Segmented: someone's role, chosen with the keys ───────────────────────────────────
  await messages(i).getByRole("button", { name: joop.name }).first().click();
  const about = i.getByRole("complementary", { name: `About ${joop.name}` });
  const role = about.getByRole("radiogroup", { name: "Role" });
  await i.mouse.move(1, 1);
  await segmented(i, role, "Member", "someone's role");
  await role.getByRole("radio", { name: "Member" }).focus();
  await i.keyboard.press("ArrowRight");
  await expect(role.getByRole("radio", { name: "Moderator" })).toBeChecked({ timeout: 30_000 });
  await expect(role.getByRole("radio", { name: "Moderator" })).toBeEnabled();
  await segmented(i, role, "Moderator", "someone's role, changed");
  await about.getByRole("button", { name: "Close" }).first().click();

  // ── Filter chips: the search's, each with a `down`; a menu from the keys ──────────────────
  await i.locator(".room > header").getByRole("button", { name: "Search", exact: true }).click();
  const search = i.getByRole("complementary", { name: "Search" });
  await search.getByRole("searchbox").fill("kiln");
  const filters = search.getByRole("group", { name: "Filters" });
  await i.mouse.move(1, 1);
  const from = filters.getByRole("button", { name: "From anyone" });
  await chip(i, from, false, "a filter", 1);
  const fromBox = await box(from);
  near(right(await box(ticks(from).last())), right(fromBox) - 9, "a filter's down: 8 inside its edge");
  near((await box(ticks(from).last())).width, 18, "a filter's down: 18");
  // Space opens who said it, under the chips.
  await from.focus();
  await i.keyboard.press(" ");
  await expect(from).toHaveAttribute("aria-expanded", "true");
  await expect(search.getByLabel("From whom?")).toBeVisible();
  await from.focus();
  await i.keyboard.press(" ");
  await expect(from).toHaveAttribute("aria-expanded", "false");
  // Enter opens the kind's menu with its first entry marked; the arrows and Enter choose.
  const kind = filters.getByRole("button", { name: "Any kind" });
  await kind.focus();
  await i.keyboard.press("Enter");
  const kinds = i.getByRole("menu", { name: "Kind" });
  await expect(kinds.getByRole("menuitemradio", { name: "Any kind" })).toBeFocused();
  await expect(kinds.getByRole("menuitemradio", { name: "Any kind" })).toHaveAttribute("aria-checked", "true");
  await i.keyboard.press("ArrowDown");
  await i.keyboard.press("Enter");
  await expect(kinds).toHaveCount(0);
  const chosenKind = filters.getByRole("button", { pressed: true });
  await expect(chosenKind).toHaveCount(1);
  await chip(i, chosenKind, true, "a filter, chosen", 1);
  await search.getByRole("button", { name: "Close" }).first().click();

  // ── Input chips: keywords of one's own, the × that takes one out ─────────────────────────
  await i.getByTitle("Account", { exact: true }).click();
  await i.getByRole("tab", { name: "Settings" }).click();
  const shown = i.getByRole("tabpanel", { name: "Settings" });
  await shown.getByLabel("New keyword").fill("kiln");
  await shown.getByRole("button", { name: "Add", exact: true }).click();
  const keyword = shown.getByRole("list", { name: "Keywords" }).getByRole("listitem").filter({ hasText: "kiln" }).locator(".chip");
  await expect(keyword).toBeVisible();
  near((await box(keyword)).height, 32, "a keyword: 32 high");
  expect((await style(keyword)).start, "a keyword: the small radius").toBe("8px");
  expect((await style(keyword)).border, "a keyword: outlined").toBe(await colour(i, "var(--md-sys-color-outline-variant)"));
  const remove = keyword.getByRole("button", { name: "Remove kiln" });
  near((await box(remove.locator("svg.icon"))).width, 18, "a keyword's ×: 18");
  // The language and how much is heard: choice chips of a radio group.
  const english = shown.getByRole("radiogroup", { name: "Language" }).getByRole("radio", { name: "As the browser has it" });
  await chip(i, english, true, "the language");
  await chip(i, shown.getByRole("radiogroup", { name: "Groups" }).getByRole("radio", { name: "Mentions and keywords" }), false, "how much is heard");
  // Segmented in the settings: the appearance, chosen with the keys, at once.
  const appearance = shown.getByRole("radiogroup", { name: "Appearance" });
  await segmented(i, appearance, "System", "the appearance");
  await appearance.getByRole("radio", { name: "System" }).focus();
  await i.keyboard.press("ArrowRight");
  await expect(appearance.getByRole("radio", { name: "Light" })).toBeChecked();
  expect(await i.evaluate(() => document.documentElement.dataset.theme)).toBe("light");
  await i.keyboard.press("ArrowLeft");
  await expect(appearance.getByRole("radio", { name: "System" })).toBeChecked();
  // Enter on the ×: the keyword is gone.
  await remove.focus();
  await i.keyboard.press("Enter");
  await expect(shown.getByRole("list", { name: "Keywords" })).toHaveCount(0);

  // ── On a touch screen: a chip, a segment and a filter take a touch of 48 ─────────────────
  const t = await openPage(browser, undefined, { hasTouch: true, isMobile: true, viewport: { width: 390, height: 800 } });
  expect(await t.evaluate(() => matchMedia("(pointer: coarse)").matches)).toBe(true);
  await signIn(t, ines);
  /** Where a touch lands at the corners and sides of a 46 px square around its middle. */
  const missed = (target: Locator) =>
    target.evaluate((e) => {
      const seen = e.getBoundingClientRect();
      const x = seen.left + seen.width / 2;
      const y = seen.top + seen.height / 2;
      const off: string[] = [];
      for (const dx of [-1, 0, 1])
        for (const dy of [-1, 0, 1]) {
          if (dx === 0 && dy === 0) continue;
          const at = document.elementFromPoint(x + dx * 23, y + dy * 23);
          if (!at || !(at === e || e.contains(at))) off.push(`${dx},${dy}: ${at?.outerHTML.slice(0, 60)}`);
        }
      return off;
    });
  const touchSpaces = t.getByRole("group", { name: "Spaces" });
  await expect(touchSpaces.getByRole("button", { name: `Studio ${run}` })).toBeVisible({ timeout: 30_000 });
  expect(await missed(touchSpaces.getByRole("button", { name: `Studio ${run}` })), "a chip above the list").toEqual([]);
  expect(await missed(filterButton(t)), "the filter button").toEqual([]);
  await t.getByRole("complementary").getByRole("button", { name: "Search" }).first().click();
  await t.getByRole("complementary", { name: "Search" }).getByRole("searchbox").fill("kiln");
  await t.getByRole("radiogroup", { name: "Search" }).getByRole("radio", { name: "Messages" }).click();
  // (The last of them: where they wrap onto a second line, 8 apart, the later one in the page
  // takes the overlap of two areas, as styles.css has it.)
  expect(await missed(t.getByRole("group", { name: "Filters" }).getByRole("button").last()), "a filter chip").toEqual([]);
});

test("a message of emoji and nothing else is shown large", async ({ browser }) => {
  const run = runId();
  const ann = await register(`ann${run}`);
  const a = await openPage(browser);
  await signIn(a, ann);
  await startNew(a, "New room");
  await a.getByLabel("Room name").fill("Glaze");
  await a.getByRole("button", { name: "Create room" }).click();
  await expect(composer(a)).toBeEnabled();
  // How large the letters of a message are, by its words.
  const size = async (words: string) => {
    const text = messages(a).getByText(words, { exact: true });
    await expect(text).toBeVisible();
    return text.evaluate((shown) => Number.parseFloat(getComputedStyle(shown).fontSize));
  };
  for (const words of ["as words are", "👍", "🍵 🍵 🍵 🍵 🍵 🍵 🍵 🍵", "fine 👍", "5"]) {
    await composer(a).fill(words);
    await composer(a).press("Enter");
  }
  const plain = await size("as words are");
  // One emoji, or a row of them with spaces between: three times as large, as in Element.
  expect(await size("👍")).toBeCloseTo(plain * 3, 0);
  expect(await size("🍵 🍵 🍵 🍵 🍵 🍵 🍵 🍵")).toBeCloseTo(plain * 3, 0);
  // Words with an emoji among them, and a digit, are words.
  expect(await size("fine 👍")).toBe(plain);
  expect(await size("5")).toBe(plain);
  // The same in the reading view, where a message is a paragraph.
  await a.getByRole("button", { name: "Reading view" }).click();
  const read = a.locator(".text.emoji-only");
  await expect(read).toHaveCount(2);
});

test("refreshing a room centers its turning opening indicator while the room and messages arrive", async ({ browser }) => {
  const ann = await register(`ann${runId()}`);
  const token = await apiToken(ann);
  const room = await createPlainRoom(token, "Kiln");
  await sendRaw(token, room, { msgtype: "m.text", body: "the kiln is warm" });
  const a = await openPage(browser, undefined, { reducedMotion: "no-preference" });
  await signIn(a, ann);
  await openRow(a, "Kiln");
  await expect(messages(a).getByText("the kiln is warm")).toBeVisible();

  // Both the room list and the timeline may come straight from the device's cache.
  // Hold their requests to the real worker so each stage stays on screen until measured.
  await a.addInitScript(() => {
    const gates = new Map<string, Promise<void>>();
    for (const stage of ["subscribeRooms", "openTimeline"]) {
      gates.set(stage, new Promise((resolve) => window.addEventListener(stage, () => resolve(), { once: true })));
    }
    const post = Worker.prototype.postMessage;
    Worker.prototype.postMessage = function (message, transfer) {
      const stage = message.op === "subscribe" ? message.method : message.op;
      const gate = gates.get(stage === "subscribeFilteredRooms" ? "subscribeRooms" : stage);
      const send = () => post.call(this, message, transfer as StructuredSerializeOptions);
      if (gate) void gate.then(send);
      else send();
    };
  });
  await a.reload();

  const desktop = a.viewportSize()!;
  for (const [region, request] of [[".room.empty", "subscribeRooms"], [".conversation-frame", "openTimeline"]] as const) {
    const status = a.locator(region).getByRole("status").filter({ hasText: "Opening…" });
    const ring = status.locator(".spinner");
    const label = status.getByText("Opening…", { exact: true });
    await expect(ring).toBeVisible();
    await expect(label).toBeVisible();
    await ring.evaluate(async (el) => {
      await Promise.all(el.getAnimations().filter((anim) => anim.effect?.getTiming().iterations !== Infinity).map((anim) => anim.finished));
    });
    const rotation = () => ring.evaluate((el) => getComputedStyle(el).transform);
    const first = await rotation();
    await expect.soft.poll(rotation, { message: `${region}: the ring turns after fading in`, timeout: 2000 }).not.toBe(first);

    await a.emulateMedia({ reducedMotion: "reduce" });
    await expect.soft.poll(() => ring.evaluate((el) => el.getAnimations().some((anim) => anim.playState === "running" && anim.effect?.getTiming().iterations === Infinity)), {
      message: `${region}: a still ring under reduced motion`, timeout: 2000,
    }).toBe(false);
    for (const viewport of [desktop, { width: 390, height: 720 }]) {
      await a.setViewportSize(viewport);
      await expect(label).toBeVisible();
      const pane = (await a.locator(region).boundingBox())!;
      const circle = (await ring.boundingBox())!;
      const caption = (await label.boundingBox())!;
      const centerX = pane.x + pane.width / 2;
      const centerY = pane.y + pane.height / 2;
      expect.soft(Math.abs(circle.x + circle.width / 2 - centerX), `${region}: ring centered horizontally`).toBeLessThan(2);
      expect.soft(Math.abs(caption.x + caption.width / 2 - centerX), `${region}: caption centered horizontally`).toBeLessThan(2);
      expect.soft(Math.abs((circle.y + caption.y + caption.height) / 2 - centerY), `${region}: ring and caption centered vertically`).toBeLessThan(2);
    }
    await a.setViewportSize(desktop);
    await a.emulateMedia({ reducedMotion: "no-preference" });
    await a.evaluate((request) => window.dispatchEvent(new Event(request)), request);
  }
  await expect(messages(a).getByText("the kiln is warm")).toBeVisible();
});

test("typing after refreshing a draft continues at the saved selection", async ({ browser }) => {
  const ann = await register(`ann${runId()}`);
  const room = await createPlainRoom(await apiToken(ann), "Kiln");
  const a = await openPage(browser);
  await signIn(a, ann);
  await openRow(a, "Kiln");
  const box = composer(a);
  await expect(box).toBeEnabled();

  // A draft from an earlier version only has the words, with no saved caret.
  const words = "blue glaze";
  await a.addInitScript(({ key, words }) => {
    if (localStorage.getItem(key) === null) localStorage.setItem(key, words);
  }, { key: `smaltino.draft.${ann.userId} ${room}`, words });
  await a.reload();
  await expect(box).toHaveValue(words);
  await expect(box).toBeEnabled();
  await a.keyboard.type("!");
  await expect.soft(box).toHaveValue("blue glaze!", { timeout: 2000 });

  const resume = async (keys: string[], typed: string, expected: string) => {
    await box.fill(words);
    await box.press("End");
    for (const key of keys) await box.press(key);
    await a.reload();
    await expect(box).toHaveValue(words);
    await expect(box).toBeEnabled();
    await a.keyboard.type(typed);
    await expect.soft(box).toHaveValue(expected, { timeout: 2000 });
  };
  await resume([], "!", "blue glaze!");
  await resume(["Home", "ArrowRight", "ArrowRight"], "XX", "blXXue glaze");
  await resume(["Shift+ArrowLeft", "Shift+ArrowLeft"], "ss", "blue glass");
});

test("what is written and not sent stays with its conversation", async ({ browser }) => {
  const run = runId();
  const ann = await register(`ann${run}`);
  const a = await openPage(browser);
  await signIn(a, ann);
  for (const name of ["Kiln", "Wheel"]) {
    await startNew(a, "New room");
    await a.getByLabel("Room name").fill(name);
    await a.getByRole("button", { name: "Create room" }).click();
    await expect(a.getByRole("region", { name })).toBeVisible();
    await expect(composer(a)).toBeEnabled();
  }
  // Written in one conversation, it is not in the other, and is there again on coming back.
  await composer(a).fill("for the wheel, half");
  // The box is as high as its words: nothing to scroll, so no scroll bar over its side.
  expect(await composer(a).evaluate((box) => [box.scrollHeight > box.clientHeight, getComputedStyle(box).overflowY])).toEqual([false, "hidden"]);
  await openRow(a, /Kiln/);
  await expect(a.getByRole("region", { name: "Kiln" })).toBeVisible();
  await expect(composer(a)).toHaveValue("");
  await composer(a).fill("for the kiln");
  await openRow(a, /Wheel/);
  await expect(composer(a)).toHaveValue("for the wheel, half");
  // Also after the page was loaded anew.
  await a.reload();
  await expect(composer(a)).toHaveValue("for the wheel, half", { timeout: 30_000 });
  await openRow(a, /Kiln/);
  await expect(composer(a)).toHaveValue("for the kiln");
  // Sent, it is no longer kept. (The box takes keys once the conversation has opened.)
  await expect(composer(a)).toBeEnabled();
  await composer(a).press("Enter");
  await expect(messages(a).getByText("for the kiln")).toBeVisible();
  await openRow(a, /Wheel/);
  await expect(composer(a)).toHaveValue("for the wheel, half");
  await openRow(a, /Kiln/);
  await expect(composer(a)).toHaveValue("");
});

test("the app speaks the browser's language, or the one chosen in the settings", async ({ browser }) => {
  const ann = await register(`ann${runId()}`);
  // A browser set to Dutch gets Dutch, from the first screen on.
  const a = await (await browser.newContext({ locale: "nl-NL" })).newPage();
  a.on("pageerror", (error) => pageErrors.push(error.message));
  opened.push(a);
  await openSignInForm(a);
  await a.getByLabel("Server").fill(LAB);
  await a.getByLabel("Gebruikersnaam").fill(ann.name);
  await a.getByLabel("Wachtwoord").fill(ann.password);
  await a.getByRole("button", { name: "Aanmelden" }).click();
  await expect(a.getByRole("navigation", { name: "Kamers" })).toBeVisible();
  // Sentences with a name in them, and the lines of what happened, are Dutch too.
  await a.getByRole("button", { name: "Nieuw gesprek, kamer of space" }).click();
  await a.getByRole("menuitem", { name: "Nieuwe kamer" }).click();
  await a.getByLabel("Kamernaam").fill("Oven");
  await a.getByRole("button", { name: "Kamer aanmaken" }).click();
  await expect(a.getByRole("region", { name: "Oven" })).toBeVisible();
  await expect(a.getByText(`${ann.name} heeft de kamer aangemaakt`)).toBeVisible();
  await expect(a.getByText("Vandaag")).toBeVisible();
  // Nothing of the list sticks out over its edge into the conversation, in a language
  // whose words are longer either. (But for the edge itself, which is there to be taken hold of.)
  const over = await a.evaluate(() => {
    const side = document.querySelector(".sidebar")!.getBoundingClientRect();
    return [...document.querySelectorAll(".sidebar *:not(.list-edge)")]
      .filter((el) => el.getBoundingClientRect().width > 0 && el.getBoundingClientRect().right > side.right + 1)
      .map((el) => `${el.tagName} ${el.className}`);
  });
  expect(over).toEqual([]);
  // Spanish by choice: the page comes back in it, and stays so.
  await a.getByTitle("Account", { exact: true }).click();
  await a.getByRole("tab", { name: "Instellingen" }).click();
  await a.getByRole("radiogroup", { name: "Taal" }).getByRole("radio", { name: "Español" }).click();
  await expect(a.getByTitle("Cuenta", { exact: true })).toBeVisible({ timeout: 30_000 });
  await expect(a.getByRole("navigation", { name: "Salas" })).toBeVisible();
  await a.reload();
  await expect(a.getByRole("button", { name: "Nuevo chat" })).toBeVisible({ timeout: 30_000 });
  // And back to what the browser has.
  await a.getByTitle("Cuenta", { exact: true }).click();
  await a.getByRole("tab", { name: "Ajustes" }).click();
  await a.getByRole("radiogroup", { name: "Idioma" }).getByRole("radio", { name: "El del navegador" }).click();
  await expect(a.getByTitle("Account", { exact: true })).toBeVisible({ timeout: 30_000 });

  // A browser that is English itself, with Dutch first among the languages its user
  // reads: the app speaks Dutch, and says the time as Dutch does (no "PM"), not as the
  // browser would.
  const mixed = await browser.newContext({ locale: "en-US", reducedMotion: "reduce" });
  await mixed.addInitScript(() => Object.defineProperty(navigator, "languages", { get: () => ["nl", "en-US"] }));
  const m = await mixed.newPage();
  m.on("pageerror", (error) => pageErrors.push(error.message));
  opened.push(m);
  await openSignInForm(m);
  await m.getByLabel("Server").fill(LAB);
  await m.getByLabel("Gebruikersnaam").fill(ann.name);
  await m.getByLabel("Wachtwoord").fill(ann.password);
  await m.getByRole("button", { name: "Aanmelden" }).click();
  await m.getByRole("navigation", { name: "Kamers" }).locator("button.room-row").filter({ hasText: "Oven" }).click();
  // (Found by where they stand: what they are called is Dutch here.)
  const box = m.locator(".composer textarea");
  await expect(box).toBeEnabled();
  await box.fill("hoe laat is het");
  await box.press("Enter");
  await expect(m.locator(".messages li.message", { hasText: "hoe laat is het" }).locator("time.stamp")).toHaveText(/^\d\d:\d\d$/);
});

test("several accounts in one browser: add one, switch, and sign out of one", async ({ browser }) => {
  const run = runId();
  const ann = await register(`ann${run}`);
  const ben = await register(`ben${run}`);
  const a = await openPage(browser);
  await signIn(a, ann);
  await startNew(a, "New room");
  await a.getByLabel("Room name").fill("Kiln");
  await a.getByRole("button", { name: "Create room" }).click();
  await expect(composer(a)).toBeEnabled();

  // A sign-in from before there could be several accounts is taken over as the first.
  await a.evaluate(() => {
    const kept = Object.values(JSON.parse(localStorage.getItem("smaltino.sessions")!) as Record<string, string>);
    localStorage.setItem("smaltino.session", kept[0]!);
    localStorage.removeItem("smaltino.sessions");
    localStorage.removeItem("smaltino.active");
  });
  await a.reload();
  await expect(a.getByTitle("Account", { exact: true }).locator(".me-name")).toHaveText(ann.name, { timeout: 30_000 });

  // A further account: the form, with a way back that was not taken.
  await a.getByTitle("Account", { exact: true }).click();
  await a.getByRole("tab", { name: "Profile" }).click();
  await expect(a.getByRole("list", { name: "Other accounts" })).toHaveCount(0);
  await a.getByRole("button", { name: "Add account" }).click();
  await expect(a.getByRole("button", { name: `Back to ${ann.name}` })).toBeVisible({ timeout: 30_000 });
  await a.getByLabel("Server").fill(LAB);
  await a.getByLabel("Username").fill(ben.name);
  await a.getByLabel("Password").fill(ben.password);
  await a.getByRole("button", { name: "Sign in" }).click();
  await expect(a.getByTitle("Account", { exact: true }).locator(".me-name")).toHaveText(ben.name, { timeout: 30_000 });
  // Ben's rooms, not Ann's.
  await expect(row(a, /Kiln/)).toHaveCount(0);

  // It stays Ben over a reload, and Ann is one step away.
  await a.reload();
  await expect(a.getByTitle("Account", { exact: true }).locator(".me-name")).toHaveText(ben.name, { timeout: 30_000 });
  await a.getByTitle("Account", { exact: true }).click();
  await a.getByRole("tab", { name: "Profile" }).click();
  await a.getByRole("button", { name: `Switch to ${ann.name}` }).click();
  await expect(a.getByTitle("Account", { exact: true }).locator(".me-name")).toHaveText(ann.name, { timeout: 30_000 });
  await expect(row(a, /Kiln/)).toBeVisible();

  // The way back from the form.
  await a.getByTitle("Account", { exact: true }).click();
  await a.getByRole("tab", { name: "Profile" }).click();
  await expect(a.getByRole("list", { name: "Other accounts" }).getByRole("listitem")).toHaveCount(1);
  await a.getByRole("button", { name: "Add account" }).click();
  await a.getByRole("button", { name: `Back to ${ann.name}` }).click();
  await expect(a.getByTitle("Account", { exact: true }).locator(".me-name")).toHaveText(ann.name, { timeout: 30_000 });

  // Signed out of Ann, the browser is still signed in as Ben, and knows no other account.
  await signOut(a);
  await expect(a.getByTitle("Account", { exact: true }).locator(".me-name")).toHaveText(ben.name, { timeout: 30_000 });
  await a.getByTitle("Account", { exact: true }).click();
  await a.getByRole("tab", { name: "Profile" }).click();
  await expect(a.getByRole("button", { name: "Add account" })).toBeVisible();
  await expect(a.getByRole("list", { name: "Other accounts" })).toHaveCount(0);
  await a.getByRole("button", { name: "Close" }).click();
  await signOut(a);
  await expect(a.getByLabel("Server")).toBeVisible({ timeout: 30_000 });
});

// The browser's own list of the emoji picked, which stands in for the account's, is each
// account's by itself, as on Android (QuickReactionsTest) and iOS (AccountsTests): another
// account signed in here starts from the usual six reactions one touch away, not from what
// the first one picked; and an account signed out takes its list along. The one list a
// browser kept for every account before is let go of: whose it was is not known.
test("each account in one browser has its own emoji picked, and takes them along when signed out", async ({ browser }) => {
  const run = runId();
  const ann = await register(`ann${run}`);
  const ben = await register(`ben${run}`);
  const sol = await register(`sol${run}`);
  const solToken = await apiToken(sol);
  const roomId = await createPlainRoom(solToken, `Glazes ${run}`, [ann, ben]);
  await sendRaw(solToken, roomId, { msgtype: "m.text", body: "the celadon came out well" });
  const usual = ["👍", "❤️", "😂", "🎉", "😮", "😢"];
  const a = await openPage(browser);
  const ownList = (userId?: string) =>
    a.evaluate((key) => localStorage.getItem(key), userId ? `smaltino.emoji-recent.${userId}` : "smaltino.emoji-recent");
  const said = messages(a).locator("li.message").filter({ hasText: "the celadon came out well" });
  const quick = said.getByRole("group", { name: "Pick a reaction" });
  /** Joins the room, as the account on screen. */
  const join = async () => {
    await expandSection(a, "Invites");
    await row(a, /Invitation from/).click();
    await a.getByRole("button", { name: "Accept" }).click();
    await expect(said).toBeVisible();
  };
  /** Opens the reactions one touch away under the message afresh. */
  const open = async () => {
    await said.locator(".text").first().hover();
    if (await quick.isVisible()) await said.getByRole("button", { name: "React", exact: true }).click();
    await expect(quick).toHaveCount(0);
    await said.getByRole("button", { name: "React", exact: true }).click();
    await expect(quick).toBeVisible();
  };
  const offering = (keys: string[]) => expect(quick.getByRole("button")).toHaveText([...keys, ""]);
  const shown = (user: User) => expect(a.getByTitle("Account", { exact: true }).locator(".me-name")).toHaveText(user.name, { timeout: 30_000 });

  // Ann, the first here, with the one list a build before kept for the whole browser: the
  // usual six, and that list gone.
  await signIn(a, ann);
  await a.evaluate(() => localStorage.setItem("smaltino.emoji-recent", JSON.stringify(["😀"])));
  await a.reload();
  await join();
  await open();
  await offering(usual);
  expect(await ownList()).toBeNull();
  // Ann picks one: first among hers, here at once.
  await said.getByRole("button", { name: "More reactions" }).click();
  const emoji = a.getByRole("dialog", { name: "Emoji" });
  await emoji.getByLabel("Search emoji").fill("rocket");
  await emoji.getByRole("button", { name: "rocket", exact: true }).click();
  await expect(emoji).toHaveCount(0);
  await expect(said.getByRole("button", { name: "🚀, 1" })).toBeVisible();
  expect(JSON.parse((await ownList(ann.userId)) ?? "[]")[0]).toBe("🚀");

  // Ben, added beside her: the usual six, for all that Ann picked here; and among all the
  // emoji, none picked.
  await a.getByTitle("Account", { exact: true }).click();
  await a.getByRole("tab", { name: "Profile" }).click();
  await a.getByRole("button", { name: "Add account" }).click();
  await a.getByLabel("Server").fill(LAB);
  await a.getByLabel("Username").fill(ben.name);
  await a.getByLabel("Password").fill(ben.password);
  await a.getByRole("button", { name: "Sign in" }).click();
  await shown(ben);
  await join();
  await open();
  // (What his account keeps comes a moment after the row is there: none.)
  await a.waitForTimeout(2000);
  await offering(usual);
  await said.getByRole("button", { name: "More reactions" }).click();
  await expect(emoji.getByRole("button", { name: "grinning face", exact: true })).toBeVisible();
  await expect(emoji.getByRole("heading", { name: "Picked most often" })).toHaveCount(0);
  await a.keyboard.press("Escape");
  await expect(emoji).toHaveCount(0);
  expect(await ownList(ben.userId)).toBeNull();

  // Ann signed out: her list goes with her; Ben is on screen, and his stays as it was.
  await a.getByTitle("Account", { exact: true }).click();
  await a.getByRole("tab", { name: "Profile" }).click();
  await a.getByRole("button", { name: `Switch to ${ann.name}` }).click();
  await shown(ann);
  expect(await ownList(ann.userId)).not.toBeNull();
  await signOut(a);
  await shown(ben);
  expect(await ownList(ann.userId)).toBeNull();
});

// Against the third lab server (scripts/lab-mas.sh), where sign-ins are an authentication
// service's: only when the check has started it and said where it is.
const MAS = process.env.SMALTINO_MAS_URL;

test("signing in at the server's own page, and staying signed in as the tokens are renewed", async ({ browser }) => {
  test.skip(!MAS, "no lab server with an authentication service");
  test.setTimeout(240_000);
  const name = `ann${runId()}`;
  const made = spawnSync(resolve("../scripts/lab-mas.sh"), ["user", name, "ann-secret-1"], { encoding: "utf8" });
  expect(made.status, made.stderr).toBe(0);
  const a = await openPage(browser);
  await openSignInForm(a);
  // The server says how it signs people in, and the form follows: no fields for a
  // name and a password, since those are typed at the server's page.
  await a.getByLabel("Server").fill(MAS!);
  await a.getByLabel("Server").blur();
  const start = a.getByRole("button", { name: `Sign in at ${MAS}` });
  await expect(start).toBeVisible({ timeout: 30_000 });
  await expect(a.getByLabel("Password")).toHaveCount(0);

  // The server's page, in a window of its own: sign in there and let smaltino in. The
  // window has no hold on the app's page (it could send it elsewhere: to a page dressed as
  // smaltino's, say).
  const [page] = await Promise.all([a.waitForEvent("popup"), start.click()]);
  expect(await page.evaluate(() => window.opener === null)).toBe(true);
  // An address made up by someone else that arrives where the server's page comes back to
  // (a link to it, say) is not this sign-in's answer: it is passed over, and the sign-in
  // goes on. (It ended the sign-in in progress.)
  await forgedAnswer(a, "state=made-up&code=made-up");
  await expect(a.getByRole("button", { name: "Waiting for you to sign in at the server's page…" })).toBeVisible();
  await page.locator('input[name="username"]').fill(name);
  await page.locator('input[name="password"]').fill("ann-secret-1");
  await page.locator('button[type="submit"]').first().click();
  // It asks whether this app may act for the account.
  await page.getByRole("button", { name: "Continue" }).click();
  // Back at smaltino: the window is gone, and the app is signed in.
  await expect(a.getByRole("navigation", { name: "Rooms" })).toBeVisible({ timeout: 60_000 });
  await expect.poll(() => page.isClosed()).toBe(true);
  await expect(a.getByTitle("Account", { exact: true }).locator(".me-name")).toHaveText(name);
  const first = await a.evaluate(() => localStorage.getItem("smaltino.sessions"));
  expect(first).toContain("oauth_client");

  // The server's tokens last a minute here. Past that the app has renewed them and kept
  // the new ones, so that a page loaded again is still signed in.
  await startNew(a, "New room");
  await a.getByLabel("Room name").fill("Kiln");
  await a.getByRole("button", { name: "Create room" }).click();
  await expect(composer(a)).toBeEnabled();
  await expect.poll(() => a.evaluate(() => localStorage.getItem("smaltino.sessions")), { timeout: 120_000, intervals: [5_000] }).not.toBe(first);
  await say(a, "after the renewal");
  await expect(messages(a).getByRole("listitem").filter({ hasText: "after the renewal" }).getByRole("img", { name: "Sent" })).toBeVisible();
  await a.reload();
  await expect(row(a, /Kiln/)).toBeVisible({ timeout: 30_000 });
  await row(a, /Kiln/).click();
  await expect(messages(a).getByText("after the renewal")).toBeVisible();

  // Signed out, the form is back.
  await signOut(a);
  await expect(a.getByLabel("Server")).toBeVisible({ timeout: 30_000 });
});

/**
 * Sends a browser of the same profile as `page` to the address where a server's sign-in
 * page comes back to, with `query`, as a link that someone else made would; and gives the
 * app the time to have taken it, had it taken it.
 */
async function forgedAnswer(page: Page, query: string): Promise<void> {
  const forged = await page.context().newPage();
  await forged.goto(`${new URL(page.url()).origin}/oauth.html?${query}`);
  await page.waitForTimeout(1500);
  if (!forged.isClosed()) await forged.close();
}

test("signing in the older way through a browser: single sign-on", async ({ browser }) => {
  const SSO = process.env.SMALTINO_SSO_URL;
  test.skip(!SSO, "no lab server with single sign-on");
  test.setTimeout(120_000);
  const name = `ben${runId()}`;
  const made = spawnSync(resolve("../scripts/lab-mas.sh"), ["user", name, "ben-secret-1"], { encoding: "utf8" });
  expect(made.status, made.stderr).toBe(0);
  const a = await openPage(browser);
  await openSignInForm(a);
  await a.getByLabel("Server").fill(SSO!);
  await a.getByLabel("Server").blur();
  const start = a.getByRole("button", { name: `Sign in at ${SSO}` });
  await expect(start).toBeVisible({ timeout: 30_000 });
  await expect(a.getByLabel("Password")).toHaveCount(0);

  // The homeserver sends the browser on to where its accounts are kept; signed in there
  // and let through, it comes back by way of the homeserver, which asks once more.
  const [page] = await Promise.all([a.waitForEvent("popup"), start.click()]);
  // The server's page comes back with a token that signs in whoever hands it over, so the
  // address it comes back to carries a word that only this sign-in knows. One without it,
  // made up by someone else with a token of their own account, signs nobody in, nor ends
  // the sign-in.
  await forgedAnswer(a, "loginToken=made-up");
  await expect(a.getByRole("button", { name: "Waiting for you to sign in at the server's page…" })).toBeVisible();
  await page.locator('input[name="username"]').fill(name);
  await page.locator('input[name="password"]').fill("ben-secret-1");
  await page.locator('button[type="submit"]').first().click();
  await page.getByRole("button", { name: "Continue" }).click();
  // (The homeserver's own question, whether to go on to the app that asked.)
  await page.getByRole("link", { name: /continue/i }).click({ timeout: 30_000 }).catch(() => undefined);
  await expect(a.getByRole("navigation", { name: "Rooms" })).toBeVisible({ timeout: 60_000 });
  // (Under the name the homeserver made of what the service said: the lab's business.)
  const shown = await a.getByTitle("Account", { exact: true }).locator(".me-name").innerText();
  expect(shown).not.toBe("");
  // A session of the usual kind: nothing to renew, and there after a reload.
  expect(await a.evaluate(() => localStorage.getItem("smaltino.sessions"))).not.toContain("oauth_client");
  await a.reload();
  await expect(a.getByTitle("Account", { exact: true }).locator(".me-name")).toHaveText(shown, { timeout: 30_000 });
  await signOut(a);
  await expect(a.getByLabel("Server")).toBeVisible({ timeout: 30_000 });
});

test("reloading a short timeline shows when earlier messages are on their way", async ({ browser }, testInfo) => {
  const ann = await register(`ann${runId()}`);
  const token = await apiToken(ann);
  const name = "History after reload";
  const room = await createPlainRoom(token, name);
  await sendRaw(token, room, { msgtype: "m.text", body: "Yesterday's notes" });
  // The initial sync includes just the latest conversation and invisible room updates.
  for (let n = 0; n < 45; n++) await sendState(token, room, "org.example.change", String(n), { n });
  const recent = "The latest notes";
  await sendRaw(token, room, { msgtype: "m.text", body: recent });

  const page = await openPage(browser);
  const roomPath = `/rooms/${room}/messages`;
  let reloading = false;
  let checkingReadMarker = false;
  let finishOpening = () => {};
  const opening = new Promise<void>((done) => { finishOpening = done; });
  await page.context().route((url) => decodeURIComponent(url.pathname).endsWith(`/rooms/${room}/account_data/m.fully_read`), async (route) => {
    if (reloading) {
      checkingReadMarker = true;
      await opening;
    }
    await route.continue();
  });
  let release = () => {};
  const gate = new Promise<void>((done) => { release = done; });
  let fetching = 0;
  await page.context().route((url) => decodeURIComponent(url.pathname).endsWith(roomPath) && url.searchParams.get("dir") === "b", async (route) => {
    const beforeReload = !reloading;
    fetching++;
    await gate;
    if (beforeReload) { await route.abort().catch(() => undefined); return; }
    // Let the older events span yesterday and today without waiting overnight.
    const response = await route.fetch();
    const json = await response.json();
    for (const event of json.chunk) {
      if (event.content.body !== recent) event.origin_server_ts -= 24 * 60 * 60 * 1000;
    }
    await route.fulfill({ response, json });
  });
  const list = messages(page);
  const latest = list.getByText(recent, { exact: true });
  const older = list.getByText("Yesterday's notes", { exact: true });
  const notice = historyLine(page).getByRole("status").filter({ hasText: "Loading older messages…" });
  const start = list.getByText("This is the beginning of the conversation.");
  try {
    await signIn(page, ann);
    await openRow(page, name);
    await expect(latest).toBeInViewport();
    await expect.poll(() => fetching).toBeGreaterThan(0);
    const before = fetching;
    reloading = true;
    await page.reload();
    await expect.poll(() => checkingReadMarker).toBe(true);
    // A cached snapshot opens in place. If there are no cached rows yet, the room opens
    // with its usual full view instead. Both can occur before the read marker comes back.
    const openingNotice = page.getByRole("status").filter({ hasText: "Opening…" });
    await expect(openingNotice).toBeInViewport();
    if (await latest.isVisible()) {
      await expect(historyLine(page).getByRole("status").filter({ hasText: "Opening…" })).toBeInViewport();
    }
    finishOpening();
    await expect(latest).toBeInViewport();
    await expect.poll(() => fetching).toBeGreaterThan(before);
    await expect(notice).toBeInViewport();
    await expect(openingNotice).toHaveCount(0);
    const spinner = notice.locator(".spinner");
    await expect(spinner).toHaveCSS("animation-name", "none");
    await page.emulateMedia({ reducedMotion: "no-preference" });
    await expect(spinner).not.toHaveCSS("animation-name", "none");
    await page.emulateMedia({ reducedMotion: "reduce" });
    const today = list.getByRole("button", { name: "Today", exact: true });
    await expect(today).toBeVisible();
    const position = (await notice.boundingBox())!.y;
    expect(position).toBeLessThan((await today.boundingBox())!.y);
    expect(position - (await page.locator(".messages").first().boundingBox())!.y).toBeLessThan(45);
    await expect(start).toHaveCount(0);
    await expect(older).toHaveCount(0);
    await composer(page).fill("a draft while reading");
    const readingAt = (await latest.boundingBox())!.y;
    if (browser.browserType().name() === "chromium") await page.locator(".messages > .timeline").screenshot({ path: testInfo.outputPath("waiting-for-older-messages.png") });
    release();
    await expect(older).toBeVisible();
    await expect(start).toBeVisible();
    await expect(notice).toHaveCount(0);
    await expect(list.getByRole("button", { name: "Yesterday", exact: true })).toBeVisible();
    await expect(today).toHaveCount(1);
    await expect(composer(page)).toHaveValue("a draft while reading");
    await expect.poll(async () => Math.abs((await latest.boundingBox())!.y - readingAt)).toBeLessThan(3);
  } finally {
    finishOpening();
    release();
  }
});

test("returning to the known start of an empty or short room leaves the history status quiet", async ({ browser }) => {
  const ann = await register(`ann${runId()}`);
  const token = await apiToken(ann);
  const names = ["Empty history", "Short history"] as const;
  await createPlainRoom(token, names[0]);
  const short = await createPlainRoom(token, names[1]);
  await sendRaw(token, short, { msgtype: "m.text", body: "A short conversation" });
  const page = await openPage(browser);
  await signIn(page, ann);
  const start = messages(page).getByText("This is the beginning of the conversation.");
  for (const name of names) {
    await openRow(page, name);
    await expect(start).toBeVisible();
  }
  // Both starts are known. Check also notices that might appear just for a frame.
  await page.evaluate(() => {
    const state = window as unknown as { historyWaits: number };
    state.historyWaits = 0;
    new MutationObserver(() => {
      if ([...document.querySelectorAll('.messages [role="status"]')].some((el) => el.textContent?.includes("Loading older messages…"))) {
        state.historyWaits++;
      }
    }).observe(document.body, { childList: true, subtree: true, characterData: true });
  });
  for (const name of names) {
    await openRow(page, name);
    await expect(start).toBeInViewport();
    await expect(composer(page)).toBeEnabled();
  }
  await expect(messages(page).getByText("A short conversation")).toBeInViewport();
  expect(await page.evaluate(() => (window as unknown as { historyWaits: number }).historyWaits)).toBe(0);
});

test("scrolling back goes on past a stretch of history that has nothing to show", async ({ browser }) => {
  test.setTimeout(180_000);
  const ann = await register(`ann${runId()}`);
  const token = await apiToken(ann);
  const api = async (method: string, path: string, body: unknown) => {
    const answer = await fetch(`${LAB}/_matrix/client/v3${path}`, {
      method,
      headers: { "Content-Type": "application/json", Authorization: `Bearer ${token}` },
      body: JSON.stringify(body),
    });
    expect(answer.ok, `${method} ${path}: ${answer.status}`).toBe(true);
    return (await answer.json()) as { room_id?: string };
  };
  // Something said long ago; then more changes to the room than one fetch of history
  // holds, none of which is anything to show; then enough talk to fill the screen.
  const room = (await api("POST", "/createRoom", { name: "Depth" })).room_id!;
  const say = (text: string, n: number) => api("PUT", `/rooms/${encodeURIComponent(room)}/send/m.room.message/depth${n}`, { msgtype: "m.text", body: text });
  await say("the oldest thing said", 0);
  for (let n = 0; n < 80; n++) await api("PUT", `/rooms/${encodeURIComponent(room)}/state/org.example.noise/${n}`, { n });
  for (let n = 1; n <= 40; n++) await say(`line ${n}`, n);

  const a = await openPage(browser);
  await signIn(a, ann);
  await row(a, /Depth/).click();
  await expect(messages(a).getByText("line 40", { exact: true })).toBeVisible({ timeout: 30_000 });
  // All of the talk is there, more than the screen holds, before the reader goes up.
  await expect(messages(a).getByText("line 1", { exact: true })).toBeAttached({ timeout: 30_000 });
  // Once, as a reader does: at the top there is nothing further to scroll, so whatever
  // more there is has to come without being asked for again.
  const list = a.locator(".messages");
  await list.hover();
  await a.mouse.wheel(0, -20_000);
  await expect.poll(() => list.evaluate((el) => el.scrollTop)).toBeLessThan(300);
  await expect(messages(a).getByText("the oldest thing said")).toBeVisible({ timeout: 90_000 });
  await expect(a.getByText("This is the beginning of the conversation.")).toBeVisible({ timeout: 30_000 });
});

// Older messages that come in above leave what is read where it is, and so does a message that
// comes in below while they are on their way. The view was kept as far from the end as it had
// stood, and the message below, growing the conversation as well, moved the view down by its
// row (once in a test of a video, 3 December 2026; here every time, eight of eight). Here the
// load is held at the server's door until the message below is there. (What a load brings
// came after its answer, too, now and then against the lab asaroton, and moved what was read
// down by as much: five times in ten here, before the place was kept a moment longer.)
test("a message that comes while older ones load leaves what is read where it is", async ({ browser }) => {
  test.setTimeout(150_000);
  const run = runId();
  const ann = await register(`ann${run}`);
  const ben = await register(`ben${run}`);
  const annToken = await apiToken(ann);
  const roomId = await createPlainRoom(annToken, `Held ${run}`, [ben]);
  await joinRoom(await apiToken(ben), roomId);
  // (Enough that the room's start is not among what is loaded at first, on either server.)
  for (let n = 1; n <= 100; n++) await sendRaw(annToken, roomId, { msgtype: "m.text", body: `held ${n}` });
  const b = await openPage(browser);
  // Loads of older messages of this room: how many are on their way; held while `holding`,
  // until `release`.
  const ours = roomId.split(":")[0]!.slice(1);
  const loadOfOurs = (address: string) => address.includes("/messages?") && address.includes(ours) && address.includes("dir=b");
  let onTheirWay = 0;
  let holding = false;
  let held = 0;
  let release = () => {};
  const gate = new Promise<void>((done) => (release = done));
  await b.context().route(/\/messages\?/, async (route) => {
    if (loadOfOurs(route.request().url())) {
      onTheirWay += 1;
      if (holding) {
        held += 1;
        await gate;
      }
    }
    await route.continue();
  });
  const answered = (request: { url(): string }) => {
    if (loadOfOurs(request.url())) onTheirWay -= 1;
  };
  b.on("requestfinished", answered);
  b.on("requestfailed", answered);
  await signIn(b, ben);
  await row(b, `Held ${run}`).click();
  await expect(messages(b).getByText("held 100", { exact: true })).toBeVisible();
  // (Once what the room opened with has come, the screen filled, and nothing is on its way:
  // the conversation reaches well above the view, at its end.)
  const scroller = b.locator(".messages").first();
  await expect
    .poll(async () => onTheirWay === 0 && (await scroller.evaluate((el) => el.scrollHeight - el.clientHeight > 300 && el.scrollHeight - el.scrollTop - el.clientHeight < 1)))
    .toBe(true);
  await expect(b.getByText("This is the beginning of the conversation.")).toHaveCount(0);

  // Up to the top by the wheel: older messages are asked for, and held. (Turned until the
  // view is at the top too, and stays there half a second: in WebKit a turn takes a moment of
  // its own, and the view went up while what an earlier load had brought was still coming
  // in; that came above, the view kept with what was read, a thousand pixels down from the
  // top, with the load the turn had asked for held.)
  holding = true;
  await scroller.hover();
  await expect
    .poll(async () => {
      await b.mouse.wheel(0, -20_000);
      await standsStill(b, 6);
      return held > 0 && (await scroller.evaluate((el) => el.scrollTop)) === 0;
    })
    .toBe(true);
  await expect.poll(() => scroller.evaluate((el) => el.scrollTop)).toBe(0);
  expect(await fromTheEnd(b)).toBeGreaterThan(300);
  /** The first message in sight, and how far down the view its foot stands. */
  const inSight = () =>
    scroller.evaluate((el) => {
      const view = el.getBoundingClientRect().top;
      const row = [...el.querySelectorAll<HTMLElement>(":scope > .timeline > ol > li.message")].find((r) => r.getBoundingClientRect().bottom > view + 1);
      return { item: row?.dataset.item, foot: row ? row.getBoundingClientRect().bottom - view : NaN };
    });
  /** How far down the view the foot of the message `item` stands now. */
  const standsAt = (item: string) =>
    scroller.evaluate((el, item) => el.querySelector(`:scope > .timeline > ol > li[data-item="${CSS.escape(item)}"]`)!.getBoundingClientRect().bottom - el.getBoundingClientRect().top, item);
  const read = await inSight();
  expect(read.item).toBeTruthy();

  // A message comes meanwhile, below: what is read stays where it is.
  await sendRaw(annToken, roomId, { msgtype: "m.text", body: "news while the old ones come" });
  await expect(messages(b).getByText("news while the old ones come")).toBeAttached();
  await expect(b.getByRole("button", { name: "Jump to the latest message, 1 unread" })).toBeVisible();
  expect(Math.abs((await standsAt(read.item!)) - read.foot)).toBeLessThan(1);

  // The older messages come, above: what is read still stays where it is.
  const drawn = await drawnRows(b);
  holding = false;
  release();
  await expect.poll(() => drawnRows(b)).toBeGreaterThan(drawn);
  expect(Math.abs((await standsAt(read.item!)) - read.foot)).toBeLessThan(1);
  expect(await scroller.evaluate((el) => el.scrollTop)).toBeGreaterThan(0);
});

// The tail window (WINDOW in RoomView.tsx): of a long conversation only its last rows are
// drawn, more as the reader goes up, and what was drawn above them is let go of once the
// reader is back at its end. Everything said there still works on what is not drawn.

/** How many rows of the conversation are drawn: its items, not the line above them. */
function drawnRows(page: Page): Promise<number> {
  return messages(page).evaluate((list) => list.querySelectorAll(":scope > li[data-item]").length);
}

/** At most how many rows are drawn at the end of a long conversation: twice WINDOW, and one. */
const AT_MOST_DRAWN = 121;

/** How long a test of `readLongRoom` may take (see there). */
const LONG_ROOM_TIME = 300_000;

/**
 * A conversation of `count` messages from Ann and Cy by turns ("long 1" to "long N", every row
 * with its sender's name, a button), with words of their own at `marked` ones; Ben reads it
 * back to its beginning, so that all of it is loaded (no more is asked of the server from here
 * on), and goes back to its end by the button to the latest, as a reader does. Then only its
 * last rows are drawn. (Sending and reading back took two of the three minutes these tests
 * had at a load of 95, where one of them ran out of time: they have five, LONG_ROOM_TIME.)
 */
async function readLongRoom(browser: Browser, count: number, marked: Record<number, string> = {}) {
  const run = runId();
  const ann = await register(`ann${run}`);
  const ben = await register(`ben${run}`);
  const cy = await register(`cy${run}`);
  const annToken = await apiToken(ann);
  const cyToken = await apiToken(cy);
  const roomId = await createPlainRoom(annToken, `Long ${run}`, [ben, cy]);
  await joinRoom(await apiToken(ben), roomId);
  await joinRoom(cyToken, roomId);
  const ids: Record<number, string> = {};
  for (let n = 1; n <= count; n++) ids[n] = await sendRaw(n % 2 ? annToken : cyToken, roomId, { msgtype: "m.text", body: marked[n] ?? `long ${n}` });
  const b = await openPage(browser);
  await signIn(b, ben);
  await row(b, `Long ${run}`).click();
  await expect(messages(b).getByText(`long ${count}`, { exact: true })).toBeVisible();
  await b.locator(".messages").hover();
  await readUpTo(b, "This is the beginning of the conversation.", 90_000);
  // Read back, all of it is drawn.
  expect(await drawnRows(b)).toBeGreaterThan(count);
  await b.getByRole("button", { name: "Jump to the latest message" }).click();
  await expect(messages(b).getByText(`long ${count}`, { exact: true })).toBeInViewport();
  return { b, run, roomId, annToken, cyToken, ids };
}

/** How far the view stands from the end of the conversation, in pixels. */
function fromTheEnd(page: Page): Promise<number> {
  return page.locator(".messages").first().evaluate((el) => Math.round(el.scrollHeight - el.scrollTop - el.clientHeight));
}

/**
 * Sends `bodies` to the room open on `page` one after the other, as a busy room has them, but
 * never more than ten before the page has the last of them. The sync asks for at most 20
 * events of the open room an answer (the SDK's room subscription), and an answer with more
 * says "limited": the SDK then lets go of all it held of the room but those 20, the place
 * read with it (full_rooms.rs in the core), which these tests are not about. On a busy
 * machine the page's syncs came seconds apart, and of 150 messages sent at once three answers
 * were limited (2026-12-03).
 */
async function sendSteadily(page: Page, token: string, roomId: string, bodies: string[]) {
  for (let at = 0; at < bodies.length; at += 10) {
    const step = bodies.slice(at, at + 10);
    for (const body of step) await sendRaw(token, roomId, { msgtype: "m.text", body });
    await expect(messages(page).getByText(step.at(-1)!, { exact: true })).toBeAttached({ timeout: 30_000 });
  }
}

/** `count` bodies, `body(n)` for each `n` from `from` on. */
function numbered(count: number, body: (n: number) => string, from = 1): string[] {
  return Array.from({ length: count }, (_, at) => body(from + at));
}

test("a long conversation keeps only its last rows on the page once the reader is back at its end", async ({ browser }) => {
  test.setTimeout(LONG_ROOM_TIME);
  const { b } = await readLongRoom(browser, 250);
  // Back at the end, what was read further up is let go of at once: the last rows are drawn,
  // and above them the way to have more drawn.
  await expect.poll(() => drawnRows(b)).toBeLessThanOrEqual(AT_MOST_DRAWN);
  expect(await drawnRows(b)).toBeGreaterThanOrEqual(60);
  await expect(messages(b).getByText("long 1", { exact: true })).toHaveCount(0);
  await expect(b.getByText("This is the beginning of the conversation.")).toHaveCount(0);
  await expect(messages(b).getByRole("button", { name: "Show earlier messages" })).toHaveCount(1);
  expect(await fromTheEnd(b)).toBeLessThan(2);
  // The page is lighter by as much: fewer than a fifth of the elements it had.
  expect(await messages(b).evaluate((list) => list.getElementsByTagName("*").length)).toBeLessThan(5000);
});

test("scrolling up across the top of what is drawn moves what is read by the scroll alone", async ({ browser }) => {
  test.setTimeout(LONG_ROOM_TIME);
  const { b } = await readLongRoom(browser, 250);
  await expect.poll(() => drawnRows(b)).toBeLessThanOrEqual(AT_MOST_DRAWN);
  // Away from the end by the wheel, as a reader leaves it; then up by small steps, a frame
  // each (a touchpad), to the very top of the conversation: at every frame, the row that was
  // read has moved down by what the view moved up, and nothing else, whatever was drawn above
  // it in between. (No more is loaded meanwhile: all of it was, at the start.)
  await wheelUpFromEnd(b, 600);
  const steps = await b
    .locator(".messages")
    .first()
    .evaluate(
      (el) =>
        new Promise<{ jumps: string[]; frames: number; grew: number }>((done) => {
          const jumps: string[] = [];
          const rows = () => el.querySelectorAll(":scope > .timeline > ol > li[data-item]");
          let seen: { row: Element; top: number; by: number } | undefined;
          let frames = 0;
          let grew = 0;
          let drawn = rows().length;
          const frame = () => {
            if (seen) {
              const off = seen.row.getBoundingClientRect().top - (seen.top + seen.by);
              if (!seen.row.isConnected || Math.abs(off) > 1) jumps.push(`frame ${frames}: ${off.toFixed(1)}`);
            }
            const now = rows().length;
            if (now > drawn) grew++;
            drawn = now;
            const line = el.getBoundingClientRect().top + 200;
            const row = [...rows()].find((r) => r.getBoundingClientRect().bottom > line);
            const top = row?.getBoundingClientRect().top ?? 0;
            const was = el.scrollTop;
            el.scrollBy({ top: -30, behavior: "instant" });
            seen = row && { row, top, by: was - el.scrollTop };
            // (At the top, until all is drawn: what is drawn last comes a moment later.)
            if ((el.scrollTop === 0 && !el.querySelector("li.earlier")) || ++frames > 3000) return done({ jumps, frames, grew });
            requestAnimationFrame(frame);
          };
          requestAnimationFrame(frame);
        }),
    );
  console.log(`up by small steps: ${steps.frames} frames, drawn more ${steps.grew} times`);
  expect(steps.jumps).toEqual([]);
  expect(steps.grew).toBeGreaterThanOrEqual(3);
  await expect(b.getByText("This is the beginning of the conversation.")).toBeInViewport();
  await expect(messages(b).getByText("long 1", { exact: true })).toBeVisible();
});

test("a message above what is drawn is gone to from a search and from what is pinned", async ({ browser }) => {
  test.setTimeout(LONG_ROOM_TIME);
  const { b, roomId, annToken, ids } = await readLongRoom(browser, 250, {
    21: "the cobalt came in on Tuesday",
    41: "the kiln rules are on the door",
  });
  await expect.poll(() => drawnRows(b)).toBeLessThanOrEqual(AT_MOST_DRAWN);
  const cobalt = messages(b).getByRole("listitem").filter({ has: b.locator(".text", { hasText: "the cobalt came in on Tuesday" }) });
  const rules = messages(b).getByRole("listitem").filter({ has: b.locator(".text", { hasText: "the kiln rules are on the door" }) });
  await expect(cobalt).toHaveCount(0);
  await expect(rules).toHaveCount(0);

  // Found by searching: loaded, so gone to where it is, in the room as it goes on (not a part
  // of it opened around the message), and marked.
  await b.locator(".room > header").getByRole("button", { name: "Search", exact: true }).click();
  const search = b.getByRole("complementary", { name: "Search" });
  await search.getByRole("searchbox").fill("cobalt tuesday");
  const hits = search.getByRole("list", { name: "Results" }).getByRole("listitem");
  await expect(hits).toHaveCount(1);
  await hits.getByRole("button").click();
  await expect(cobalt).toBeInViewport();
  await expect(cobalt).toHaveClass(/found/);
  await expect(b.getByText("You are looking at older messages.")).toHaveCount(0);
  await expect(composer(b)).toBeEnabled();
  await expect(messages(b).getByText("long 250", { exact: true })).toBeAttached();
  await search.getByRole("button", { name: "Close" }).click();

  // Back at the end, it is let go of again.
  await b.getByRole("button", { name: "Jump to the latest message" }).click();
  await expect(messages(b).getByText("long 250", { exact: true })).toBeInViewport();
  await expect.poll(() => drawnRows(b)).toBeLessThanOrEqual(AT_MOST_DRAWN);
  await expect(cobalt).toHaveCount(0);

  // Pinned: the list of what is pinned leads to it the same way.
  const pin = await fetch(`${LAB}/_matrix/client/v3/rooms/${encodeURIComponent(roomId)}/state/m.room.pinned_events/`, {
    method: "PUT",
    headers: { authorization: `Bearer ${annToken}`, "content-type": "application/json" },
    body: JSON.stringify({ pinned: [ids[41]] }),
  });
  expect(pin.ok, `m.room.pinned_events: ${pin.status}`).toBe(true);
  // (What is pinned is asked again as a message comes.)
  await sendRaw(annToken, roomId, { msgtype: "m.text", body: "pinned the rules" });
  await expect(messages(b).getByText("pinned the rules")).toBeInViewport();
  await b.locator(".room > header").getByRole("button", { name: "1 pinned message" }).click();
  const pinned = b.getByRole("complementary", { name: "Pinned messages" });
  await pinned.getByRole("button", { name: /the kiln rules are on the door/ }).click();
  await expect(rules).toBeInViewport();
  await expect(rules).toHaveClass(/found/);
  await expect(b.getByText("You are looking at older messages.")).toHaveCount(0);
});

test("the way to the first unread message leads above what is drawn", async ({ browser }) => {
  test.setTimeout(150_000);
  const run = runId();
  const bas = await register(`baw${run}`);
  const uma = await register(`uaw${run}`);
  const token = await apiToken(bas);
  const roomId = await createPlainRoom(token, `Open ${run}`, [uma]);
  await joinRoom(await apiToken(uma), roomId);
  const u = await openPage(browser);
  await signIn(u, uma);
  await attention(u, true);
  await row(u, `Open ${run}`).click();
  await sendRaw(token, roomId, { msgtype: "m.text", body: "read before the night" });
  await expect(messages(u).getByText("read before the night")).toBeInViewport();

  // The page goes out of sight with the conversation open, and a hundred and fifty messages
  // come: more than are drawn at its end.
  const seen = (visible: boolean) =>
    u.evaluate((visible) => {
      Object.defineProperty(document, "visibilityState", { value: visible ? "visible" : "hidden", configurable: true });
      Object.defineProperty(document, "hasFocus", { value: () => visible, configurable: true });
      document.dispatchEvent(new Event("visibilitychange"));
    }, visible);
  await seen(false);
  await sendSteadily(u, token, roomId, numbered(150, (n) => `night ${n} of many`));
  await expect.poll(() => drawnRows(u)).toBeLessThanOrEqual(AT_MOST_DRAWN);

  // Back, the line under what was read last is loaded but not drawn, far above: the button
  // leads up to it all the same.
  await seen(true);
  const line = messages(u).locator("li.divider.unread");
  await expect(line).toHaveCount(0);
  const jump = u.getByRole("button", { name: /Jump to first unread/ });
  await jump.click();
  await expect(line).toBeInViewport();
  await expect(messages(u).getByText("night 1 of many", { exact: true })).toBeInViewport();
  await expect(line.locator("xpath=preceding-sibling::li[1]")).toContainText("read before the night");
  await expect(line.locator("xpath=following-sibling::li[1]")).toContainText("night 1 of many");
  await expect(jump).toHaveCount(0);
  await expect(u.getByRole("button", { name: "Jump to the latest message" })).toBeVisible();
});

test("more of a long conversation is drawn by the keys, for whoever reads it without scrolling", async ({ browser }) => {
  test.setTimeout(LONG_ROOM_TIME);
  const { b } = await readLongRoom(browser, 250);
  await expect.poll(() => drawnRows(b)).toBeLessThanOrEqual(AT_MOST_DRAWN);
  const earlier = messages(b).getByRole("button", { name: "Show earlier messages" });
  /** The number of the first message drawn ("long N"). */
  const firstDrawn = () =>
    messages(b).evaluate((list) => Number(/long (\d+)/.exec(list.querySelector(":scope > li.message")?.textContent ?? "")?.[1]));
  /** What has the focus: the row of the conversation it is in, and its message's number. */
  const focused = () =>
    b.evaluate(() => {
      const at = document.activeElement;
      const row = at?.closest("ol[aria-label='Messages'] > li[data-item]");
      return { row: row === at ? "row" : row ? "in a row" : (at?.tagName ?? ""), n: Number(/long (\d+)/.exec(row?.textContent ?? "")?.[1]) };
    });

  // The button, reached and pressed by the keys: more is drawn above, and the focus goes to the
  // first row it drew, in sight, from where to read on. (Reaching it scrolls the view up to it,
  // which has more drawn by itself already.)
  const before = await firstDrawn();
  await earlier.focus();
  await expect(earlier).toBeFocused();
  await b.keyboard.press("Enter");
  await expect.poll(firstDrawn).toBeLessThanOrEqual(before - 40);
  await expect.poll(async () => (await focused()).row).toBe("row");
  const brought = (await focused()).n;
  expect(brought).toBeLessThanOrEqual(before - 40);
  await expect(messages(b).getByText(`long ${brought}`, { exact: true })).toBeInViewport();
  expect(await fromTheEnd(b)).toBeGreaterThan(1000);

  // Focus that comes into one of the first rows drawn by the keys (from the button down to
  // the name over the first message) has more drawn above it, and stays in sight.
  const top = await firstDrawn();
  await earlier.focus();
  await b.keyboard.press("Tab");
  await expect.poll(async () => (await focused()).row).toBe("in a row");
  await expect.poll(firstDrawn).toBeLessThanOrEqual(top - 40);
  await expect(b.locator(":focus")).toBeInViewport();

  // And pressed until there is no more: the whole conversation, to its beginning. (Where the
  // button goes as the view reaches the top, the focus is on the first row, not lost.)
  for (let n = 0; n < 10 && (await earlier.count()) > 0; n++) {
    await earlier.focus();
    if ((await earlier.count()) > 0) await b.keyboard.press(" ");
    await expect.poll(async () => (await focused()).row).toBe("row");
  }
  await expect(earlier).toHaveCount(0);
  await expect(messages(b).getByText("long 1", { exact: true })).toBeAttached();
  await expect(b.getByText("This is the beginning of the conversation.")).toBeAttached();
});

test("a long conversation open at its end follows what comes, and only its last rows are drawn", async ({ browser }) => {
  test.setTimeout(150_000);
  const run = runId();
  const ann = await register(`ann${run}`);
  const ben = await register(`ben${run}`);
  const annToken = await apiToken(ann);
  const roomId = await createPlainRoom(annToken, `Busy ${run}`, [ben]);
  await joinRoom(await apiToken(ben), roomId);
  const b = await openPage(browser);
  await signIn(b, ben);
  await row(b, `Busy ${run}`).click();
  await sendRaw(annToken, roomId, { msgtype: "m.text", body: "the first word" });
  await expect(messages(b).getByText("the first word")).toBeInViewport();
  // Two hundred messages, one after the other, as a busy room has them: each followed, the
  // reader kept at the end, and what was drawn above let go of as they come.
  let most = 0;
  for (let n = 25; n <= 200; n += 25) {
    await sendSteadily(b, annToken, roomId, numbered(25, (m) => `busy ${m}`, n - 24));
    await expect(messages(b).getByText(`busy ${n}`, { exact: true })).toBeInViewport();
    await expect.poll(() => fromTheEnd(b)).toBeLessThan(2);
    most = Math.max(most, await drawnRows(b));
  }
  expect(most).toBeLessThanOrEqual(AT_MOST_DRAWN);
  await expect(messages(b).getByText("the first word")).toHaveCount(0);
  await expect(b.getByRole("button", { name: "Jump to the latest message" })).toHaveCount(0);
  // Up a little and back by the wheel a moment later: still at the end, still followed.
  await wheelUpFromEnd(b, 400);
  await b.waitForTimeout(500);
  await b.mouse.wheel(0, 5000);
  await expect.poll(() => fromTheEnd(b)).toBeLessThan(2);
  await sendRaw(annToken, roomId, { msgtype: "m.text", body: "after the wheel" });
  await expect(messages(b).getByText("after the wheel")).toBeInViewport();
  await expect.poll(() => fromTheEnd(b)).toBeLessThan(2);
});

test("what is drawn is not let go of while the reader is further up", async ({ browser }) => {
  test.setTimeout(150_000);
  const run = runId();
  const ann = await register(`ann${run}`);
  const ben = await register(`ben${run}`);
  const annToken = await apiToken(ann);
  const roomId = await createPlainRoom(annToken, `Busy ${run}`, [ben]);
  await joinRoom(await apiToken(ben), roomId);
  for (let n = 1; n <= 40; n++) await sendRaw(annToken, roomId, { msgtype: "m.text", body: `before ${n}` });
  const b = await openPage(browser);
  await signIn(b, ben);
  await row(b, `Busy ${run}`).click();
  await expect(messages(b).getByText("before 40", { exact: true })).toBeInViewport();
  // He has read it all before, so that all of it is loaded: what is drawn is what this is
  // about, not what is loaded. (Opened, the room had what filled the view and a little more;
  // five hundred up from the end did not always reach where older messages are asked for, and
  // then "before 1" and "before 2" never came: 188 rows, in one run of two, 2026-12-08.)
  await b.locator(".messages").hover();
  await readUpTo(b, "This is the beginning of the conversation.", 30_000);
  // Back at the end. (Not by the button to the latest: once the reading up left the view near
  // the end, where that button is not offered, 2026-12-08.)
  await b.locator(".messages").first().evaluate((el) => el.scrollTo({ top: el.scrollHeight }));
  await expect(messages(b).getByText("before 40", { exact: true })).toBeInViewport();
  await standsStill(b);
  // He goes up a little and reads there while a hundred and fifty messages come below.
  await wheelUpFromEnd(b, 500);
  // (The row in the middle of the view.)
  const middle = await b
    .locator(".messages")
    .first()
    .evaluate((el) => {
      const view = el.getBoundingClientRect();
      const at = (view.top + view.bottom) / 2;
      return [...el.querySelectorAll<HTMLElement>(":scope > .timeline > ol > li[data-item]")].find((r) => r.getBoundingClientRect().bottom > at)!.dataset.item!;
    });
  const reading = messages(b).locator(`:scope > li[data-item="${middle}"]`);
  await expect(reading).toBeInViewport();
  const was = (await reading.boundingBox())!.y;
  await sendSteadily(b, annToken, roomId, numbered(150, (n) => `below ${n}`));
  // All of it drawn still, and what is read where it was.
  expect(await drawnRows(b)).toBeGreaterThan(190);
  await expect(messages(b).getByText("before 1", { exact: true })).toBeAttached();
  expect(Math.abs((await reading.boundingBox())!.y - was)).toBeLessThan(2);
  // Back at the end by the button: then it goes.
  await b.getByRole("button", { name: "Jump to the latest message" }).click();
  await expect(messages(b).getByText("below 150", { exact: true })).toBeInViewport();
  await expect.poll(() => drawnRows(b)).toBeLessThanOrEqual(AT_MOST_DRAWN);
  await expect(messages(b).getByText("before 1", { exact: true })).toHaveCount(0);
});

/**
 * A conversation of two, 120 messages long, that Ann read on this page the evening before
 * and then left for other rooms. In the night Ben wrote, and Ann answered from another
 * device of hers, both between two answers of the page's sync. By then the conversation is a
 * room of the list like any other: one left for another is still delivered in full for ten
 * minutes, and only the three read last (full_rooms.rs), and a night is longer than that.
 * (Here it is four rooms read after it, as ten minutes are not waited out.) The list asks for
 * each room's newest message alone: the answer brings Ann's and says that more came before
 * it, and the SDK lets go of all it held of the room but that message. Back in the
 * conversation, the lab asaroton sends nothing more of it (the sync had delivered it in full
 * before, as the open conversation), and it shows Ann's message alone until older ones are
 * loaded; Synapse sends the latest twenty again. Either way, older messages are asked for (by
 * the view where it is short, by the reader going up where it is not); each such load of this
 * room has `wrong` done to it.
 */
async function cutBack(browser: Browser, wrong: (route: Route) => Promise<void>) {
  const run = runId();
  const ann = await register(`ann${run}`);
  const ben = await register(`ben${run}`);
  const elsewhere = await apiToken(ann);
  const benToken = await apiToken(ben);
  const roomId = await createEncryptedRoom(elsewhere, `Two ${run}`, [ben]);
  await joinRoom(benToken, roomId);
  for (let n = 1; n <= 120; n++) await sendRaw(n % 2 ? benToken : elsewhere, roomId, { msgtype: "m.text", body: `earlier ${n}` });
  const others = ["Aside", "Errand", "Notes", "Shop"].map((name) => `${name} ${run}`);
  for (const other of others) await createPlainRoom(elsewhere, other);
  const a = await openPage(browser);
  await signIn(a, ann);
  await row(a, `Two ${run}`).click();
  await expect(messages(a).getByText("earlier 120", { exact: true })).toBeVisible();
  await expect(messages(a).getByText("earlier 105", { exact: true })).toBeAttached({ timeout: 30_000 });
  for (const other of others) await openRow(a, other);
  // The next request of the list's sync (not the one for keys beside it) that no longer asks
  // for the conversation in full waits until both are there for a sync: its answer would
  // otherwise come between them now and then. (While it is still asked for in full, the night
  // comes to it whole, and nothing here is cut back.) Written is not yet there: the lab
  // asaroton tells syncs of an event only once every write before it is done, anyone's, and
  // with other tests writing beside this one it answered with Ben's message alone (and not
  // "limited") once in some sixteen runs, and with Ann's in the next answer.
  let release = () => {};
  const held = new Promise<void>((done) => (release = done));
  let waiting = false;
  await a.context().route(/\/sync(\?|$)/, async (route) => {
    const asked = route.request().postData();
    if (asked?.includes('"room-list"') && !(roomId in ((JSON.parse(asked) as { room_subscriptions?: object }).room_subscriptions ?? {}))) {
      waiting = true;
      await held;
    }
    await route.continue();
  });
  await expect.poll(() => waiting, { message: "the list's sync no longer asks for the conversation in full" }).toBe(true);
  await sendRaw(benToken, roomId, { msgtype: "m.text", body: "ben in the night" });
  await sendRaw(elsewhere, roomId, { msgtype: "m.text", body: "ann's answer from elsewhere" });
  await expect.poll(() => newestForSync(elsewhere, roomId), { message: "both there for a sync" }).toBe("ann's answer from elsewhere");
  release();
  await expect(row(a, `Two ${run}`)).toContainText("ann's answer from elsewhere");
  // (Of this room only: the other one may load its own.)
  const ours = roomId.split(":")[0]!.slice(1);
  await a.context().route(/\/messages\?/, (route) => {
    const address = route.request().url();
    return address.includes(ours) && address.includes("dir=b") ? wrong(route) : route.continue();
  });
  await row(a, `Two ${run}`).click();
  await expect(messages(a).getByText("ann's answer from elsewhere")).toBeVisible();
  await a.locator(".messages").hover();
  return a;
}

/** The words of the newest message in `roomId` as a sync of `token`'s would tell them now. */
async function newestForSync(token: string, roomId: string): Promise<string | undefined> {
  // Synapse can reuse an initial sync for an identical filter. Poll the current room
  // state by varying an excluded room, as the iOS lab does for its sync checks.
  const filter = {
    room: { rooms: [roomId], not_rooms: [`!${runId()}:nowhere.invalid`], timeline: { limit: 1 } },
    presence: { not_types: ["*"] },
    account_data: { not_types: ["*"] },
  };
  const answer = await fetch(`${LAB}/_matrix/client/v3/sync?timeout=0&filter=${encodeURIComponent(JSON.stringify(filter))}`, {
    headers: { Authorization: `Bearer ${token}` },
  });
  expect(answer.ok, `sync: ${answer.status}`).toBe(true);
  type Answer = { rooms?: { join?: Record<string, { timeline?: { events?: { content?: { body?: string } }[] } }> } };
  return ((await answer.json()) as Answer).rooms?.join?.[roomId]?.timeline?.events?.at(-1)?.content?.body;
}

/**
 * Goes up from the end of the conversation by the wheel, as a reader does, until the view
 * stands `by` pixels from the end. (In WebKit a turn of the wheel in the very moment the
 * conversation is drawn anew can come to nothing: WebKit scrolls on a thread of its own and
 * tells the page afterwards, and the page, seeing the view still at the end, puts it there
 * again. Seen against both lab servers on the Mac, the message just said coming back from
 * the server in that moment. The reader turns the wheel once more.)
 */
async function wheelUpFromEnd(page: Page, by: number) {
  const scroller = page.locator(".messages").first();
  await scroller.hover();
  const fromEnd = () => scroller.evaluate((el) => Math.round(el.scrollHeight - el.scrollTop - el.clientHeight));
  await expect(async () => {
    if ((await fromEnd()) < by - 100) await page.mouse.wheel(0, -by);
    await expect.poll(fromEnd, { timeout: 1000 }).toBeGreaterThanOrEqual(by - 100);
  }).toPass({ timeout: 10_000 });
}

/**
 * Waits until the conversation's view stands still, and what is in it as well: the same at
 * `reads` looks a tenth of a second apart. (WebKit scrolls on a thread of its own and tells the
 * page afterwards, a turn of the wheel taking a moment of its own: a turn can be heard of after
 * the test has gone on.)
 */
async function standsStill(page: Page, reads = 2) {
  const scroller = page.locator(".messages").first();
  const seen: string[] = [];
  await expect
    .poll(
      async () => {
        seen.push(await scroller.evaluate((el) => `${el.scrollTop} ${el.scrollHeight}`));
        return seen.length >= reads && seen.slice(-reads).every((one) => one === seen.at(-1));
      },
      { intervals: [100] },
    )
    .toBe(true);
}

/** Goes up the conversation, as a reader does, until what `asked` counts has happened. */
async function goingUpUntil(page: Page, asked: () => number) {
  await expect
    .poll(async () => {
      await page.mouse.wheel(0, -20_000);
      return asked();
    })
    .toBeGreaterThan(0);
}

/** Goes up the conversation, as a reader does, until `text` is among the messages. */
async function readUpTo(page: Page, text: string, timeout: number) {
  await expect(async () => {
    await page.mouse.wheel(0, -20_000);
    await expect(messages(page).getByText(text, { exact: true })).toBeAttached({ timeout: 1000 });
  }).toPass({ timeout });
}

// A regression showed only the newest message in a conversation, as if it had just begun, until the page was loaded again. Where
// its loads of older messages failed, the view did not ask again until something else drew
// it anew, which in a quiet room nothing did.
test("a conversation that a gap in the sync cut back loads the rest again after loads that failed", async ({ browser }) => {
  test.setTimeout(150_000);
  // How many loads get through to the server; the others fail as if it were away.
  let through = 0;
  let failed = 0;
  const a = await cutBack(browser, async (route) => {
    if (through > 0) {
      through -= 1;
      return route.continue();
    }
    failed += 1;
    await route.fulfill({ status: 502, contentType: "text/html", body: "<html>Bad Gateway</html>" });
  });
  await goingUpUntil(a, () => failed);
  // Said where the older messages would be, until they come.
  const notice = historyLine(a).getByRole("status").filter({ hasText: "Older messages could not be loaded." });
  await expect(notice).toBeVisible();
  await expect(messages(a).getByText("earlier 95", { exact: true })).toHaveCount(0);
  // The server is back after a while; the conversation asks again by itself.
  await a.waitForTimeout(8000);
  through = Infinity;
  await readUpTo(a, "earlier 95", 30_000);
  through = 0;
  await expect(messages(a).getByText("ben in the night")).toBeAttached();
  // Further up, the next load fails once more; asked again at once from the line, it comes.
  failed = 0;
  await goingUpUntil(a, () => failed);
  await expect(notice).toBeVisible();
  // (Once the view stands still: a scroll near the top asks again by itself. In WebKit word
  // of the last turn of the wheel came after the line, the loads let through by then: the
  // line and its button went before the button was pressed, and the press waited for good.)
  await standsStill(a);
  through = Infinity;
  await historyLine(a).getByRole("button", { name: "Try again" }).click();
  await expect(notice).toHaveCount(0);
  // And on up to the beginning, as a reader goes.
  await readUpTo(a, "earlier 1", 30_000);
});

// And where a load was never answered (a connection that died unnoticed, as when a laptop
// sleeps), the view waited for it for good, and asked for nothing more.
test("a conversation that a gap in the sync cut back loads the rest again after a load that was never answered", async ({ browser }) => {
  test.setTimeout(150_000);
  let unanswered = 0;
  const a = await cutBack(browser, async (route) => {
    if (unanswered > 0) return route.continue();
    unanswered += 1; // and that is all that happens to it
  });
  await goingUpUntil(a, () => unanswered);
  await expect(messages(a).getByText("earlier 95", { exact: true })).toHaveCount(0);
  // Given up after a while, and asked again.
  await readUpTo(a, "earlier 95", 75_000);
  await expect(messages(a).getByText("ben in the night")).toBeAttached();
});

test("files dropped on a conversation are laid ready to send", async ({ browser }) => {
  const ann = await register(`ann${runId()}`);
  const a = await openPage(browser);
  await signIn(a, ann);
  await startNew(a, "New room");
  await a.getByLabel("Room name").fill("Kiln");
  await a.getByRole("button", { name: "Create room" }).click();
  await expect(composer(a)).toBeEnabled();

  // What a drag of two files from the desktop does, step by step, over the messages.
  const drag = (kind: string) =>
    a.locator(".messages").evaluate((over, kind) => {
      const carried = new DataTransfer();
      carried.items.add(new File(["glaze notes"], "notes.txt", { type: "text/plain" }));
      carried.items.add(new File(["more"], "more.txt", { type: "text/plain" }));
      over.dispatchEvent(new DragEvent(kind, { bubbles: true, cancelable: true, dataTransfer: carried }));
    }, kind);
  await drag("dragenter");
  await drag("dragover");
  // While they hover, the conversation says what dropping will do.
  await expect(a.locator(".room.dropping")).toHaveCount(1);
  expect(await a.locator(".room").evaluate((room) => getComputedStyle(room, "::after").content)).toContain("Drop the files here");
  await drag("drop");
  await expect(a.locator(".room.dropping")).toHaveCount(0);
  const ready = a.getByRole("list", { name: "Files to send" });
  await expect(ready.getByRole("listitem")).toHaveCount(2);
  // Sent with a few words, like files that were picked.
  await composer(a).fill("from the desktop");
  await composer(a).press("Enter");
  await expect(messages(a).getByText("notes.txt")).toBeVisible();
  await expect(messages(a).getByText("more.txt")).toBeVisible();
  // Something dragged that is no file (a piece of text) is none of this.
  await a.locator(".messages").evaluate((over) => {
    const carried = new DataTransfer();
    carried.setData("text/plain", "just words");
    over.dispatchEvent(new DragEvent("dragenter", { bubbles: true, cancelable: true, dataTransfer: carried }));
  });
  await expect(a.locator(".room.dropping")).toHaveCount(0);
});

// Every control that switches between things, pressed in another language than the tests
// are written in: what it switches to must not hang on what it is called. (A tab that was
// told apart by its English name once had no way back in Dutch.)
for (const [code, locale] of [
  ["nl", "nl-NL"],
  ["es", "es-ES"],
] as const) {
  test(`every tab switches, there and back, in ${code}`, async ({ browser }) => {
    const words = JSON.parse(readFileSync(resolve(import.meta.dirname, `../src/i18n/${code}.json`), "utf8")) as Record<string, string>;
    const L = (english: string) => words[english] ?? english;
    const ann = await register(`ann${runId()}`);
    const a = await (await browser.newContext({ locale, reducedMotion: "reduce" })).newPage();
    a.on("pageerror", (error) => pageErrors.push(error.message));
    opened.push(a);
    // GIFs without Giphy: a key, and answers of our own.
    await a.addInitScript(() => localStorage.setItem("smaltino.giphy-key", "test-key"));
    const cors = { "access-control-allow-origin": "*" };
    await a.context().route(/^https:\/\/api\.giphy\.com\//, (route) => route.fulfill({ headers: cors, json: { data: [] } }));

    /** Presses each tab of a set in turn and back again: after each press that one, and only that one, is chosen. */
    async function walk(tabs: Locator, what: string) {
      const n = await tabs.count();
      expect(n, `${what}: more than one tab`).toBeGreaterThan(1);
      const order = [...Array(n).keys(), ...[...Array(n - 1).keys()].reverse()];
      for (const i of order) {
        await tabs.nth(i).click();
        const chosen = await tabs.evaluateAll((all) => all.map((tab) => tab.getAttribute("aria-selected") === "true"));
        expect(chosen, `${what}: after pressing tab ${i}`).toEqual(order.slice(0, n).map((k) => k === i));
      }
    }

    await openSignInForm(a, L("Server"));
    await a.getByLabel(L("Server")).fill(LAB);
    await a.getByLabel(L("Username")).fill(ann.name);
    await a.getByLabel(L("Password")).fill(ann.password);
    await a.getByRole("button", { name: L("Sign in") }).click();
    await expect(a.getByRole("navigation", { name: L("Rooms") })).toBeVisible();

    // What the list's "+" starts, and a new room.
    await a.getByRole("button", { name: L("New chat, room or space") }).click();
    for (const what of ["Chat with someone", "New room", "New space", "Join a room"]) {
      await expect(a.getByRole("menuitem", { name: L(what) })).toBeVisible();
    }
    await a.getByRole("menuitem", { name: L("New room") }).click();
    await a.getByLabel(L("Room name")).fill("Oven");
    await a.getByRole("button", { name: L("Create room") }).click();
    await expect(a.getByRole("textbox", { name: L("Message") })).toBeEnabled();

    // The translated choice and its six menu entries fit even in a 224 px sidebar.
    const sidebar = a.locator(".sidebar");
    const edge = sidebar.getByRole("separator", { name: L("Width of the list") });
    await edge.press("Home");
    const bounds = (await sidebar.boundingBox())!;
    const filter = filterButton(a);
    await expect(filter).toHaveAccessibleName(L("All conversations"));
    const buttonBox = (await filter.boundingBox())!;
    expect(buttonBox.x + buttonBox.width).toBeLessThanOrEqual(bounds.x + bounds.width);
    expect(buttonBox.height).toBe(40);
    await filter.click();
    const filterMenu = a.getByRole("menu", { name: L("Conversation filters") });
    await expect(filterMenu.getByRole("menuitemradio")).toHaveText(conversationFilters.map(L));
    for (const label of await filterMenu.locator(".list-row-headline").all()) {
      await expect(label).toBeInViewport({ ratio: 1 });
      expect(await label.evaluate((node) => node.scrollWidth <= node.clientWidth)).toBe(true);
    }
    if (process.env.SMALTINO_FILTER_SCREENSHOTS) await a.screenshot({ path: `${process.env.SMALTINO_FILTER_SCREENSHOTS}/narrow-menu-${code}.png` });
    await filterMenu.getByRole("menuitemradio", { name: L("Rooms") }).click();
    await expect(filter).toHaveAccessibleName(L("Rooms"));
    await expect(a.getByRole("region", { name: L("Conversations") })).toBeVisible();
    await edge.press("Enter");

    // The account: its four tabs, each with what belongs to it.
    await a.getByTitle(L("Account"), { exact: true }).click();
    const account = a.getByRole("dialog");
    await walk(account.getByRole("tab"), "account");
    for (const [i, name] of ["Profile", "Settings", "Security", "Devices"].entries()) {
      await account.getByRole("tab").nth(i).click();
      await expect(account.getByRole("tabpanel", { name: L(name) })).toBeVisible();
    }
    await account.getByRole("button", { name: L("Close") }).click();

    // Emoji, GIFs and stickers: from one to the other and back.
    await a.getByRole("button", { name: L("Emoji"), exact: true }).click();
    await walk(a.getByRole("dialog").getByRole("tablist", { name: L("Emoji, GIFs and stickers") }).getByRole("tab"), "emoji, GIFs and stickers");
    await a.keyboard.press("Escape");

    // The groups of emoji.
    await a.getByRole("button", { name: L("Emoji"), exact: true }).click();
    const groups = a.getByRole("tablist", { name: L("Groups of emoji") }).getByRole("tab");
    await expect(groups.first()).toBeVisible();
    await walk(groups, "emoji");
  });
}

test("a call going on in a room shows on the room and in it", async ({ browser }) => {
  const run = runId();
  const ann = await register(`ann${run}`);
  const ben = await register(`ben${run}`);
  const token = await apiToken(ann);
  const room = await createEncryptedRoom(token, "Firing", [ben]);
  const b = await openPage(browser);
  await signIn(b, ben);
  await expandSection(b, "Invites");
  await row(b, /Firing/).click();
  await b.getByRole("button", { name: "Accept", exact: true }).click();
  await expect(composer(b)).toBeEnabled();
  await expect(b.locator(".call-bar")).toHaveCount(0);

  // Ann joins the room's call the way a call app does: an event of her own in the
  // room's state that says so, for her device.
  const who = await (await fetch(`${LAB}/_matrix/client/v3/account/whoami`, { headers: { Authorization: `Bearer ${token}` } })).json();
  const hers = `${LAB}/_matrix/client/v3/rooms/${encodeURIComponent(room)}/state/org.matrix.msc3401.call.member/${encodeURIComponent(`_${ann.userId}_${who.device_id}`)}`;
  const put = async (content: unknown) => {
    const answer = await fetch(hers, { method: "PUT", headers: { "Content-Type": "application/json", Authorization: `Bearer ${token}` }, body: JSON.stringify(content) });
    expect(answer.ok, String(answer.status)).toBe(true);
  };
  await put({
    application: "m.call",
    call_id: "",
    scope: "m.room",
    device_id: who.device_id,
    expires: 3_600_000,
    focus_active: { type: "livekit", focus_selection: "oldest_membership" },
    foci_preferred: [{ type: "livekit", livekit_service_url: "https://sfu.example", livekit_alias: room }],
  });
  await expect(b.locator(".call-bar .banner-text")).toHaveText(`${ann.name} is in a call here.`);
  await expect(row(b, /Firing/).getByRole("img", { name: "A call is going on" })).toBeVisible();

  // She leaves it, and nothing says there is a call any more.
  await put({});
  await expect(b.locator(".call-bar")).toHaveCount(0);
  await expect(row(b, /Firing/).getByRole("img", { name: "A call is going on" })).toHaveCount(0);
});

// The word that someone started a call says how the call stands, as it goes on: while it is
// on, who started it, with the way into it; once it is over, that it ended and how long it
// lasted; a ring nobody answered, missed. Before, it said for ever that someone started a
// call, and nothing that it had stopped. Ann's calls are made
// the way a call app keeps them, by an event in the room's state for her device, with no
// SFU: so on any homeserver. Ben's own, joined from the word, is a real one, which a
// homeserver without an SFU ends at once. (In a room where anyone may be in its call: where
// only who runs it may, his join is refused.)
test("the word of a call says how the call stands, and leads into it", async ({ browser }) => {
  const run = runId();
  const ann = await register(`wordann${run}`);
  const ben = await register(`wordben${run}`);
  const token = await apiToken(ann);
  const made = await fetch(`${LAB}/_matrix/client/v3/createRoom`, {
    method: "POST",
    headers: { authorization: `Bearer ${token}`, "content-type": "application/json" },
    body: JSON.stringify({
      name: "Bell",
      preset: "private_chat",
      invite: [ben.userId],
      power_level_content_override: { events: { "org.matrix.msc3401.call.member": 0 } },
    }),
  });
  expect(made.ok, String(made.status)).toBe(true);
  const room = ((await made.json()) as { room_id: string }).room_id;
  const b = await openPage(browser);
  await signIn(b, ben);
  await expandSection(b, "Invites");
  await row(b, /Bell/).click();
  await b.getByRole("button", { name: "Accept", exact: true }).click();
  await expect(composer(b)).toBeEnabled();

  const who = await (await fetch(`${LAB}/_matrix/client/v3/account/whoami`, { headers: { Authorization: `Bearer ${token}` } })).json();
  const inCall = async (joined: boolean) =>
    sendState(
      token,
      room,
      "org.matrix.msc3401.call.member",
      `_${ann.userId}_${who.device_id}`,
      joined
        ? {
            application: "m.call",
            call_id: "",
            scope: "m.room",
            device_id: who.device_id,
            expires: 3_600_000,
            focus_active: { type: "livekit", focus_selection: "oldest_membership" },
            foci_preferred: [{ type: "livekit", livekit_service_url: "https://sfu.example", livekit_alias: room }],
          }
        : {},
    );
  // The word that a call started (MSC4075), as a call app sends it once it is in the call.
  const tell = async (kind: "ring" | "notification") => {
    const path = `${LAB}/_matrix/client/v3/rooms/${encodeURIComponent(room)}/send/org.matrix.msc4075.rtc.notification/word-${runId()}`;
    const content = { "m.mentions": { room: true }, notification_type: kind, "m.call.intent": "audio", sender_ts: Date.now(), lifetime: 30_000 };
    const answer = await fetch(path, { method: "PUT", headers: { "Content-Type": "application/json", Authorization: `Bearer ${token}` }, body: JSON.stringify(content) });
    expect(answer.ok, String(answer.status)).toBe(true);
    return ((await answer.json()) as { event_id: string }).event_id;
  };
  const word = (eventId: string) => messages(b).locator(`.narration[data-event-id="${eventId}"]`);

  // Ann's call, told of: on, with the way into it beside its word. Over once she has left,
  // and how long it lasted said; the way into it gone.
  await inCall(true);
  const told = word(await tell("notification"));
  await expect(told).toContainText(`${ann.name} started a call`);
  await expect(told.getByRole("button", { name: "Join" })).toBeVisible();
  if (process.env.SHOTS) await b.screenshot({ path: "../.lab/shots/call-word-on.png" });
  await inCall(false);
  await expect(told).toContainText(/Call ended · \d+:\d\d/);
  await expect(told.getByRole("button", { name: "Join" })).toHaveCount(0);

  // She rings, and gives up before Ben answers: a missed call.
  await inCall(true);
  const rung = word(await tell("ring"));
  await expect(rung).toContainText(`${ann.name} started a call`);
  await expect(rung.getByRole("button", { name: "Join" })).toBeVisible();
  await inCall(false);
  await expect(rung).toContainText("Missed call");
  await expect(rung.getByRole("button", { name: "Join" })).toHaveCount(0);
  // (The call before, over still.)
  await expect(told).toContainText(/Call ended · \d+:\d\d/);
  if (process.env.SHOTS) await b.screenshot({ path: "../.lab/shots/call-word-over.png" });

  // Once more, and Ben goes in by the word: he is in the call with her (or told why not,
  // where the homeserver has no SFU), and the way in is no longer offered. He leaves it
  // again where he is in it, at once: simply left, though his SFU may not be reached yet.
  await inCall(true);
  const again = word(await tell("notification"));
  await again.getByRole("button", { name: "Join" }).click();
  const his = b.locator(".in-call-bar");
  await expect(his).toContainText(new RegExp(`In the call with ${ann.name}|The call ended`), { timeout: 30_000 });
  await expect(again.getByRole("button", { name: "Join" })).toHaveCount(0);
  if (await his.getByText(`In the call with ${ann.name}`).isVisible()) {
    await his.getByRole("button", { name: "Leave the call" }).click();
    await expect(his).toHaveCount(0);
  }
  await inCall(false);
});

/**
 * Whether the browser cannot hand a key (a CryptoKey) to a worker, as LiveKit's encryption
 * of a call's media does with each key: Playwright's WebKit on the Mac cannot, driven over
 * ssh, where the keychain whose key WebKit wraps such keys in is locked (a DataCloneError).
 * Safari can.
 */
const keysStayInPage = (page: Page) =>
  page.evaluate(async () => {
    const key = await crypto.subtle.generateKey({ name: "AES-GCM", length: 128 }, false, ["encrypt"]);
    try {
      structuredClone(key);
      return false;
    } catch {
      return true;
    }
  });
const KEYS_STAY_IN_PAGE = "Playwright's WebKit on the Mac cannot hand a call's keys to LiveKit's worker (the keychain is locked over ssh); Safari can";

// A call with sound, between two people in an encrypted conversation: begun by one, seen
// and joined by the other, each hearing the other (the browser's stand-in microphone
// beeps), which they only can if the keys for the sound reached them; and left again.
test("two people talk in a call, and hear each other", async ({ browser, browserName }) => {
  test.setTimeout(120_000);
  const run = runId();
  const ann = await register(`callann${run}`);
  const ben = await register(`callben${run}`);
  const a = await openPage(browser);
  const b = await openPage(browser);
  await recordNotifications(b);
  await signIn(a, ann);
  test.skip(browserName === "webkit" && (await keysStayInPage(a)), KEYS_STAY_IN_PAGE);
  await signIn(b, ben);
  // Ben hears of things: asked once, above his list.
  await b.getByRole("button", { name: "Turn on" }).click();
  await startNew(a, "Chat with someone");
  await a.getByLabel("Who do you want to talk to?").fill(ben.userId);
  await a.getByRole("button", { name: ben.userId }).click();
  await expandSection(b, "Invites");
  await row(b, /Invitation from/).click();
  await b.getByRole("button", { name: "Accept" }).click();
  await expect(messages(a).getByText(`${ben.name} joined`)).toBeVisible();
  await say(a, "shall we talk?");
  await expect(messages(b).getByText("shall we talk?")).toBeVisible();

  // Ann begins. A homeserver that has no SFU says so, and then there is nothing to test.
  await a.getByRole("button", { name: "Start a call" }).click();
  const hers = a.locator(".in-call-bar");
  await expect(hers).toContainText(/Nobody else is yet|The call ended/, { timeout: 30_000 });
  test.skip(await hers.getByText(/The call ended/).isVisible(), "this homeserver offers no calls");
  // Not offered twice.
  await expect(a.getByRole("button", { name: "Start a call" })).toHaveCount(0);
  // The call has the whole page: who is called, and that they are being called.
  const herScreen = a.getByRole("region", { name: "The call" });
  await expect(herScreen.getByRole("heading", { name: ben.name })).toBeVisible();
  await expect(herScreen.getByText(`Calling ${ben.name}…`)).toBeVisible();
  if (process.env.SHOTS) await a.screenshot({ path: "../.lab/shots/call-calling.png" });

  // Ben is told, in the conversation and in his list; and he is rung, as this is a
  // conversation of two: over the page, with who is calling. Answering takes him in.
  const told = b.locator(".call-bar");
  await expect(told).toContainText(`${ann.name} is in a call here.`);
  const ringing = b.getByRole("alert").filter({ hasText: `${ann.name} is calling` });
  await expect(ringing).toBeVisible({ timeout: 30_000 });
  await expect(ringing).toHaveAttribute("data-rings", "true");
  // (Ann, who called, is not rung herself.)
  await expect(a.getByRole("alert").filter({ hasText: "is calling" })).toHaveCount(0);
  await ringing.getByRole("button", { name: "Answer" }).click();
  await expect(ringing).toHaveCount(0);
  const his = b.locator(".in-call-bar");
  await expect(his).toContainText(`In the call with ${ann.name}.`, { timeout: 30_000 });
  await expect(hers).toContainText(`In the call with ${ben.name}.`);
  await expect(herScreen.getByText(`Calling ${ben.name}…`)).toHaveCount(0);

  // Each hears the other: sound that came through and could be decrypted.
  await expect(hers).toHaveAttribute("data-heard", "true", { timeout: 30_000 });
  await expect(his).toHaveAttribute("data-heard", "true", { timeout: 30_000 });
  // Both pages have a worker for the media keys while the encrypted call is in progress.
  const keyWorkers = (page: Page) => page.workers().filter((worker) => /e2ee[._-]worker/i.test(worker.url())).length;
  if (browserName === "chromium") {
    expect(keyWorkers(a)).toBeGreaterThan(0);
    expect(keyWorkers(b)).toBeGreaterThan(0);
  }
  // The sound off, the speaker of a phone as it were: what Ben says is not played.
  const played = (page: Page) => page.locator("audio[data-call]").evaluateAll((all) => all.map((one) => !(one as HTMLAudioElement).muted));
  expect(await played(a)).toContain(true);
  await hers.getByRole("button", { name: "Turn the sound off" }).click();
  await expect(hers.getByRole("button", { name: "Turn the sound on" })).toHaveAttribute("aria-pressed", "true");
  await expect.poll(() => played(a)).not.toContain(true);
  await hers.getByRole("button", { name: "Turn the sound on" }).click();
  await expect.poll(() => played(a)).toContain(true);

  // Ann turns her camera on: she sees herself, and Ben sees her, in pictures that could
  // be decrypted (one that could not has no size). Off again, and there is nothing to see.
  await hers.getByRole("button", { name: "Turn the camera on" }).click();
  const moving = (page: Page, name: string) => page.locator(".call-stage video").and(page.getByLabel(name));
  const width = (page: Page, name: string) => moving(page, name).evaluate((video: HTMLVideoElement) => video.videoWidth).catch(() => 0);
  await expect(moving(a, "Camera of You")).toBeVisible({ timeout: 30_000 });
  await expect(moving(b, `Camera of ${ann.name}`)).toBeVisible({ timeout: 30_000 });
  await expect.poll(() => width(b, `Camera of ${ann.name}`), { timeout: 30_000 }).toBeGreaterThan(0);
  await expect.poll(() => width(a, "Camera of You")).toBeGreaterThan(0);
  // A picture has the shape of what is filmed: nothing of it cut off, nothing black beside it.
  const misshapen = (page: Page, name: string) =>
    moving(page, name).evaluate((video: HTMLVideoElement) => {
      const tile = video.closest("figure")!.getBoundingClientRect();
      return Math.abs(tile.width / tile.height / (video.videoWidth / video.videoHeight) - 1);
    });
  await expect.poll(() => misshapen(b, `Camera of ${ann.name}`)).toBeLessThan(0.02);
  await expect.poll(() => misshapen(a, "Camera of You")).toBeLessThan(0.02);
  if (process.env.SHOTS) await b.screenshot({ path: "../.lab/shots/call-desktop.png" });
  if (process.env.SHOTS) await a.screenshot({ path: "../.lab/shots/call-own.png" });
  // A pressed button's drawing stands out from the button (it was once drawn in the very
  // colour the button is filled with, and the button was a plain round blot).
  const contrast = (button: Locator) =>
    button.evaluate((el) => [getComputedStyle(el).backgroundColor, getComputedStyle(el.querySelector("svg")!).stroke]);
  const [filled, drawn] = await contrast(hers.getByRole("button", { name: "Turn the camera off" }));
  expect(drawn).not.toBe(filled);
  await hers.getByRole("button", { name: "Turn the camera off" }).click();
  await expect(a.locator(".call-stage")).toHaveCount(0);
  await expect(b.locator(".call-stage")).toHaveCount(0);
  // Her screen, shown and taken away again, where the browser of the test can show one.
  await hers.getByRole("button", { name: "Show your screen" }).click();
  await expect(hers.getByRole("button", { name: "Stop showing your screen" }).or(hers.getByText(/The screen could not be shown/))).toBeVisible({ timeout: 30_000 });
  if (await hers.getByRole("button", { name: "Stop showing your screen" }).isVisible()) {
    await expect(moving(b, `Screen of ${ann.name}`)).toBeVisible({ timeout: 30_000 });
    await expect.poll(() => width(b, `Screen of ${ann.name}`), { timeout: 30_000 }).toBeGreaterThan(0);
    await hers.getByRole("button", { name: "Stop showing your screen" }).click();
    await expect(b.locator(".call-stage")).toHaveCount(0);
  } else {
    console.log("this browser shows no screen in a test: not tried");
  }
  // The microphone can be kept silent and let be heard again.
  await hers.getByRole("button", { name: "Mute the microphone" }).click();
  await expect(hers.getByRole("button", { name: "Unmute the microphone" })).toHaveAttribute("aria-pressed", "true");
  const [red, crossed] = await contrast(hers.getByRole("button", { name: "Unmute the microphone" }));
  expect(crossed).not.toBe(red);
  await hers.getByRole("button", { name: "Unmute the microphone" }).click();
  await expect(hers.getByRole("button", { name: "Mute the microphone" })).toBeVisible();

  // Back to the conversation: the call goes on in its bar there, and comes back to the
  // whole page from it.
  await hers.getByRole("button", { name: "Back to the conversation" }).click();
  await expect(herScreen).toHaveCount(0);
  await expect(messages(a).getByText("shall we talk?")).toBeVisible();
  await expect(hers).toContainText(`In the call with ${ben.name}.`);
  await hers.getByRole("button", { name: "Show the call" }).click();
  await expect(herScreen).toBeVisible();
  // The call goes on while Ann looks at her list, where its bar now stands.
  // Ben hangs up: his bar is gone, and in a conversation of two the call is over for Ann
  // too, as a phone call is (and as in Element X): over for everyone, and nobody is rung
  // back. (An iPhone stayed in the call alone and rang the other back, 2 December 2026.)
  // Until it is over for her, her call says that he left: not that it calls him, nor that
  // nobody has come yet (an iPhone said "Calling …" for two seconds, 4 December 2026).
  await a.evaluate(() => {
    const said: string[] = [];
    (window as unknown as { callSaid: string[] }).callSaid = said;
    const look = () => {
      for (const one of document.querySelectorAll(".call-screen .call-face p, .in-call-bar")) {
        const text = one.textContent ?? "";
        if (!said.includes(text)) said.push(text);
      }
    };
    look();
    new MutationObserver(look).observe(document.body, { subtree: true, childList: true, characterData: true });
  });
  await his.getByRole("button", { name: "Leave the call" }).click();
  await expect(b.locator(".in-call-bar")).toHaveCount(0);
  await expect(hers).toHaveCount(0, { timeout: 30_000 });
  const herCallSaid = await a.evaluate(() => (window as unknown as { callSaid: string[] }).callSaid);
  expect(herCallSaid.filter((text) => /Calling |Nobody else is yet/.test(text)), "her call, after he hung up").toEqual([]);
  expect(herCallSaid.some((text) => text.includes(`${ben.name} left`)), `her call said he left: ${JSON.stringify(herCallSaid)}`).toBe(true);
  await expect(herScreen).toHaveCount(0);
  await expect(a.locator(".call-bar")).toHaveCount(0);
  await expect(b.locator(".call-bar")).toHaveCount(0);
  if (browserName === "chromium") {
    // Disconnect alone left one encryption worker behind on each page after every call.
    await expect.poll(() => keyWorkers(a) + keyWorkers(b), { message: "the ended call released its encryption workers" }).toBe(0);
  }
  await b.waitForTimeout(5_000);
  await expect(b.getByRole("alert").filter({ hasText: "is calling" })).toHaveCount(0);

  // Ann calls once more and gives up before Ben answers: a missed call, said so.
  await a.getByRole("button", { name: "Start a call" }).click();
  await expect(b.getByRole("alert").filter({ hasText: `${ann.name} is calling` })).toBeVisible({ timeout: 30_000 });
  await a.locator(".in-call-bar").getByRole("button", { name: "Leave the call" }).click();
  await expect(b.getByRole("alert").filter({ hasText: "is calling" })).toHaveCount(0, { timeout: 30_000 });
  await expect.poll(() => shownNotifications(b), { timeout: 30_000 }).toContainEqual({ title: "Missed call", body: ann.name });
});

/**
 * How many are in the call of "people in a call": SMALTINO_CALL_PEOPLE, three to six; five by
 * default, with whom each gets more sounds and pictures than LiveKit's browser library makes
 * room for at first (three of each).
 */
const CALL_PEOPLE = Math.min(6, Math.max(3, Number(process.env.SMALTINO_CALL_PEOPLE ?? 5)));

/** What LiveKit's library logs of a connection to the SFU whose negotiation went wrong. */
const NEGOTIATION_FAILED = /Incompatible|unable to set (answer|offer)|negotiation (timed out|aborted)|NegotiationError|publish.*time ?out/i;

// Calls of more than two, where the SFU has to renegotiate every connection as members come
// and pictures are added: some in an encrypted room; ann begins, ben joins, both turn their
// cameras on; the others join later, one after the other, each turning a camera on; then ann
// turns hers off and on again and ben shows his screen. Each hears all the others and sees
// what they show, nothing is renegotiated in vain (LiveKit's library would log it), and
// nobody's connection is lost on the way (it would say "Reconnecting").
// LiveKit's libraries (livekit-client since 2.24.0, the Swift one since 2.21.0) send and
// receive over a single peer connection by default. Its later offers were answered wrongly by
// musivum before 7fe5f7d (8 December 2026): where it had sent a new member's sound in the
// section of one's own microphone, the answer to the next offer sent on a section that the
// offer only sent on, which WebRTC refused ("Incompatible receive direction"), and nothing
// more came through. In the browser it took five in a call, each then receiving more than
// the library had made room for; the Swift library's broke with two (iOS's CallTests).
test(`people in a call (${CALL_PEOPLE}): late joiners, cameras and a screen are added, and each hears and sees the others`, async ({
  browser,
  browserName,
}) => {
  test.setTimeout(120_000 + CALL_PEOPLE * 60_000);
  test.skip(browserName !== "chromium", "reads what came in from Chromium's statistics of each peer connection");
  const run = runId();
  const names = ["ann", "ben", "cal", "dan", "eve", "fay"].slice(0, CALL_PEOPLE);
  const users = await Promise.all(names.map((name) => register(`group${name}${run}`)));
  const [ann, ben] = users as [User, User];
  const room = `Gathering ${run}`;
  // In a room the app makes, everyone may say that they are in its call.
  const made = await fetch(`${LAB}/_matrix/client/v3/createRoom`, {
    method: "POST",
    headers: { authorization: `Bearer ${await apiToken(ann)}`, "content-type": "application/json" },
    body: JSON.stringify({
      name: room,
      preset: "private_chat",
      invite: users.slice(1).map((user) => user.userId),
      initial_state: [{ type: "m.room.encryption", state_key: "", content: { algorithm: "m.megolm.v1.aes-sha2" } }],
      power_level_content_override: { events: { "org.matrix.msc3401.call.member": 0 } },
    }),
  });
  expect(made.ok, String(made.status)).toBe(true);
  const roomId = ((await made.json()) as { room_id: string }).room_id;
  for (const user of users.slice(1)) await joinRoom(await apiToken(user), roomId);

  const said: string[] = [];
  const pages = await Promise.all(
    users.map(async () => {
      const page = await openPage(browser);
      // Every peer connection the page makes, to read what came in through each.
      await page.addInitScript(() => {
        const made: RTCPeerConnection[] = [];
        (window as unknown as { peerConnections: RTCPeerConnection[] }).peerConnections = made;
        const Original = window.RTCPeerConnection;
        window.RTCPeerConnection = class extends Original {
          constructor(...args: ConstructorParameters<typeof RTCPeerConnection>) {
            super(...args);
            made.push(this);
          }
        } as typeof RTCPeerConnection;
      });
      page.on("console", (message) => {
        const text = message.text();
        if (!NEGOTIATION_FAILED.test(text)) return;
        said.push(text.slice(0, 300));
        // What WebRTC itself said is among the fields LiveKit's library logs with it.
        if (/unable to set/.test(text)) {
          void Promise.all(message.args().map((arg) => arg.jsonValue().catch(() => undefined))).then((args) => {
            const error = /"error":"([^"]*)"/.exec(JSON.stringify(args))?.[1];
            if (error) said.push(`(WebRTC: ${error})`);
          });
        }
      });
      return page;
    }),
  );
  const [a, b] = pages as [Page, Page];
  await Promise.all(pages.map((page, n) => signIn(page, users[n]!)));
  await Promise.all(pages.map((page) => openRow(page, room)));

  const bar = (page: Page) => page.locator(".in-call-bar");
  // In the call with each of these.
  const withThem = async (page: Page, them: User[]) => {
    await expect(bar(page)).toContainText("In the call with", { timeout: 30_000 });
    for (const one of them) await expect(bar(page)).toContainText(one.name, { timeout: 30_000 });
  };
  // A picture seen on a page, by its name, in frames that could be decrypted (one that could
  // not has no size).
  const sees = async (page: Page, name: string) => {
    const width = () =>
      page.locator(".call-stage video").and(page.getByLabel(name)).first().evaluate((video: HTMLVideoElement) => video.videoWidth).catch(() => 0);
    await expect.poll(width, { message: `${name}, seen`, timeout: 30_000 }).toBeGreaterThan(0);
  };
  // Notes everything the call's bar said on a page, from now on.
  const watchBar = (page: Page) =>
    page.evaluate(() => {
      const seen: string[] = [];
      (window as unknown as { barSaid: string[] }).barSaid = seen;
      const look = () => {
        for (const one of document.querySelectorAll(".in-call-bar")) {
          const text = one.textContent ?? "";
          if (!seen.includes(text)) seen.push(text);
        }
      };
      look();
      new MutationObserver(look).observe(document.body, { subtree: true, childList: true, characterData: true });
    });
  const barSaid = (page: Page) => page.evaluate(() => (window as unknown as { barSaid?: string[] }).barSaid ?? []);
  // What came in through a page's peer connections over a second and a half: how many sounds
  // were decoded and louder than silence, and how many pictures had frames decoded. (Neither
  // happens with media that could not be decrypted.)
  const received = (page: Page) =>
    page.evaluate(async () => {
      const open = (window as unknown as { peerConnections: RTCPeerConnection[] }).peerConnections.filter((pc) => pc.connectionState !== "closed");
      type In = { kind: string; samples: number; concealed: number; energy: number; seconds: number; frames: number };
      const read = async () => {
        const found = new Map<string, In>();
        for (const [n, pc] of open.entries()) {
          (await pc.getStats()).forEach((s: Record<string, unknown>) => {
            if (s.type !== "inbound-rtp") return;
            found.set(`${n} ${String(s.id)}`, {
              kind: String(s.kind),
              samples: Number(s.totalSamplesReceived ?? 0),
              concealed: Number(s.concealedSamples ?? 0),
              energy: Number(s.totalAudioEnergy ?? 0),
              seconds: Number(s.totalSamplesDuration ?? 0),
              frames: Number(s.framesDecoded ?? 0),
            });
          });
        }
        return found;
      };
      const before = await read();
      await new Promise((done) => setTimeout(done, 1500));
      const after = await read();
      let sounds = 0;
      let pictures = 0;
      for (const [id, now] of after) {
        const then = before.get(id);
        if (!then) continue;
        if (now.kind === "audio") {
          const samples = now.samples - then.samples;
          const decoded = samples - (now.concealed - then.concealed);
          const seconds = now.seconds - then.seconds;
          if (samples > 0 && seconds > 0 && decoded > samples / 2 && (now.energy - then.energy) / seconds > 0.01 ** 2) sounds++;
        } else if (now.kind === "video" && now.frames > then.frames) {
          pictures++;
        }
      }
      return { peerConnections: open.length, sounds, pictures };
    });

  try {
    // Ann begins. A homeserver that has no SFU says so, and then there is nothing to test.
    await a.getByRole("button", { name: "Start a call" }).click();
    await expect(bar(a)).toContainText(/Nobody else is yet|The call ended/, { timeout: 30_000 });
    test.skip(await bar(a).getByText(/The call ended/).isVisible(), "this homeserver offers no calls");
    await watchBar(a);

    // Ben joins; both turn their cameras on.
    await b.getByRole("button", { name: "Join the call" }).first().click();
    await withThem(b, [ann]);
    await withThem(a, [ben]);
    await watchBar(b);
    await expect(bar(a)).toHaveAttribute("data-heard", "true", { timeout: 30_000 });
    await expect(bar(b)).toHaveAttribute("data-heard", "true", { timeout: 30_000 });
    await bar(a).getByRole("button", { name: "Turn the camera on" }).click();
    await bar(b).getByRole("button", { name: "Turn the camera on" }).click();
    await sees(b, `Camera of ${ann.name}`);
    await sees(a, `Camera of ${ben.name}`);

    // The others come later, one after the other, each turning a camera on.
    for (let n = 2; n < CALL_PEOPLE; n++) {
      const page = pages[n]!;
      await page.getByRole("button", { name: "Join the call" }).first().click();
      await withThem(page, users.slice(0, n));
      await watchBar(page);
      await expect(bar(page)).toHaveAttribute("data-heard", "true", { timeout: 30_000 });
      await bar(page).getByRole("button", { name: "Turn the camera on" }).click();
      for (let m = 0; m < n; m++) await sees(pages[m]!, `Camera of ${users[n]!.name}`);
    }
    for (const [n, page] of pages.entries()) await withThem(page, users.filter((_, m) => m !== n));

    // Ann turns her camera off and on again, and ben shows his screen, where the browser of
    // the test can show one: each a new offer, after all the others' sound and pictures came.
    await bar(a).getByRole("button", { name: "Turn the camera off" }).click();
    await bar(a).getByRole("button", { name: "Turn the camera on" }).click();
    await bar(b).getByRole("button", { name: "Show your screen" }).click();
    await expect(bar(b).getByRole("button", { name: "Stop showing your screen" }).or(bar(b).getByText(/The screen could not be shown/))).toBeVisible({
      timeout: 30_000,
    });
    const screen = await bar(b).getByRole("button", { name: "Stop showing your screen" }).isVisible();
    if (!screen) console.log("this browser shows no screen in a test: not tried");

    // Each sees every other camera (and the screen), hears all the others and gets their
    // pictures, through however many peer connections its library made.
    for (const [n, page] of pages.entries()) {
      for (const [m, one] of users.entries()) if (m !== n) await sees(page, `Camera of ${one.name}`);
      if (screen && n !== 1) await sees(page, `Screen of ${ben.name}`);
      const name = users[n]!.name;
      const pictures = CALL_PEOPLE - 1 + (screen && n !== 1 ? 1 : 0);
      await expect.poll(async () => (await received(page)).sounds, { message: `sounds at ${name}`, timeout: 30_000 }).toBeGreaterThanOrEqual(CALL_PEOPLE - 1);
      await expect.poll(async () => (await received(page)).pictures, { message: `pictures at ${name}`, timeout: 30_000 }).toBeGreaterThanOrEqual(pictures);
    }

    // Nothing was negotiated in vain, and nobody's connection was lost.
    expect(said, "what LiveKit's library said of a negotiation that failed").toEqual([]);
    for (const [n, page] of pages.entries()) {
      expect((await barSaid(page)).filter((text) => /Reconnecting|lost/.test(text)), `the call's bar at ${users[n]!.name}`).toEqual([]);
    }
  } finally {
    // What there was to see, for when it went wrong.
    for (const [n, page] of pages.entries()) {
      const got = await received(page).catch(() => undefined);
      const bars = await barSaid(page).catch(() => undefined);
      console.log(`${users[n]!.name}: ${JSON.stringify(got)} bar: ${JSON.stringify(bars)}`);
    }
    for (const line of said) console.log(`said: ${line}`);
  }

  for (const page of [...pages].reverse()) await bar(page).getByRole("button", { name: "Leave the call" }).click();
  for (const page of pages) await expect(bar(page)).toHaveCount(0, { timeout: 30_000 });
});

// A camera that comes through the SFU before the core has told whose it is: the core lets
// its list of who is in the call settle a moment, and a sync may come late, as from a
// homeserver that restarted. Until the core tells of them it is someone's camera; from then
// on it is theirs, by name. Here Ann's syncs are held back while Ben, in a call already,
// shows his camera and she comes into the call (starting it, for all her core knows).
test("a camera that comes before the core tells of its member is theirs once it does", async ({ browser, browserName }) => {
  test.setTimeout(150_000);
  const run = runId();
  const ann = await register(`picann${run}`);
  const ben = await register(`picben${run}`);
  const a = await openPage(browser);
  const b = await openPage(browser);
  const said: string[] = [];
  a.on("console", (message) => {
    if (message.text().startsWith("smaltino-call:")) said.push(message.text());
  });
  // Ann's syncs: each answer, once the homeserver gave it, is kept from her page while
  // `held` is there. (Decided after the answer: a long poll under way is held as well.) The
  // one sync that joining a call asks for by itself, of the sticky events of the room (a GET
  // of /v3/sync, which the call waits for), is answered meanwhile, with nothing of the room.
  let held: Promise<void> | undefined;
  let release = () => {};
  const letGo = () => {
    held = undefined;
    release();
  };
  await a.context().route(/\/sync(\?|$)/, async (route) => {
    try {
      const answer = await route.fetch({ timeout: 120_000 });
      if (held && route.request().method() === "GET" && /\/v3\/sync\?/.test(route.request().url())) {
        const { next_batch } = (await answer.json()) as { next_batch: string };
        return await route.fulfill({ response: answer, json: { next_batch } });
      }
      while (held) await held;
      await route.fulfill({ response: answer });
    } catch {
      // The page went while its answer was held back.
    }
  });
  await signIn(a, ann);
  test.skip(browserName === "webkit" && (await keysStayInPage(a)), KEYS_STAY_IN_PAGE);
  await signIn(b, ben);
  await startNew(a, "Chat with someone");
  await a.getByLabel("Who do you want to talk to?").fill(ben.userId);
  await a.getByRole("button", { name: ben.userId }).click();
  await expandSection(b, "Invites");
  await row(b, /Invitation from/).click();
  await b.getByRole("button", { name: "Accept" }).click();
  await expect(messages(a).getByText(`${ben.name} joined`)).toBeVisible();

  // From here on Ann's core hears nothing new. Ben begins a call (a homeserver that has no
  // SFU says so, and then there is nothing to test), and shows his camera.
  held = new Promise<void>((done) => (release = done));
  await b.getByRole("button", { name: "Start a call" }).click();
  const his = b.locator(".in-call-bar");
  await expect(his).toContainText(/Nobody else is yet|The call ended/, { timeout: 30_000 });
  if (await his.getByText(/The call ended/).isVisible()) {
    letGo();
    test.skip(true, "this homeserver offers no calls");
  }
  const moving = (page: Page, name: string) => page.locator(".call-stage video").and(page.getByLabel(name));
  const width = (page: Page, name: string) => moving(page, name).evaluate((video: HTMLVideoElement) => video.videoWidth).catch(() => 0);
  await his.getByRole("button", { name: "Turn the camera on" }).click();
  await expect(moving(b, "Camera of You")).toBeVisible({ timeout: 30_000 });

  // Ann, told of no call, starts one: she is in Ben's. His camera reaches her through the
  // SFU before her core has told of him: someone's.
  await a.getByRole("button", { name: "Start a call" }).click();
  const hers = a.locator(".in-call-bar");
  await expect(moving(a, "Camera of Someone")).toBeAttached({ timeout: 30_000 });
  await expect(hers).not.toContainText(`In the call with ${ben.name}.`);
  // Her syncs let go: her core tells of Ben, and the camera is his.
  letGo();
  await expect(hers).toContainText(`In the call with ${ben.name}.`, { timeout: 30_000 });
  await expect(moving(a, `Camera of ${ben.name}`)).toBeAttached({ timeout: 30_000 });
  await expect(moving(a, "Camera of Someone")).toHaveCount(0);
  // And it could be decrypted, once her core had his key.
  await expect.poll(() => width(a, `Camera of ${ben.name}`), { timeout: 30_000 }).toBeGreaterThan(0);
  console.log(`what Ann's call said:\n${said.join("\n")}`);

  // She leaves: in a conversation of two, his call ends with hers.
  await hers.getByRole("button", { name: "Leave the call" }).click();
  await expect(a.locator(".in-call-bar")).toHaveCount(0, { timeout: 30_000 });
  await expect(his).toHaveCount(0, { timeout: 30_000 });
});

/**
 * Takes the lab homeserver, and the SFU inside it, down and up again (scripts/lab.sh
 * restart-server), on the server named in SMALTINO_LAB_RESTARTS.
 */
async function restartLab(...what: string[]) {
  await promisify(execFile)(resolve("../scripts/lab.sh"), what, {
    cwd: resolve(".."),
    env: { ...process.env, LAB_SERVER: process.env.SMALTINO_LAB_RESTARTS },
  });
}

// What a call does when the homeserver it goes through, with the SFU inside it (as in
// production since 2026-11-15), goes away for a while:
// - it restarts, as for an upgrade: everyone in a call is sent a leave with action
//   RECONNECT on its way out, and joins the new process again by itself;
// - it dies and comes straight back: LiveKit's library tries to resume, the new process
//   does not know it and sends it back to join again;
// - it restarts and is gone for five seconds in between: LiveKit's library keeps trying.
// (An SFU that sends everyone away for good, a leave with action DISCONNECT, as a
// LiveKit that shuts down does, is answered by the app joining again itself, with a new
// token; the lab has no such SFU since its LiveKit went.)
// It cuts every call that goes through the lab's SFU: scripts/check.sh runs it last, by
// itself, and says so with SMALTINO_LAB_RESTARTS.
test("a call comes back by itself after the homeserver or the SFU restarts @lab-restart", async ({ browser, browserName }) => {
  test.skip(!process.env.SMALTINO_LAB_RESTARTS, "it restarts the lab's SFU: scripts/check.sh runs it by itself");
  test.setTimeout(240_000);
  const run = runId();
  const ann = await register(`rcann${run}`);
  const ben = await register(`rcben${run}`);
  const a = await openPage(browser);
  const b = await openPage(browser);
  await signIn(a, ann);
  test.skip(browserName === "webkit" && (await keysStayInPage(a)), KEYS_STAY_IN_PAGE);
  await signIn(b, ben);
  await startNew(a, "Chat with someone");
  await a.getByLabel("Who do you want to talk to?").fill(ben.userId);
  await a.getByRole("button", { name: ben.userId }).click();
  await expandSection(b, "Invites");
  await row(b, /Invitation from/).click();
  await b.getByRole("button", { name: "Accept" }).click();
  await expect(messages(a).getByText(`${ben.name} joined`)).toBeVisible();
  await a.getByRole("button", { name: "Start a call" }).click();
  const hers = a.locator(".in-call-bar");
  const his = b.locator(".in-call-bar");
  const ringing = b.getByRole("alert").filter({ hasText: `${ann.name} is calling` });
  await ringing.getByRole("button", { name: "Answer" }).click({ timeout: 30_000 });
  await expect(his).toContainText(`In the call with ${ann.name}.`, { timeout: 30_000 });
  await expect(hers).toContainText(`In the call with ${ben.name}.`);
  await expect(hers).toHaveAttribute("data-heard", "true", { timeout: 30_000 });
  await expect(his).toHaveAttribute("data-heard", "true", { timeout: 30_000 });
  // A camera that was turned on is seen on the other side, in pictures that could be
  // decrypted: one that could not has no size.
  const width = (page: Page, name: string) =>
    page.locator(".call-stage video").and(page.getByLabel(name)).evaluate((video: HTMLVideoElement) => video.videoWidth).catch(() => 0);
  const seen = (page: Page, name: string) => expect.poll(() => width(page, name), { timeout: 60_000 }).toBeGreaterThan(0);
  // Each is in the call with the other still, hears them, and is told of nothing wrong.
  const together = async () => {
    await expect(hers).toContainText(`In the call with ${ben.name}.`, { timeout: 60_000 });
    await expect(his).toContainText(`In the call with ${ann.name}.`, { timeout: 60_000 });
    await expect(hers).not.toContainText(/Reconnecting|lost/, { timeout: 60_000 });
    await expect(his).not.toContainText(/Reconnecting|lost/, { timeout: 60_000 });
    await expect(hers).toHaveAttribute("data-heard", "true", { timeout: 60_000 });
    await expect(his).toHaveAttribute("data-heard", "true", { timeout: 60_000 });
  };

  // The homeserver restarts. Right after, Ann turns her camera on (when LiveKit's library
  // may not have noticed yet that its connection went), and Ben sees it.
  await restartLab("restart-server");
  await hers.getByRole("button", { name: "Turn the camera on" }).click();
  await seen(b, `Camera of ${ann.name}`);
  await together();

  // It dies and comes straight back. Both are told, and both are back by themselves; then,
  // through the new SFU, Ben's camera reaches Ann.
  await restartLab("restart-server", "kill");
  await expect(hers).toContainText("Reconnecting to the call…", { timeout: 20_000 });
  await together();
  await his.getByRole("button", { name: "Turn the camera on" }).click();
  await seen(a, `Camera of ${ben.name}`);

  // It stops and is gone for five seconds. Both are told, both come back, with their
  // cameras on as they were, and hear each other again: what is heard is what came
  // through the SFU since.
  const restarting = restartLab("restart-server", "stop", "5");
  await expect(hers).toContainText("Reconnecting to the call…", { timeout: 20_000 });
  await expect(his).toContainText("Reconnecting to the call…", { timeout: 20_000 });
  await restarting;
  await together();
  await seen(b, `Camera of ${ann.name}`);
  await seen(a, `Camera of ${ben.name}`);

  // He hangs up: in a conversation of two, her call ends with his.
  await his.getByRole("button", { name: "Leave the call" }).click();
  await expect(a.locator(".call-bar")).toHaveCount(0, { timeout: 30_000 });
});

// A right click (a long press, the menu key) brings up a menu of the app's own, with what
// can be done with the one thing that was clicked; the browser's menu stays within reach.
test("a right click brings up a menu for a message, and for a room in the list", async ({ browser, browserName }) => {
  const run = runId();
  const una = await register(`menuuna${run}`);
  const vic = await register(`menuvic${run}`);
  const u = await openPage(browser);
  const v = await openPage(browser);
  await signIn(u, una);
  await signIn(v, vic);
  await startNew(u, "Chat with someone");
  await u.getByLabel("Who do you want to talk to?").fill(vic.userId);
  await u.getByRole("button", { name: vic.userId }).click();
  await expandSection(v, "Invites");
  await row(v, /Invitation from/).click();
  await v.getByRole("button", { name: "Accept" }).click();
  await expect(messages(u).getByText(`${vic.name} joined`)).toBeVisible();
  await say(u, "the glaze recipe is at https://example.org/glaze now");
  await expect(messages(v).getByText("the glaze recipe")).toBeVisible();

  // One's own message: everything its buttons do, and nothing that is for others' messages.
  const menu = (page: Page) => page.getByRole("menu", { name: "Message actions" });
  const words = (page: Page) => messages(page).locator(".text", { hasText: "the glaze recipe" });
  await words(u).click({ button: "right", position: { x: 6, y: 6 } });
  for (const name of ["Reply", "React", "Edit", "Copy text", "Copy link", "Copy link to message", "Delete"]) {
    await expect(menu(u).getByRole("menuitem", { name, exact: true })).toBeVisible();
  }
  // (Forwarded only where there is another room to forward to, as on Android.)
  await expect(menu(u).getByRole("menuitem", { name: "Forward", exact: true })).toHaveCount(0);
  await expect(menu(u).getByRole("menuitem", { name: "Report", exact: true })).toHaveCount(0);
  await expect(menu(u).getByRole("menuitem", { name: "Copy link address", exact: true })).toHaveCount(0);
  // One thing in it is marked at a time, by the pointer or by the keys. Asked for with the
  // pointer, nothing is marked until the pointer is on something: the mark, which is the
  // focus, goes where the pointer goes, and is gone when the pointer leaves the menu.
  const entry = (name: string) => menu(u).getByRole("menuitem", { name, exact: true });
  await expect(menu(u)).toBeFocused();
  await entry("Copy text").hover();
  await expect(entry("Copy text")).toBeFocused();
  await entry("Edit").hover();
  await expect(entry("Edit")).toBeFocused();
  // The frame that shows where the keyboard is, is not drawn for the pointer.
  await expect(menu(u)).not.toHaveAttribute("data-keys");
  expect(await entry("Edit").evaluate((el) => getComputedStyle(el).outlineStyle)).toBe("none");
  await u.mouse.move(5, 5);
  await expect(menu(u)).toBeFocused();
  // The keys go through it: the arrows, from where the mark is or from the top, and a
  // letter to what begins with it, which does not end up in the box to write in.
  await u.keyboard.press("ArrowDown");
  await expect(entry("Reply")).toBeFocused();
  await expect(menu(u)).toHaveAttribute("data-keys");
  expect(await entry("Reply").evaluate((el) => getComputedStyle(el).outlineStyle)).toBe("solid");
  await u.keyboard.press("ArrowDown");
  await expect(entry("React")).toBeFocused();
  await entry("Copy text").hover();
  await u.keyboard.press("ArrowDown");
  await expect(entry("Copy link")).toBeFocused();
  await u.keyboard.press("d");
  await expect(entry("Delete")).toBeFocused();
  await expect(composer(u)).toHaveValue("");
  // Escape puts it away, and so does a click beside it.
  await u.keyboard.press("Escape");
  await expect(menu(u)).toHaveCount(0);
  await words(u).click({ button: "right", position: { x: 6, y: 6 } });
  await expect(menu(u)).toBeVisible();
  await u.mouse.click(5, 5);
  await expect(menu(u)).toHaveCount(0);
  // Asked for from the keyboard (the menu key, which gives no place for a pointer), its
  // first entry is marked at once, with the keyboard's frame.
  await words(u)
    .getByRole("link")
    .first()
    .evaluate((el) => {
      el.focus();
      el.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, clientX: 0, clientY: 0 }));
    });
  await expect(menu(u).getByRole("menuitem").first()).toBeFocused();
  await expect(menu(u)).toHaveAttribute("data-keys");
  await u.keyboard.press("Escape");
  await expect(menu(u)).toHaveCount(0);
  // What is chosen is done: an answer is begun.
  await words(u).click({ button: "right", position: { x: 6, y: 6 } });
  await menu(u).getByRole("menuitem", { name: "Reply", exact: true }).click();
  await expect(menu(u)).toHaveCount(0);
  await expect(u.getByRole("group", { name: /^Replying to/ })).toBeVisible();
  await expect(composer(u)).toBeFocused();
  await u.locator(".drafting").getByRole("button", { name: "Cancel" }).click();
  await expect(u.getByRole("group", { name: /^Replying to/ })).toHaveCount(0);

  // Someone else's message: it can be reported, and not changed. (Deleted it can be, here:
  // in a conversation of two both keep order.) On a link in it, the menu has the link as well.
  await allowClipboard(v);
  await messages(v).getByRole("link", { name: "https://example.org/glaze" }).click({ button: "right" });
  await expect(menu(v).getByRole("menuitem", { name: "Open link in a new tab", exact: true })).toBeVisible();
  await expect(menu(v).getByRole("menuitem", { name: "Report", exact: true })).toBeVisible();
  await expect(menu(v).getByRole("menuitem", { name: "Edit", exact: true })).toHaveCount(0);
  await menu(v).getByRole("menuitem", { name: "Copy link address", exact: true }).click();
  expect(await v.evaluate(() => navigator.clipboard.readText())).toBe("https://example.org/glaze");
  // On who wrote it, that person's menu, which leads to them (PersonMenu.tsx; the test below).
  await messages(v).getByRole("button", { name: `About ${una.name}` }).click({ button: "right" });
  await expect(menu(v)).toHaveCount(0);
  await v.getByRole("menu", { name: `Actions for ${una.name}` }).getByRole("menuitem", { name: `About ${una.name}`, exact: true }).click();
  await expect(v.getByRole("complementary", { name: `About ${una.name}` })).toBeVisible();
  await v.getByRole("complementary", { name: `About ${una.name}` }).getByRole("button", { name: "Close" }).click();
  // A reaction is given from it.
  await words(v).click({ button: "right", position: { x: 6, y: 6 } });
  await menu(v).getByRole("menuitem", { name: "React", exact: true }).click();
  await messages(v).getByRole("button", { name: "React with 👍" }).click();
  await expect(messages(u).getByRole("button", { name: "👍, 1" })).toBeVisible();

  // The browser's own menu is left alone where it is the one wanted: with Shift held, on
  // text that is selected, and in the box to write in.
  await words(v).click({ button: "right", modifiers: ["Shift"], position: { x: 6, y: 6 } });
  await expect(menu(v)).toHaveCount(0);
  await words(v).evaluate((el) => {
    const range = document.createRange();
    range.selectNodeContents(el);
    getSelection()!.removeAllRanges();
    getSelection()!.addRange(range);
  });
  await words(v).click({ button: "right", position: { x: 6, y: 6 } });
  await expect(menu(v)).toHaveCount(0);
  await v.evaluate(() => getSelection()!.removeAllRanges());
  await composer(v).click({ button: "right" });
  await expect(v.getByRole("menu")).toHaveCount(0);

  // What three clicks on a message select is its words, and copied from there they are
  // its words and no more: the buttons beside a message are no part of what is selected,
  // and do not each leave an empty line behind. One's own message has the most of them.
  // (WebKit takes the break after a paragraph along, as Safari does on any page: one line
  // break at the end, and no more.)
  const said = `the glaze recipe is at https://example.org/glaze now${browserName === "webkit" ? "\n" : ""}`;
  await allowClipboard(u);
  for (const page of [u, v]) {
    await words(page).click({ clickCount: 3, position: { x: 6, y: 6 } });
    // (As JSON, so that a failure shows the line breaks it is about.)
    expect(await page.evaluate(() => JSON.stringify(getSelection()!.toString()))).toBe(JSON.stringify(said));
    await page.keyboard.press("ControlOrMeta+c");
    expect(await page.evaluate(async () => JSON.stringify(await navigator.clipboard.readText()))).toBe(JSON.stringify(said));
    await page.evaluate(() => getSelection()!.removeAllRanges());
  }

  // A menu is seen whole, also when it is asked for at the foot or the far side of the
  // window: moved in as far as it has to be. (With the page's movement left on, as most
  // have it: a menu grows into place, and is to be measured as it will stand.)
  await u.emulateMedia({ reducedMotion: "no-preference" });
  await u.setViewportSize({ width: 900, height: 520 });
  const within = (menu: Locator) =>
    menu.evaluate((el) => {
      const box = el.getBoundingClientRect();
      return box.left >= 0 && box.top >= 0 && box.right <= window.innerWidth && box.bottom <= window.innerHeight;
    });
  const line = messages(u).locator("li.message .line", { hasText: "the glaze recipe" });
  const far = await line.boundingBox();
  await line.click({ button: "right", position: { x: far!.width - 4, y: far!.height - 4 } });
  await expect(menu(u)).toBeVisible();
  await expect.poll(() => within(menu(u))).toBe(true);
  // (Looked at once more when it has done growing.)
  await u.waitForTimeout(400);
  expect(await within(menu(u))).toBe(true);
  await u.keyboard.press("Escape");
  await u.setViewportSize({ width: 900, height: 330 });
  await row(u, vic.name).click({ button: "right" });
  await expect(u.getByRole("menu", { name: vic.name }).getByRole("menuitem").first()).toBeVisible();
  await u.waitForTimeout(400);
  expect(await within(u.getByRole("menu", { name: vic.name }))).toBe(true);
  await u.keyboard.press("Escape");
  await u.setViewportSize({ width: 1280, height: 720 });
  await u.emulateMedia({ reducedMotion: "reduce" });

  // A room in the list: the menu behind its dots, where the pointer is. It is gone
  // through as the one for a message is: nothing marked until the pointer or a key gets
  // to something, one thing marked at a time, and the keyboard's frame only for the keys.
  await row(u, vic.name).click({ button: "right" });
  const about = u.getByRole("menu", { name: vic.name });
  const favourite = about.getByRole("menuitem", { name: "Add to favourites" });
  const unread = about.getByRole("menuitem", { name: /^Mark as (un)?read$/ });
  await expect(favourite).toBeVisible();
  await expect(about).toBeFocused();
  await unread.hover();
  await expect(unread).toBeFocused();
  await expect(about).not.toHaveAttribute("data-keys");
  await u.keyboard.press("ArrowDown");
  await expect(about.getByRole("menuitemradio", { name: "All messages" })).toBeFocused();
  await expect(about).toHaveAttribute("data-keys");
  await u.keyboard.press("End");
  await expect(about.getByRole("menuitem", { name: "Leave room" })).toBeFocused();
  await u.keyboard.press("a");
  await expect(favourite).toBeFocused();
  await u.keyboard.press("Escape");
  await expect(about).toHaveCount(0);
  // Asked for from the keyboard, on the row (the menu key, which gives no place for a
  // pointer): its first entry is marked at once, and the focus is back on the row when
  // the menu is put away.
  await row(u, vic.name).evaluate((el) => {
    (el as HTMLElement).focus();
    el.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, clientX: 0, clientY: 0 }));
  });
  await expect(favourite).toBeFocused();
  await expect(about).toHaveAttribute("data-keys");
  await u.keyboard.press("Escape");
  await expect(about).toHaveCount(0);
  await expect(row(u, vic.name)).toBeFocused();
  await row(u, vic.name).click({ button: "right" });
  await favourite.click();
  await expect(about).toHaveCount(0);
  await chooseFilter(u, "Favourites");
  await expect(row(u, vic.name)).toBeVisible();
});

// A right click (a long press) on someone's name or picture beside a message brings up what
// can be done about them, as their panel has it, in its order, and the trout with it, as
// on Android and iOS; on the message itself, the message's menu as before.
test("a right click on who wrote a message brings up that person's menu", async ({ browser }) => {
  const run = runId();
  const ola = await register(`pmola${run}`);
  const pim = await register(`pmpim${run}`);
  const o = await openPage(browser);
  await signIn(o, ola);
  // A room of Ola's, which Pim joins and speaks in from another app (the server's API).
  const ours = await apiToken(ola);
  const theirs = await apiToken(pim);
  const roomName = `Kiln ${run}`;
  const roomId = await createPublicRoom(ours, roomName, `kiln${run}`, "firing");
  const joined = await fetch(`${LAB}/_matrix/client/v3/join/${encodeURIComponent(roomId)}`, {
    method: "POST",
    headers: { authorization: `Bearer ${theirs}`, "content-type": "application/json" },
    body: "{}",
  });
  expect(joined.ok).toBe(true);
  await sendRaw(theirs, roomId, { msgtype: "m.text", body: "the kiln is hot" });
  await row(o, roomName).click();
  await expect(messages(o).getByText("the kiln is hot")).toBeVisible();

  // On the name: Pim's menu, not the message's, with what Ola's panel offers about Pim, in
  // its order. Ola made the room, so she may give roles and keep order here; Pim's keys are
  // not known, so there is nothing to verify.
  const sender = messages(o).getByRole("button", { name: `About ${pim.name}` }).first();
  const theirMenu = o.getByRole("menu", { name: `Actions for ${pim.name}` });
  const messageMenu = o.getByRole("menu", { name: "Message actions" });
  await sender.locator(".sender-name").click({ button: "right" });
  await expect(theirMenu.locator('[role^="menuitem"]')).toHaveText([
    `About ${pim.name}`,
    "Mention",
    "Message",
    "Slap",
    "Member",
    "Moderator",
    "Admin",
    "Remove from room",
    "Ban from room",
    "Ignore",
    "Report",
  ]);
  await expect(theirMenu.getByRole("menuitemradio", { name: "Member" })).toHaveAttribute("aria-checked", "true");
  await expect(messageMenu).toHaveCount(0);
  await o.screenshot({ path: test.info().outputPath("person-menu.png") });

  // Named in the box from there, the message points at them.
  await theirMenu.getByRole("menuitem", { name: "Mention", exact: true }).click();
  await expect(theirMenu).toHaveCount(0);
  await expect(composer(o)).toBeFocused();
  await expect(composer(o)).toHaveValue(/^@\S+ $/);
  await o.keyboard.type("is it ready?");
  await composer(o).press("Enter");
  await expect(messages(o).getByText("is it ready?")).toBeVisible();
  await expect
    .poll(async () => (await rawEvents(theirs, roomId)).some((e) => JSON.stringify(e.content).includes("is it ready?") && JSON.stringify(e.content["m.mentions"] ?? {}).includes(pim.userId)))
    .toBe(true);

  // On the picture, the same menu; the trout is said in the room, of Pim, by name.
  await sender.locator(".avatar").click({ button: "right" });
  await theirMenu.getByRole("menuitem", { name: "Slap", exact: true }).click();
  await expect(theirMenu).toHaveCount(0);
  await expect(messages(o).getByText(new RegExp(`slaps .*${pim.name}.* around a bit with a large trout`))).toBeVisible();
  await expect
    .poll(async () => (await rawEvents(theirs, roomId)).some((e) => e.content.msgtype === "m.emote" && String(e.content.body).includes("around a bit with a large trout")))
    .toBe(true);

  // A role given from it holds, and is the one marked the next time.
  await sender.locator(".sender-name").click({ button: "right" });
  await theirMenu.getByRole("menuitemradio", { name: "Moderator" }).click();
  await expect(theirMenu).toHaveCount(0);
  // (The menu follows the room: the tick moves once the room says so.)
  await sender.locator(".sender-name").click({ button: "right" });
  await expect(theirMenu.getByRole("menuitemradio", { name: "Moderator" })).toHaveAttribute("aria-checked", "true", { timeout: 15_000 });
  await expect(theirMenu.getByRole("menuitemradio", { name: "Member" })).toHaveAttribute("aria-checked", "false");
  await theirMenu.press("Escape");
  await expect(theirMenu).toHaveCount(0);

  // What is asked first is asked in their panel: banning, with a reason; reporting.
  const about = o.getByRole("complementary", { name: `About ${pim.name}` });
  await sender.locator(".sender-name").click({ button: "right" });
  await theirMenu.getByRole("menuitem", { name: "Ban from room", exact: true }).click();
  await expect(about.getByRole("alertdialog", { name: `Ban from room: ${pim.name}?` })).toBeVisible();
  await about.getByRole("button", { name: "Cancel" }).click();
  await sender.locator(".sender-name").click({ button: "right" });
  await theirMenu.getByRole("menuitem", { name: "Report", exact: true }).click();
  const reporting = o.getByRole("alertdialog", { name: `Report ${pim.name}?` });
  await expect(reporting).toBeVisible();
  await reporting.getByRole("button", { name: "Cancel" }).click();
  await expect(reporting).toHaveCount(0);
  // And "About" leads to the panel itself.
  await about.getByRole("button", { name: "Close" }).click();
  await sender.locator(".sender-name").click({ button: "right" });
  await theirMenu.getByRole("menuitem", { name: `About ${pim.name}`, exact: true }).click();
  await expect(about).toBeVisible();
  await about.getByRole("button", { name: "Close" }).click();

  // On the message itself, the message's menu as before, and nothing about the person.
  await messages(o).locator(".text", { hasText: "the kiln is hot" }).click({ button: "right", position: { x: 6, y: 6 } });
  await expect(messageMenu.getByRole("menuitem", { name: "Reply", exact: true })).toBeVisible();
  await expect(messageMenu.getByRole("menuitem", { name: "Report", exact: true })).toBeVisible();
  await expect(messageMenu.getByRole("menuitem", { name: `About ${pim.name}` })).toHaveCount(0);
  await expect(messageMenu.getByRole("menuitem", { name: "Slap" })).toHaveCount(0);
  await expect(theirMenu).toHaveCount(0);
  await o.keyboard.press("Escape");
});

/**
 * Has a page keep a stand-in ear on whatever it plays through Web Audio from its next
 * load on: an analyser beside the speakers, for `ringtoneHeard`.
 */
async function listenToWebAudio(page: Page) {
  await page.addInitScript(() => {
    const ears: AnalyserNode[] = [];
    const connect = AudioNode.prototype.connect as (this: AudioNode, ...to: unknown[]) => unknown;
    AudioNode.prototype.connect = function (this: AudioNode, ...to: unknown[]) {
      if (to[0] instanceof AudioDestinationNode) {
        const ear = this.context.createAnalyser();
        ear.fftSize = 32768;
        connect.call(this, ear);
        ears.push(ear);
      }
      return connect.apply(this, to);
    } as typeof AudioNode.prototype.connect;
    Object.assign(window, { webAudioEars: ears });
  });
}

/** The notes of the ringtone (web/src/ringtone.ts): E5, G sharp 5, B5, E6. */
const RINGTONE_NOTES = [659.26, 830.61, 987.77, 1318.51];

/**
 * What the page's latest sound through Web Audio is, listened to for four seconds (more
 * than a turn of the ringtone): whether it still plays, how loud it got (the root mean
 * square of the loudest stretch, of 1 at full scale), and at its strongest how much of
 * each of the ringtone's notes and of 440 and 480 Hz there was in it (as an amplitude).
 */
function ringtoneHeard(page: Page) {
  return page.evaluate(async (notes) => {
    const ear = (window as unknown as { webAudioEars: AnalyserNode[] }).webAudioEars.at(-1);
    if (!ear) return { playing: "nothing", loudest: 0, notes: [], ringback: [] };
    const rate = ear.context.sampleRate;
    const samples = new Float32Array(ear.fftSize);
    // Each pitch on its own (Goertzel), through a Hann window.
    const amount = (pitch: number) => {
      const turn = 2 * Math.cos((2 * Math.PI * pitch) / rate);
      let [one, two, weight] = [0, 0, 0];
      samples.forEach((sample, at) => {
        const hann = 0.5 - 0.5 * Math.cos((2 * Math.PI * at) / (samples.length - 1));
        weight += hann;
        [one, two] = [sample * hann + turn * one - two, one];
      });
      return (2 * Math.sqrt(Math.max(0, one * one + two * two - turn * one * two))) / weight;
    };
    const pitches = [...notes, 440, 480];
    const strongest = pitches.map(() => 0);
    let loudest = 0;
    for (let read = 0; read < 40; read++) {
      ear.getFloatTimeDomainData(samples);
      loudest = Math.max(loudest, Math.sqrt(samples.reduce((sum, sample) => sum + sample * sample, 0) / samples.length));
      pitches.forEach((pitch, index) => (strongest[index] = Math.max(strongest[index]!, amount(pitch))));
      await new Promise((done) => setTimeout(done, 100));
    }
    return { playing: ear.context.state, loudest, notes: strongest.slice(0, notes.length), ringback: strongest.slice(notes.length) };
  }, RINGTONE_NOTES);
}

/** Whether the page's latest sound through Web Audio has been put away. */
function webAudioClosed(page: Page) {
  return page.evaluate(() => (window as unknown as { webAudioEars: AnalyserNode[] }).webAudioEars.at(-1)?.context.state === "closed");
}

// Being rung, and not answering: declined, it is gone and stays gone, on each of the one
// rung's devices, and the one who called is told and is out of the call; and one that the
// caller gives up goes by itself. While it rings the ringtone is heard, and it is the
// ringtone (a chime of four notes) rather than what a caller hears while waiting.
test("a ring is declined, and one that is given up goes by itself", async ({ browser, browserName }) => {
  test.setTimeout(120_000);
  const run = runId();
  const ann = await register(`ringann${run}`);
  const ben = await register(`ringben${run}`);
  const a = await openPage(browser);
  const b = await openPage(browser);
  await listenToWebAudio(b);
  await signIn(a, ann);
  test.skip(browserName === "webkit" && (await keysStayInPage(a)), KEYS_STAY_IN_PAGE);
  await signIn(b, ben);
  // Ben has a second device, which is rung as well. The ring is encrypted for the devices
  // that Ann's device knows of when she calls: this one is there, keys and all, before they
  // share a room, so that the first look her device takes at his devices finds it. (Signed
  // in just before the call, its keys came after the ring now and then, and it could not
  // read the ring: 1 run in 5 on 8 December 2026, 3 in 5 with an unoptimised core.)
  const b2 = await openPage(browser);
  await signIn(b2, ben);
  const onlooker = await apiToken(await register(`ringcai${run}`));
  await expect.poll(() => devicesWithKeys(onlooker, ben), { timeout: 30_000 }).toHaveLength(2);
  await startNew(a, "Chat with someone");
  await a.getByLabel("Who do you want to talk to?").fill(ben.userId);
  await a.getByRole("button", { name: ben.userId }).click();
  await expandSection(b, "Invites");
  await row(b, /Invitation from/).click();
  await b.getByRole("button", { name: "Accept" }).click();
  await expect(messages(a).getByText(`${ben.name} joined`)).toBeVisible();
  await expect(messages(b).getByText("created the room")).toBeVisible();

  // Ann calls. A homeserver that has no SFU says so, and then there is nothing to test.
  await a.getByRole("button", { name: "Start a call" }).click();
  const hers = a.locator(".in-call-bar");
  await expect(hers).toContainText(/Nobody else is yet|The call ended/, { timeout: 30_000 });
  test.skip(await hers.getByText(/The call ended/).isVisible(), "this homeserver offers no calls");
  const ringing = b.getByRole("alert").filter({ hasText: `${ann.name} is calling` });
  const ringingThere = b2.getByRole("alert").filter({ hasText: `${ann.name} is calling` });
  await expect(ringing).toBeVisible({ timeout: 30_000 });
  await expect(ringingThere).toBeVisible({ timeout: 30_000 });
  // It is heard, and it is the ringtone's notes: not 440 and 480 Hz together, which is what
  // the one who calls hears while the other side rings (the ringtone was that until
  // 2026-11-23, and was taken for it).
  const heard = await ringtoneHeard(b);
  expect(heard.playing).toBe("running");
  expect(heard.loudest).toBeGreaterThan(0.01);
  const ringback = Math.max(...heard.ringback);
  for (const note of heard.notes) {
    expect(note).toBeGreaterThan(0.005);
    expect(note).toBeGreaterThan(10 * ringback);
  }
  // Ben declines: it is gone, on his other device too, and he is in no call. Ann is told,
  // and is out of the call: there is nobody left to wait for.
  await ringing.getByRole("button", { name: "Decline", exact: true }).click();
  await expect(ringing).toHaveCount(0);
  await expect.poll(() => webAudioClosed(b)).toBe(true);
  await expect(ringingThere).toHaveCount(0, { timeout: 30_000 });
  await expect(b.locator(".in-call-bar")).toHaveCount(0);
  await expect(hers).toContainText(`${ben.name} declined the call.`, { timeout: 30_000 });
  await expect(hers.getByRole("button", { name: "Leave the call" })).toHaveCount(0);
  await expect(b.locator(".call-bar")).toHaveCount(0, { timeout: 30_000 });
  // It does not come back.
  await b.waitForTimeout(5000);
  await expect(ringing).toHaveCount(0);
  await hers.getByRole("button", { name: "Close" }).click();
  await expect(a.locator(".call-bar")).toHaveCount(0);
  await b2.close();

  // She calls again and gives up before he does anything: his ring goes by itself.
  await a.getByRole("button", { name: "Start a call" }).click();
  await expect(hers).toContainText("Nobody else is yet", { timeout: 30_000 });
  await expect(ringing).toBeVisible({ timeout: 30_000 });
  await expect.poll(() => webAudioClosed(b)).toBe(false);
  await hers.getByRole("button", { name: "Leave the call" }).click();
  await expect(ringing).toHaveCount(0, { timeout: 30_000 });
  await expect.poll(() => webAudioClosed(b)).toBe(true);
});

/**
 * Rings `user` in `room` as a call app does when it starts a call (MSC4075), from the account
 * of `token`; the call itself is never joined, so the ring is given up after some seconds. No
 * SFU is needed for that: it rings on every lab server. The ring lasts `lifetime` ms at
 * most. Returns the ring's event ID.
 */
async function ringFor(token: string, room: string, user: User, lifetime = 60_000): Promise<string> {
  const answer = await fetch(`${LAB}/_matrix/client/v3/rooms/${encodeURIComponent(room)}/send/org.matrix.msc4075.rtc.notification/ring-${runId()}`, {
    method: "PUT",
    headers: { "Content-Type": "application/json", Authorization: `Bearer ${token}` },
    body: JSON.stringify({ "m.mentions": { user_ids: [user.userId] }, notification_type: "ring", "m.call.intent": "audio", sender_ts: Date.now(), lifetime }),
  });
  expect(answer.ok, String(answer.status)).toBe(true);
  return ((await answer.json()) as { event_id: string }).event_id;
}

/**
 * Puts the device of `token` in the call of `room`, or takes it out (`here` false), the way a
 * call app does: a membership of the call in the room's state (MSC3401), which needs no SFU.
 */
async function inCallByState(token: string, room: string, user: User, here: boolean) {
  const { device_id } = (await (await fetch(`${LAB}/_matrix/client/v3/account/whoami`, { headers: { Authorization: `Bearer ${token}` } })).json()) as {
    device_id: string;
  };
  const membership = {
    application: "m.call",
    call_id: "",
    scope: "m.room",
    device_id,
    expires: 3_600_000,
    focus_active: { type: "livekit", focus_selection: "oldest_membership" },
    foci_preferred: [{ type: "livekit", livekit_service_url: "https://sfu.example", livekit_alias: room }],
  };
  await sendState(token, room, "org.matrix.msc3401.call.member", `_${user.userId}_${device_id}`, here ? membership : {});
}

/**
 * Sends MSC4075's invitation to a call in the form the MSC has now (`m.rtc.invite`), as a call
 * app that has moved to it does, from the account of `token`: for `mentions`, good for
 * `lifetime` ms, and sticky for two minutes where the homeserver keeps sticky events
 * (MSC4354; elsewhere an ordinary event). The room's call slot is opened first (MSC4143): the
 * invitation is active only while it is. With `older`, the same shape goes under the older
 * name, MSC4075's unstable one (`org.matrix.msc4075.rtc.notification`, without
 * `notification_type`), keyed in MSC4354's unstable spelling. Returns its event ID.
 */
async function inviteToCall(token: string, room: string, mentions: Record<string, unknown>, lifetime = 60_000, older = false): Promise<string> {
  await sendState(token, room, "org.matrix.msc4143.rtc.slot", "m.call#ROOM", { status: "open", application: { type: "m.call" } });
  const type = older ? "org.matrix.msc4075.rtc.notification" : "m.rtc.invite";
  const path = `${LAB}/_matrix/client/v3/rooms/${encodeURIComponent(room)}/send/${type}/invite-${runId()}?org.matrix.msc4354.sticky_duration_ms=120000`;
  const content = { slot_id: "m.call#ROOM", [older ? "msc4354_sticky_key" : "sticky_key"]: "m.call#ROOM", "m.mentions": mentions, sender_ts: Date.now(), lifetime };
  const answer = await fetch(path, { method: "PUT", headers: { "Content-Type": "application/json", Authorization: `Bearer ${token}` }, body: JSON.stringify(content) });
  expect(answer.ok, String(answer.status)).toBe(true);
  return ((await answer.json()) as { event_id: string }).event_id;
}

// MSC4075's invitation to a call in the form the MSC has now (`m.rtc.invite`, which does not
// say whether it rings) is understood as the first form's word is: in a conversation of two
// it rings, given up it is a missed call, and declined it is declined in the same form (a
// sticky `m.rtc.decline` whose sticky key is the invitation); in a room of more it tells of
// the call, without ringing, and is no missed call once the call is over. Where the
// homeserver keeps no sticky events (the lab's Synapse), it is an ordinary event, never
// active (MSC4075): nothing is made of it, while a word of the first form after it is.
test("a call invitation in the form MSC4075 has now rings in a conversation of two, and is told of in a group", async ({ browser }) => {
  test.setTimeout(180_000);
  const run = runId();
  const ann = await register(`invann${run}`);
  const ben = await register(`invben${run}`);
  const cai = await register(`invcai${run}`);
  const sticky = await advertises("org.matrix.msc4354");
  const annToken = await apiToken(ann);
  const benToken = await apiToken(ben);
  const caiToken = await apiToken(cai);
  // Ann's rooms, where she may say that she is in the call.
  const made = async (name: string, invite: string[]) => {
    const answer = await fetch(`${LAB}/_matrix/client/v3/createRoom`, {
      method: "POST",
      headers: { authorization: `Bearer ${annToken}`, "content-type": "application/json" },
      body: JSON.stringify({ name, preset: "private_chat", invite, power_level_content_override: { events: { "org.matrix.msc3401.call.member": 0 } } }),
    });
    expect(answer.ok, String(answer.status)).toBe(true);
    return ((await answer.json()) as { room_id: string }).room_id;
  };
  const bell = await made("Bell", [ben.userId]);
  await joinRoom(benToken, bell);
  const wheel = await made("Wheel", [ben.userId, cai.userId]);
  await joinRoom(benToken, wheel);
  await joinRoom(caiToken, wheel);
  const b = await openPage(browser);
  await signIn(b, ben);
  await expect(row(b, "Wheel")).toBeVisible();
  await row(b, "Bell").click();
  const word = (eventId: string) => messages(b).locator(`.narration[data-event-id="${eventId}"]`);
  const anyRinging = b.locator('[role="alert"][data-rings="true"]');
  const ringing = anyRinging.filter({ hasText: `${ann.name} is calling, in Bell` });
  const toldOf = b.getByRole("alert").filter({ hasText: `${ann.name} started a call in Wheel` });
  const forBen = { user_ids: [ben.userId] };

  if (!sticky) {
    // An ordinary event: no ring, no word, nothing told; the first form's ring after it rings.
    await inCallByState(annToken, bell, ann, true);
    const invited = await inviteToCall(annToken, bell, forBen);
    const first = await ringFor(annToken, bell, ben);
    await expect(ringing).toBeVisible({ timeout: 30_000 });
    await expect(word(first)).toContainText(`${ann.name} started a call`);
    await expect(b.getByRole("alert")).toHaveCount(1);
    await expect(word(invited)).toHaveCount(0);
    await inCallByState(annToken, bell, ann, false);
    await expect(ringing).toHaveCount(0, { timeout: 30_000 });
    await expect(word(first)).toContainText("Missed call");
    await expect(word(invited)).toHaveCount(0);
    await row(b, "Wheel").click();
    await inCallByState(annToken, wheel, ann, true);
    const told = await inviteToCall(annToken, wheel, { room: true });
    await b.waitForTimeout(3_000);
    await expect(toldOf).toHaveCount(0);
    await expect(word(told)).toHaveCount(0);
    await inCallByState(annToken, wheel, ann, false);
    return;
  }

  // Ann is in the call and invites Ben: it rings, its word tells of the call, and the room
  // list shows it as the room's latest, as a ring of the first form. She gives up: the ring
  // goes, and its word says that the call was missed.
  await inCallByState(annToken, bell, ann, true);
  const given = await inviteToCall(annToken, bell, forBen);
  await expect(ringing).toBeVisible({ timeout: 30_000 });
  await expect(word(given)).toContainText(`${ann.name} started a call`);
  await expect(word(given).getByRole("button", { name: "Join" })).toBeVisible();
  await expect(row(b, "Bell")).toContainText(`${ann.name}: Call`);
  await inCallByState(annToken, bell, ann, false);
  await expect(ringing).toHaveCount(0, { timeout: 30_000 });
  await expect(word(given)).toContainText("Missed call");

  // The same shape under the older name, MSC4075's unstable one, is the same invitation.
  await inCallByState(annToken, bell, ann, true);
  const older = await inviteToCall(annToken, bell, forBen, 60_000, true);
  await expect(ringing).toBeVisible({ timeout: 30_000 });
  await expect(word(older)).toContainText(`${ann.name} started a call`);
  await inCallByState(annToken, bell, ann, false);
  await expect(ringing).toHaveCount(0, { timeout: 30_000 });
  await expect(word(older)).toContainText("Missed call");

  // She invites him again, and he declines: the ring goes, and she has his decline in the form
  // the MSC has now.
  await inCallByState(annToken, bell, ann, true);
  const declined = await inviteToCall(annToken, bell, forBen);
  await expect(ringing).toBeVisible({ timeout: 30_000 });
  await ringing.getByRole("button", { name: "Decline" }).click();
  await expect(ringing).toHaveCount(0, { timeout: 30_000 });
  const declines = async () =>
    (await rawEvents(annToken, bell))
      .filter((event) => event.type === "m.rtc.decline")
      .map(({ content }) => ({ sticky_key: content.sticky_key, to: (content["m.relates_to"] as { event_id?: string } | undefined)?.event_id }));
  await expect.poll(declines, { timeout: 30_000 }).toContainEqual({ sticky_key: declined, to: declined });
  await inCallByState(annToken, bell, ann, false);

  // In a room of three, an invitation of the whole room tells of the call, and does not ring.
  // Over with nobody else having come, it is over: no missed call.
  await row(b, "Wheel").click();
  await inCallByState(annToken, wheel, ann, true);
  const told = await inviteToCall(annToken, wheel, { room: true });
  await expect(toldOf).toBeVisible({ timeout: 30_000 });
  await expect(word(told)).toContainText(`${ann.name} started a call`);
  await expect(word(told).getByRole("button", { name: "Join" })).toBeVisible();
  await b.waitForTimeout(2_000);
  await expect(anyRinging).toHaveCount(0);
  await inCallByState(annToken, wheel, ann, false);
  await expect(toldOf).toHaveCount(0, { timeout: 30_000 });
  await expect(word(told)).toContainText("Call ended");
  await expect(word(told)).not.toContainText("Missed call");
});

// Calls missed in one room are said in one notification that counts them, as on Android and
// iOS. It goes when the user answers for them: by opening
// the room, or answering a call there. A call that only rings leaves it as it is. Here the page
// shows it itself (a browser without Web Push); the test after this one has the service worker
// show it.
test("calls missed in a room are counted in one notification, which goes when the room is opened or a call there answered", async ({ browser }) => {
  test.setTimeout(180_000);
  const run = runId();
  const ann = await register(`missann${run}`);
  const ben = await register(`missben${run}`);
  const b = await openPage(browser);
  await recordNotifications(b);
  await signIn(b, ben);
  await b.getByRole("button", { name: "Turn on" }).click();
  // Ann's room, which Ben is in; and one of his own, which he looks at meanwhile.
  const annToken = await apiToken(ann);
  const benToken = await apiToken(ben);
  const wheel = await createPublicRoom(annToken, "Wheel", `wheel-${run}`, "Rides");
  const joined = await fetch(`${LAB}/_matrix/client/v3/join/${encodeURIComponent(wheel)}`, {
    method: "POST",
    headers: { authorization: `Bearer ${benToken}`, "content-type": "application/json" },
    body: "{}",
  });
  expect(joined.ok).toBe(true);
  await createPlainRoom(benToken, "Shed");
  await expect(row(b, "Wheel")).toBeVisible();
  await row(b, "Shed").click();
  const ringing = b.getByRole("alert").filter({ hasText: `${ann.name} is calling, in Wheel` });
  const missed = async () =>
    (await standingNotifications(b)).filter((one) => one.tag === `missed ${wheel}`).map(({ title, body }) => ({ title, body }));
  const inVain = async () => {
    await ringFor(annToken, wheel, ben);
    await expect(ringing).toBeVisible({ timeout: 30_000 });
    await expect(ringing).toHaveCount(0, { timeout: 30_000 });
  };

  // Ann calls and gives up: a missed call, said so.
  await inVain();
  await expect.poll(missed, { timeout: 30_000 }).toEqual([{ title: "Missed call", body: `${ann.name} in Wheel` }]);
  // She calls again: while it rings, the missed call still stands. Given up, the one
  // notification counts both.
  await ringFor(annToken, wheel, ben);
  await expect(ringing).toBeVisible({ timeout: 30_000 });
  expect(await missed()).toEqual([{ title: "Missed call", body: `${ann.name} in Wheel` }]);
  await expect(ringing).toHaveCount(0, { timeout: 30_000 });
  await expect.poll(missed, { timeout: 30_000 }).toEqual([{ title: "2 missed calls", body: `${ann.name} in Wheel` }]);

  // Ben opens the room: it goes.
  await row(b, "Wheel").click();
  await expect.poll(missed).toEqual([]);

  // He keeps it open, and turns to another window. A call missed now is one again.
  await attention(b, false);
  await inVain();
  await expect.poll(missed, { timeout: 30_000 }).toEqual([{ title: "Missed call", body: `${ann.name} in Wheel` }]);
  // Ann calls once more, and Ben answers: the missed call is answered for too.
  await ringFor(annToken, wheel, ben);
  await expect(ringing).toBeVisible({ timeout: 30_000 });
  await ringing.getByRole("button", { name: "Answer" }).click();
  await expect.poll(missed).toEqual([]);
  await expect(b.locator(".in-call-bar")).toBeVisible({ timeout: 30_000 });
});

// The same through the service worker, as where Web Push works: the count is kept with the
// notification, and one the user closed counts no more.
test("calls missed in a room are counted in the service worker's notification, from nothing again once it was closed", async ({
  browserName,
  launchOptions,
}) => {
  test.skip(browserName !== "chromium", "only the whole of Chromium shows notifications in a test");
  test.setTimeout(180_000);
  const run = runId();
  const ann = await register(`swmissann${run}`);
  const ben = await register(`swmissben${run}`);
  const gateway = await standInGateway();
  // The whole of Chromium, headless: the smaller build refuses notifications (see the tests of Web Push).
  const chrome = await chromium.launch({ ...launchOptions, channel: "chromium" });
  try {
    const b = await openPage(chrome, undefined, { permissions: ["notifications"] });
    await standInPushService(b, gateway.address);
    await signIn(b, ben);
    await b.getByTitle("Account", { exact: true }).click();
    await b.getByRole("tab", { name: "Settings" }).click();
    await b.getByRole("switch", { name: "Notifications" }).check();
    await expect(b.getByText("also when smaltino is closed")).toBeVisible();
    await b.goto("/");
    const annToken = await apiToken(ann);
    const benToken = await apiToken(ben);
    const wheel = await createPublicRoom(annToken, "Wheel", `swwheel-${run}`, "Rides");
    const joined = await fetch(`${LAB}/_matrix/client/v3/join/${encodeURIComponent(wheel)}`, {
      method: "POST",
      headers: { authorization: `Bearer ${benToken}`, "content-type": "application/json" },
      body: "{}",
    });
    expect(joined.ok).toBe(true);
    await createPlainRoom(benToken, "Shed");
    await expect(row(b, "Wheel")).toBeVisible();
    await row(b, "Shed").click();
    const ringing = b.getByRole("alert").filter({ hasText: `${ann.name} is calling, in Wheel` });
    const missed = () =>
      b.evaluate(async (tag) => (await (await navigator.serviceWorker.ready).getNotifications({ tag })).map((n) => ({ title: n.title, body: n.body, missed: n.data?.missed })), `missed ${wheel}`);
    const inVain = async () => {
      await ringFor(annToken, wheel, ben);
      await expect(ringing).toBeVisible({ timeout: 30_000 });
      await expect(ringing).toHaveCount(0, { timeout: 30_000 });
    };

    // Two calls missed: one notification, which counts them.
    await inVain();
    await expect.poll(missed, { timeout: 30_000 }).toEqual([{ title: "Missed call", body: `${ann.name} in Wheel`, missed: 1 }]);
    await inVain();
    await expect.poll(missed, { timeout: 30_000 }).toEqual([{ title: "2 missed calls", body: `${ann.name} in Wheel`, missed: 2 }]);
    // Ben closes it, as he would on his desktop. The next call missed is one again.
    await b.evaluate(async (tag) => {
      for (const shown of await (await navigator.serviceWorker.ready).getNotifications({ tag })) shown.close();
    }, `missed ${wheel}`);
    await expect.poll(missed).toEqual([]);
    await inVain();
    await expect.poll(missed, { timeout: 30_000 }).toEqual([{ title: "Missed call", body: `${ann.name} in Wheel`, missed: 1 }]);
    // He opens the room: it goes.
    await row(b, "Wheel").click();
    await expect.poll(missed).toEqual([]);
  } finally {
    gateway.close();
    await chrome.close();
  }
});

// A ring is its own notice, and once it is over "Missed call" is what stands of it, as on
// Android and iOS. The page announced the word that rang as a message as well ("Ann in
// Kiln", "Call"), through the service worker, which stood beside "Missed call" after the
// ring was over, until 4 December 2026 (the core no longer announces it).
test("a ring that is given up leaves only its missed call, not a message about it", async ({ browserName, launchOptions }) => {
  test.skip(browserName !== "chromium", "only the whole of Chromium shows notifications in a test");
  test.setTimeout(120_000);
  const run = runId();
  const ann = await register(`ringonann${run}`);
  const ben = await register(`ringonben${run}`);
  const gateway = await standInGateway();
  // The whole of Chromium, headless: the smaller build refuses notifications (see the tests of Web Push).
  const chrome = await chromium.launch({ ...launchOptions, channel: "chromium" });
  try {
    const b = await openPage(chrome, undefined, { permissions: ["notifications"] });
    await standInPushService(b, gateway.address);
    await signIn(b, ben);
    await b.getByTitle("Account", { exact: true }).click();
    await b.getByRole("tab", { name: "Settings" }).click();
    await b.getByRole("switch", { name: "Notifications" }).check();
    await expect(b.getByText("also when smaltino is closed")).toBeVisible();
    await b.goto("/");
    const annToken = await apiToken(ann);
    const benToken = await apiToken(ben);
    const kiln = await createPublicRoom(annToken, "Kiln", `ringonkiln-${run}`, "Firing");
    await joinRoom(benToken, kiln);
    await expect(row(b, "Kiln")).toBeVisible();
    // Ben turns to another window, with the page open.
    await attention(b, false);
    const ringing = b.getByRole("alert").filter({ hasText: `${ann.name} is calling, in Kiln` });
    const standing = () =>
      b.evaluate(async () =>
        (await (await navigator.serviceWorker.ready).getNotifications())
          .map((n) => ({ title: n.title, body: n.body, tag: n.tag }))
          .sort((x, y) => x.tag.localeCompare(y.tag)),
      );

    // Ann is in the call and rings him; a few seconds on, she gives up.
    await inCallByState(annToken, kiln, ann, true);
    await ringFor(annToken, kiln, ben);
    await expect(ringing).toBeVisible({ timeout: 30_000 });
    await b.waitForTimeout(3_000);
    await inCallByState(annToken, kiln, ann, false);
    await expect(ringing).toHaveCount(0, { timeout: 30_000 });
    // The missed call, and nothing else about the room. (Headless Chromium closes a
    // notification by itself some 25 seconds after it came: this looks well within that.)
    const missed = { title: "Missed call", body: `${ann.name} in Kiln`, tag: `missed ${kiln}` };
    await expect.poll(standing, { timeout: 20_000 }).toContainEqual(missed);
    expect(await standing()).toEqual([missed]);
  } finally {
    gateway.close();
    await chrome.close();
  }
});

// A ring the service worker shows while no tab of smaltino is open ends as the ring does, as
// on iOS: the one who called gives up, and within a second or two it is a missed call;
// answered on another device of the user's, it goes quietly; still ringing at its own end, it
// is missed then. Nothing pushes a caller's leave (the core's ring_end.rs): the worker asks
// the homeserver what became of the ring for as long as the push lets it run. The ring stood
// until it was swiped away, and no missed call was said, until 4 December 2026.
test("with no tab open, a ring whose caller gives up is a missed call at once, and one answered elsewhere goes quietly", async ({
  browserName,
  launchOptions,
}) => {
  test.skip(browserName !== "chromium", "a push is handed to the service worker through Chromium's DevTools");
  test.setTimeout(180_000);
  const run = runId();
  const ann = await register(`swendann${run}`);
  const ben = await register(`swendben${run}`);
  const gateway = await standInGateway();
  // The whole of Chromium, headless: the smaller build refuses notifications (see the tests of Web Push).
  const chrome = await chromium.launch({ ...launchOptions, channel: "chromium" });
  try {
    const b = await openPage(chrome, undefined, { permissions: ["notifications"] });
    await standInPushService(b, gateway.address);
    await signIn(b, ben);
    await b.getByTitle("Account", { exact: true }).click();
    await b.getByRole("tab", { name: "Settings" }).click();
    await b.getByRole("switch", { name: "Notifications" }).check();
    await expect(b.getByText("also when smaltino is closed")).toBeVisible();
    // Ann's room, which Ben is in, where either of them may say that they are in its call.
    const annToken = await apiToken(ann);
    const benToken = await apiToken(ben);
    const made = await fetch(`${LAB}/_matrix/client/v3/createRoom`, {
      method: "POST",
      headers: { authorization: `Bearer ${annToken}`, "content-type": "application/json" },
      body: JSON.stringify({
        name: "Kiln",
        preset: "private_chat",
        invite: [ben.userId],
        power_level_content_override: { events: { "org.matrix.msc3401.call.member": 0 } },
      }),
    });
    expect(made.ok, String(made.status)).toBe(true);
    const kiln = ((await made.json()) as { room_id: string }).room_id;
    await joinRoom(benToken, kiln);
    await b.goto("/");
    await expect(row(b, "Kiln")).toBeVisible();
    // Ben closes smaltino.
    const app = new URL(b.url()).origin;
    const push = await pushThroughDevtools(b);
    await b.goto("about:blank");
    const pushRing = (event_id: string) => push({ room_id: kiln, event_id, room_name: "Kiln", sender: ann.name, kind: "call", unread: 1 });
    const ringing = { title: `${ann.name} is calling, in Kiln`, body: "", tag: kiln };
    const missed = (n: number) => ({ title: n > 1 ? `${n} missed calls` : "Missed call", body: `${ann.name} in Kiln`, tag: `missed ${kiln}` });

    // (Headless Chromium closes a notification by itself some 25 seconds after it came, where
    // a desktop keeps it: what each step looks for comes well within that.)

    // Ann is in the call, and rings him: the homeserver wakes his browser, whose service
    // worker shows the ring.
    await inCallByState(annToken, kiln, ann, true);
    const rang = Date.now();
    await pushRing(await ringFor(annToken, kiln, ben));
    await expect.poll(() => shownByWorker(b, app), { timeout: 30_000 }).toEqual([ringing]);
    // Six seconds on, she gives up. The ring goes, and the call was missed, said at once.
    await b.waitForTimeout(Math.max(0, rang + 6_000 - Date.now()));
    await inCallByState(annToken, kiln, ann, false);
    const left = Date.now();
    await expect.poll(() => shownByWorker(b, app), { timeout: 20_000, intervals: [100] }).toEqual([missed(1)]);
    const took = Date.now() - left;
    console.log(`the ring went ${took} ms after its caller left`);
    expect(took, `the ring went ${took} ms after its caller left`).toBeLessThan(3_000);

    // She rings again, for ten seconds, and stays in the call: once its time is up while the
    // worker looks, it is missed too, and counted with the first.
    await inCallByState(annToken, kiln, ann, true);
    await b.goto("about:blank");
    await pushRing(await ringFor(annToken, kiln, ben, 10_000));
    await expect.poll(() => shownByWorker(b, app), { timeout: 30_000 }).toEqual([missed(2)]);

    // She rings once more, and Ben answers on another device of his: the ring goes, and
    // nothing is said of it.
    await b.goto("about:blank");
    await pushRing(await ringFor(annToken, kiln, ben));
    const ringShown = async () => (await shownByWorker(b, app)).filter((shown) => shown.tag === kiln);
    await expect.poll(ringShown, { timeout: 30_000 }).toEqual([ringing]);
    await inCallByState(benToken, kiln, ben, true);
    await expect.poll(ringShown, { timeout: 20_000 }).toEqual([]);
    // (The missed calls of before stand as they were, if their time has not closed them.)
    const nothingMore = async () => (await shownByWorker(b, app)).filter((shown) => shown.title !== missed(2).title);
    expect(await nothingMore()).toEqual([]);
    await b.waitForTimeout(2_000);
    expect(await nothingMore()).toEqual([]);
  } finally {
    gateway.close();
    await chrome.close();
  }
});

test("the reading view: the conversation as one column of words, chosen per room and kept", async ({ browser }) => {
  const run = runId();
  const ann = await register(`readann${run}`);
  const ben = await register(`readben${run}`);
  const a = await openPage(browser);
  const b = await openPage(browser);
  await signIn(a, ann);
  await signIn(b, ben);
  await startNew(a, "Chat with someone");
  await a.getByLabel("Who do you want to talk to?").fill(ben.userId);
  await a.getByRole("button", { name: ben.userId }).click();
  await expandSection(b, "Invites");
  await row(b, /Invitation from/).click();
  await b.getByRole("button", { name: "Accept" }).click();
  await expect(messages(a).getByText(`${ben.name} joined`)).toBeVisible();
  await say(a, "the glaze came out **blue**");
  await say(a, "and the rim crazed");
  await expect(messages(b).getByText("and the rim crazed")).toBeVisible();
  await say(b, "show me tomorrow");
  await expect(messages(a).getByText("show me tomorrow")).toBeVisible();

  // Off at first; the book in the room's header switches it on.
  const reading = a.getByRole("button", { name: "Reading view" });
  await expect(reading).toHaveAttribute("aria-pressed", "false");
  await reading.click();
  await expect(reading).toHaveAttribute("aria-pressed", "true");
  const view = a.locator(".messages.reading");
  await expect(view).toBeVisible();
  // Words, with their formatting; who speaks once for each turn; no grounds, no pictures of
  // the senders, no lines of narration; nothing to write in.
  await expect(view.locator("strong", { hasText: "blue" })).toBeVisible();
  await expect(view.locator(".reading-who")).toHaveText([ann.name, ben.name]);
  await expect(view.locator(".bubble, .avatar")).toHaveCount(0);
  await expect(view.getByText(`${ben.name} joined`)).toHaveCount(0);
  await expect(composer(a)).toHaveCount(0);
  if (process.env.SHOTS) await a.screenshot({ path: "../.lab/shots/reading-view.png" });
  // What is said meanwhile comes into it.
  await say(b, "bring the tongs");
  await expect(view.getByText("bring the tongs")).toBeVisible();
  await expect(view.locator(".reading-who")).toHaveText([ann.name, ben.name]);

  // Kept for the room: on after a reload, and off again with the same button.
  await a.reload();
  await expect(a.locator(".messages.reading")).toBeVisible();
  await a.getByRole("button", { name: "Reading view" }).click();
  await expect(composer(a)).toBeVisible();
  await expect(a.locator(".messages.reading")).toHaveCount(0);
});

/** One sliding sync request of a page: its connection, when it went out and when it was done. */
interface SyncRequest {
  conn: string;
  sent: number;
  done?: number;
}

/** Every sliding sync request the page makes from now on, in the order they go out. */
function watchSyncs(page: Page): SyncRequest[] {
  const seen: SyncRequest[] = [];
  const of = new Map<object, SyncRequest>();
  page.on("request", (request) => {
    // The older form (Synapse, asaroton) or the accepted one (`/v4/sync`).
    if (request.method() !== "POST" || !/(simplified_msc3575|\/v4)\/sync$/.test(new URL(request.url()).pathname)) return;
    let conn = "?";
    try {
      conn = String((JSON.parse(request.postData() ?? "{}") as { conn_id?: string }).conn_id ?? "?");
    } catch {
      // Not JSON: counted under "?".
    }
    const sync = { conn, sent: Date.now() };
    seen.push(sync);
    of.set(request, sync);
  });
  const done = (request: object) => {
    const sync = of.get(request);
    if (sync) sync.done = Date.now();
  };
  page.on("requestfinished", done);
  page.on("requestfailed", done);
  return seen;
}

/** How long a page is watched doing nothing. */
const IDLE_MS = 60_000;
/** The most sync requests one connection may make in that time: with the 30-second long poll the core asks for, two or three. */
const MOST_SYNCS_WHEN_IDLE = 8;
/** An answer that comes back sooner than this was not held as a long poll. */
const AT_ONCE_MS = 1000;
/** The most answers in a row that may come back at once while nothing happens. */
const MOST_AT_ONCE_IN_A_ROW = 3;

// A page with nothing to do is quiet: each of its sync connections waits at the server (a
// long poll) and asks again when that ends. Checked after a reload, which begins the room
// list's connection anew, without a `pos` and with the conn_id it had (as does the server
// forgetting where the connection stood, M_UNKNOWN_POS). A server that answered every
// request at once after that (all rooms anew, with the same `pos`) kept the page at some
// fifteen requests a second, and every other test stayed green: messages still arrived.
// This one counts what the page asks while nothing happens. Skipped with the known issue
// `sliding-sync-not-held-after-restart`.
test("an idle page is quiet after a reload: its syncs wait at the server", async ({ browser }) => {
  test.skip(knownIssue("sliding-sync-not-held-after-restart"), "this lab server does not hold a sync begun anew");
  test.setTimeout(IDLE_MS + 90_000);
  const run = runId();
  const ida = await register(`ida${run}`);
  const jak = await register(`jak${run}`);
  const a = await openPage(browser);
  const b = await openPage(browser);
  const syncs = watchSyncs(b);
  await signIn(a, ida);
  await signIn(b, jak);

  // A conversation with a message and a reaction to it, open on Jak's side.
  await startNew(a, "Chat with someone");
  await a.getByLabel("Who do you want to talk to?").fill(jak.userId);
  await a.getByRole("button", { name: jak.userId }).click();
  await expandSection(b, "Invites");
  await row(b, /Invitation from/).click();
  await b.getByRole("button", { name: "Accept" }).click();
  await expect(messages(a).getByText(`${jak.name} joined`)).toBeVisible();
  await say(a, "anyone there?");
  const said = messages(b).getByRole("listitem").filter({ has: b.locator(".text", { hasText: "anyone there?" }) });
  await expect(said).toBeVisible();
  await said.hover();
  await said.getByRole("button", { name: "React", exact: true }).click();
  await said.getByRole("button", { name: "React with 👍" }).click();
  await expect(messages(a).getByRole("button", { name: "👍, 1" })).toBeVisible();
  // Nothing more happens in the room from here on.
  await a.context().close();

  // Jak reloads, and is back in the conversation.
  await b.reload();
  await expect(said.getByRole("button", { name: "👍, 1" })).toBeVisible();

  // The start's own requests come in a quick row; the watch begins once every connection
  // has one waiting at the server. A server that never holds one is watched all the same.
  const settling = Date.now();
  const waiting = () => {
    const conns = new Set(syncs.map((s) => s.conn));
    return [...conns].every((conn) => {
      const last = syncs.filter((s) => s.conn === conn).at(-1)!;
      return last.done === undefined && Date.now() - last.sent > 2000;
    });
  };
  while (!waiting() && Date.now() - settling < 15_000) await b.waitForTimeout(250);
  const since = syncs.length;

  await b.waitForTimeout(IDLE_MS);
  const watched = syncs.slice(since);
  const noisy: string[] = [];
  for (const conn of new Set(syncs.map((s) => s.conn))) {
    const ours = watched.filter((s) => s.conn === conn);
    let [atOnce, inARow] = [0, 0];
    for (const sync of ours) {
      inARow = sync.done !== undefined && sync.done - sync.sent < AT_ONCE_MS ? inARow + 1 : 0;
      atOnce = Math.max(atOnce, inARow);
    }
    console.log(`the ${conn} connection asked ${ours.length} times in ${IDLE_MS / 1000} s of nothing; at most ${atOnce} answered at once in a row`);
    if (ours.length > MOST_SYNCS_WHEN_IDLE || atOnce > MOST_AT_ONCE_IN_A_ROW) {
      const first = ours.slice(0, 10).map((s) => (s.done === undefined ? "still waiting" : `${s.done - s.sent} ms`));
      noisy.push(
        `the ${conn} connection asked ${ours.length} times (at most ${MOST_SYNCS_WHEN_IDLE} expected), ` +
          `${atOnce} answered at once in a row (at most ${MOST_AT_ONCE_IN_A_ROW}); the first took ${first.join(", ")}`,
      );
    }
  }
  expect(noisy, `while nothing happened for ${IDLE_MS / 1000} s after a reload, the server did not hold the long polls`).toEqual([]);
});

// ── A tab left open for long: what it asks of the core, and what it keeps ──────────────────

/** What `countCoreTraffic` counts: the page's requests to the core by kind, and its streams. */
interface CoreTraffic {
  /** Requests by kind: "client:leftRooms", "subscribe:subscribeTyping", "unsubscribe", ... */
  asked: Record<string, number>;
  /** The requests that end a stream, by their number: the stream's. */
  ending: Map<number, number>;
  /** The streams the core has answered for that they ended. */
  ended: Set<number>;
  /** What the core sent after that, by stream. */
  afterEnd: number[];
  /** The requests answered, by number. */
  answered: Set<number>;
  /** Media calls whose downloads and writes to the persistent cache have not finished. */
  pendingMedia: Set<number>;
}
type CoreWindow = { core?: { worker: Worker; traffic: CoreTraffic } };

/**
 * Has the page keep count of its traffic with the core (core/worker.ts) from before it loads:
 * its requests by kind, and whatever the core still sends for a stream once it has answered
 * that the stream ended. (Not what was on its way when the page asked to end it: that is
 * dropped by the page.)
 */
async function countCoreTraffic(page: Page): Promise<void> {
  await page.addInitScript(() => {
    const traffic: CoreTraffic = { asked: {}, ending: new Map(), ended: new Set(), afterEnd: [], answered: new Set(), pendingMedia: new Set() };
    const Original = window.Worker;
    window.Worker = class extends Original {
      constructor(url: string | URL, options?: WorkerOptions) {
        super(url, options);
        // The core's is the page's first worker.
        const page = window as unknown as CoreWindow;
        if (page.core) return;
        page.core = { worker: this, traffic };
        this.addEventListener("message", ({ data }: MessageEvent<{ id?: number; event?: number }>) => {
          if (data.event !== undefined) {
            if (traffic.ended.has(data.event)) traffic.afterEnd.push(data.event);
          } else if (data.id !== undefined) {
            traffic.answered.add(data.id);
            traffic.pendingMedia.delete(data.id);
            const stream = traffic.ending.get(data.id);
            if (stream !== undefined) traffic.ended.add(stream);
          }
        });
      }
      override postMessage(message: unknown, transfer?: Transferable[] | StructuredSerializeOptions): void {
        const request = message as { id: number; op?: string; method?: string; listener?: number; handle?: number };
        if (request.op && (window as unknown as CoreWindow).core?.worker === this) {
          const kind = request.method && ["client", "subscribe", "timeline"].includes(request.op) ? `${request.op}:${request.method}` : request.op;
          traffic.asked[kind] = (traffic.asked[kind] ?? 0) + 1;
          if (kind === "client:media") traffic.pendingMedia.add(request.id);
          if (request.op === "unsubscribe") traffic.ending.set(request.id, request.listener!);
          if (request.op === "closeTimeline") traffic.ending.set(request.id, request.handle!);
        }
        super.postMessage(message, transfer as StructuredSerializeOptions);
      }
    };
  });
}

/** How many requests of a kind ("client:leftRooms") the page has made since it loaded. */
function coreAsked(page: Page, kind: string): Promise<number> {
  return page.evaluate((kind) => (window as unknown as CoreWindow).core?.traffic.asked[kind] ?? 0, kind);
}

/** Two people in two rooms of their own, made over the API, and the second signed in here; the rooms' names. */
async function twoRooms(browser: Browser, run: string, before?: (page: Page) => Promise<unknown>) {
  const ann = await register(`ann${run}`);
  const ben = await register(`ben${run}`);
  const annToken = await apiToken(ann);
  const benToken = await apiToken(ben);
  const kiln = await createPlainRoom(annToken, `Kiln ${run}`, [ben]);
  const shed = await createPlainRoom(annToken, `Shed ${run}`, [ben]);
  await joinRoom(benToken, kiln);
  await joinRoom(benToken, shed);
  const b = await openPage(browser);
  await before?.(b);
  await signIn(b, ben);
  await expect(row(b, `Kiln ${run}`)).toBeVisible();
  await expect(row(b, `Shed ${run}`)).toBeVisible();
  return { ann, ben, annToken, benToken, kiln, shed, b };
}

test("a room left on another device while the last tab is closed appears in the archive on reopening", async ({ browser }) => {
  const run = runId();
  const { benToken, kiln, shed, b } = await twoRooms(browser, run);
  const saved = await keptSession(b);
  const profile = b.context();
  await b.close();
  expect(profile.pages()).toHaveLength(0);

  const leave = await fetch(`${LAB}/_matrix/client/v3/rooms/${encodeURIComponent(shed)}/leave`, {
    method: "POST",
    headers: { authorization: `Bearer ${benToken}`, "content-type": "application/json" },
    body: "{}",
  });
  expect(leave.status).toBe(200);
  const joined = await joinedRooms(benToken);
  expect(joined).toContain(kiln);
  expect(joined).not.toContain(shed);

  const reopened = await openPage(browser, b);
  await reopened.goto("/");
  await expect(row(reopened, `Kiln ${run}`)).toBeVisible();
  expect((await keptSession(reopened)).access_token === saved.access_token).toBe(true);
  await expect(row(reopened, `Shed ${run}`)).toHaveCount(0);
  await reopened.getByRole("button", { name: "Rooms you left (1)" }).click();
  const archive = reopened.getByRole("dialog", { name: "Rooms you left" });
  await expect(archive.getByRole("list", { name: "Rooms you left" }).getByText(`Shed ${run}`, { exact: true })).toBeVisible();
  await archive.getByRole("button", { name: "Close" }).click();
  await openRow(reopened, `Kiln ${run}`);
  await expect(composer(reopened)).toBeVisible();
});

// The rooms left (under the list, "Rooms you left") are asked for when the rooms in the list
// change: one left goes from it, one joined again comes. They were asked for at every move of
// the list, which is every message anywhere, three times each (now, and twice later for a
// leave that sync tells of before it holds): a tab where much was said asked all the time.
test("the rooms left are asked for when the list's rooms change, not at every message", async ({ browser }) => {
  const run = runId();
  const { annToken, benToken, kiln, shed, b } = await twoRooms(browser, run, countCoreTraffic);
  // The asks that follow the list's coming are over (the last after five seconds).
  await b.waitForTimeout(6_000);
  const before = await coreAsked(b, "client:leftRooms");
  expect(before).toBeGreaterThan(0);
  // Ann talks in one of the rooms: each message moves the list.
  for (const n of [1, 2, 3, 4]) {
    await sayRaw(annToken, kiln, `glaze ${n}`);
    await expect(row(b, `Kiln ${run}`)).toContainText(`glaze ${n}`);
  }
  expect(await coreAsked(b, "client:leftRooms")).toBe(before);
  // Ben leaves the other on another device: it goes from the list, and is among those left.
  const left = await fetch(`${LAB}/_matrix/client/v3/rooms/${encodeURIComponent(shed)}/leave`, {
    method: "POST",
    headers: { authorization: `Bearer ${benToken}`, "content-type": "application/json" },
    body: "{}",
  });
  expect(left.ok).toBe(true);
  await expect(row(b, `Shed ${run}`)).toHaveCount(0);
  await expect(b.getByRole("button", { name: "Rooms you left (1)" })).toBeVisible();
  expect(await coreAsked(b, "client:leftRooms")).toBeGreaterThan(before);
});

// Pictures and avatars are made into object URLs once and kept, so that one seen a moment ago is
// there at once when it comes back; those nothing shows any more are let go beyond a number
// (media.ts, KEPT_UNSHOWN), the longest unseen first, and one on the screen never. They were
// never let go: every picture ever seen in the tab stayed in its memory. Here the number is
// two (it is two hundred), reached in the page's own module (the tests run on Vite's server).
test("pictures no longer shown are let go beyond a number, never one on the screen", async ({ browser }) => {
  const run = runId();
  const { annToken, kiln, shed, b } = await twoRooms(browser, run, (page) =>
    page.addInitScript(() => {
      // Every object URL made, and those let go.
      const made = new Set<string>();
      const gone = new Set<string>();
      const create = URL.createObjectURL.bind(URL);
      const revoke = URL.revokeObjectURL.bind(URL);
      URL.createObjectURL = (object) => {
        const url = create(object);
        made.add(url);
        return url;
      };
      URL.revokeObjectURL = (url) => {
        made.delete(url);
        gone.add(url);
        revoke(url);
      };
      (window as unknown as { objectUrls: { made: Set<string>; gone: Set<string> } }).objectUrls = { made, gone };
    }),
  );
  const still = readFileSync(PICTURE);
  for (const n of [1, 2, 3, 4]) {
    const uploaded = await fetch(`${LAB}/_matrix/media/v3/upload?filename=glaze-${n}.png`, {
      method: "POST",
      headers: { authorization: `Bearer ${annToken}`, "content-type": "image/png" },
      body: new Uint8Array(still),
    });
    expect(uploaded.ok).toBe(true);
    const url = ((await uploaded.json()) as { content_uri: string }).content_uri;
    await sendRaw(annToken, kiln, { msgtype: "m.image", body: `glaze-${n}.png`, url, info: { mimetype: "image/png", size: still.length, w: 64, h: 48 } });
  }
  await sendRaw(annToken, shed, { msgtype: "m.text", body: "only words here" });
  await b.evaluate(async () => {
    const path = "/src/media.ts";
    const media = (await import(path)) as { KEPT_UNSHOWN: { urls: number } };
    media.KEPT_UNSHOWN.urls = 2;
  });
  const alive = () => b.evaluate(() => (window as unknown as { objectUrls: { made: Set<string> } }).objectUrls.made.size);
  /** Whether all four pictures are on the screen, drawn, and none of them by a URL let go. */
  const allFour = () =>
    b.evaluate(() => {
      const { gone } = (window as unknown as { objectUrls: { gone: Set<string> } }).objectUrls;
      const shown = [...document.querySelectorAll<HTMLImageElement>(".messages button.picture img")];
      return shown.length === 4 && shown.every((img) => img.complete && img.naturalWidth > 0 && !gone.has(img.src));
    });
  for (const round of [1, 2, 3]) {
    await row(b, `Kiln ${run}`).click();
    await expect.poll(allFour, `round ${round}: the four pictures shown`).toBe(true);
    // Shown, they are kept, whatever the number.
    expect(await alive()).toBe(4);
    await row(b, `Shed ${run}`).click();
    await expect(messages(b).getByText("only words here")).toBeVisible();
    // Gone from the screen: two kept, two let go.
    await expect.poll(alive, `round ${round}: the pictures kept once none was shown`).toBe(2);
  }
});

// The count on the tab's icon is drawn anew when the count changes, and written once on each of
// its icons. Every change wrote them twice: the plain icon first (the effect's clean-up), then
// the new drawing; each written address has the browser load the icon again.
test("the tab's icon is written once on each of its icons when its count changes, never plain in between", async ({ browser }) => {
  const run = runId();
  const { annToken, kiln, b } = await twoRooms(browser, run);
  await attention(b, false);
  // Every address written to the tab's icons from here on.
  await b.evaluate(() => {
    const written: string[] = [];
    (window as unknown as { iconWrites: string[] }).iconWrites = written;
    new MutationObserver((changes) => {
      for (const change of changes) {
        const link = change.target as Element;
        if (link.matches('link[rel~="icon"]')) written.push(link.getAttribute("href") ?? "");
      }
    }).observe(document.head, { subtree: true, attributes: true, attributeFilter: ["href"] });
  });
  const writes = () => b.evaluate(() => (window as unknown as { iconWrites: string[] }).iconWrites.map((href) => (href.startsWith("data:image/png") ? "drawn" : href)));
  await sayRaw(annToken, kiln, "one");
  await expect(b).toHaveTitle("(1) smaltino");
  await expect.poll(writes).toEqual(["drawn", "drawn"]);
  await sayRaw(annToken, kiln, "two");
  await expect(b).toHaveTitle("(2) smaltino");
  await expect.poll(writes).toEqual(["drawn", "drawn", "drawn", "drawn"]);
  // Read: the plain icons again, each once.
  await row(b, `Kiln ${run}`).click();
  await attention(b, true);
  await expect(b).toHaveTitle("smaltino");
  await expect.poll(writes).toEqual(["drawn", "drawn", "drawn", "drawn", "/favicon.ico", "/favicon.svg"]);
  expect(await b.locator('link[rel~="icon"]').count()).toBe(2);
});

// A stream of the core's updates ended before the core had it going (the page asks for it, and
// ends it, before the answer to the first has come: a menu opened and closed at once) sends
// nothing once its end is answered, and nothing is left running for it in the worker. The end
// came first and found nothing to end; the stream was kept when it had begun, and sent its
// updates for as long as the tab lived. Asked here as the page would, of two streams that take
// a moment to begin (both read the store first), and then changed under them.
test("a stream ended before it has begun sends nothing after its end", async ({ browser }) => {
  const run = runId();
  const ann = await register(`ann${run}`);
  const token = await apiToken(ann);
  const a = await openPage(browser);
  await countCoreTraffic(a);
  await signIn(a, ann);
  const streams = await a.evaluate(() => {
    const { worker, traffic } = (window as unknown as CoreWindow).core!;
    const numbers: number[] = [];
    for (let i = 0; i < 6; i++) {
      // (Far beyond the numbers the page gives its own.)
      const n = 1_000_000_000 + 2 * i;
      numbers.push(n);
      worker.postMessage({ id: n, op: "subscribe", method: i % 2 ? "subscribePictureRules" : "subscribeThemeChoice", args: [], listener: n });
      traffic.ending.set(n + 1, n);
      worker.postMessage({ id: n + 1, op: "unsubscribe", listener: n });
    }
    return numbers;
  });
  const answered = () => a.evaluate((numbers) => numbers.every((n) => (window as unknown as CoreWindow).core!.traffic.ended.has(n)), streams);
  await expect.poll(answered).toBe(true);
  // What both were about changes, on another device: the page's own streams hear of it.
  await setAccountData(token, ann.userId, "net.oele.smaltino.theme", { theme: "nord", accent: "gold" });
  await expect.poll(() => a.evaluate(() => localStorage.getItem("smaltino.theme"))).toContain("nord");
  await setAccountData(token, ann.userId, "m.media_preview_config", { media_previews: "off", invite_avatars: "off" });
  await a.waitForTimeout(2_000);
  expect(await a.evaluate(() => (window as unknown as CoreWindow).core!.traffic.afterEnd)).toEqual([]);
});

/**
 * Has the lab server's admin suspend, unsuspend, lock or unlock `user` (scripts/lab-admin.py);
 * false, with a line that says why, where the lab cannot be its admin (an older lab server).
 */
function labAdmin(what: "suspend" | "unsuspend" | "lock" | "unlock", user: User): boolean {
  const done = spawnSync("python3", [resolve("../scripts/lab-admin.py"), what, user.userId], {
    env: { ...process.env, SMALTINO_LAB_URL: LAB, LAB_SERVER: "" },
    encoding: "utf8",
  });
  if (done.status !== 0) console.log(`NOTED: the lab's admin could not ${what} ${user.userId}: ${done.stdout}${done.stderr}`);
  return done.status === 0;
}

/** A message from `token` over the raw API, each with a transaction of its own. */
async function sayRaw(token: string, roomId: string, body: string): Promise<void> {
  const path = `/_matrix/client/v3/rooms/${encodeURIComponent(roomId)}/send/m.room.message/say-${Date.now()}-${Math.random()}`;
  const answer = await fetch(`${LAB}${path}`, {
    method: "PUT",
    headers: { authorization: `Bearer ${token}`, "content-type": "application/json" },
    body: JSON.stringify({ msgtype: "m.text", body }),
  });
  expect(answer.ok, `send: ${answer.status}`).toBe(true);
}

/** With SHOTS=1, a picture of the page for the design notes (.lab/design/shots/web). */
async function designShot(page: Page, name: string): Promise<void> {
  if (process.env.SHOTS) await page.screenshot({ path: `../.lab/design/shots/web/${name}.png` });
}

/** The colour on the screen at a point of the page, as "rgb(r, g, b)": what is drawn there, all of it. */
async function pixelAt(page: Page, x: number, y: number): Promise<string> {
  const png = await page.screenshot({ clip: { x: Math.round(x), y: Math.round(y), width: 1, height: 1 } });
  // Its compressed lines (PNG's chunks: length, kind, data, check), unpacked. The first
  // pixel of the first line is as it is, whatever filter the line has.
  const data: Buffer[] = [];
  for (let at = 8; at < png.length; at += 12 + png.readUInt32BE(at)) {
    if (png.toString("ascii", at + 4, at + 8) === "IDAT") data.push(png.subarray(at + 8, at + 8 + png.readUInt32BE(at)));
  }
  const [, r, g, b] = inflateSync(Buffer.concat(data));
  return `rgb(${r}, ${g}, ${b})`;
}

test("a suspended or locked account is told so, and what still works keeps working", async ({ browser }) => {
  test.setTimeout(150_000);
  const run = runId();
  const ann = await register(`restricted${run}`);
  const bob = await register(`talker${run}`);
  const bobToken = await apiToken(bob);
  const roomId = await createPlainRoom(bobToken, `Glaze ${run}`, [ann]);
  await joinRoom(await apiToken(ann), roomId);
  const a = await openPage(browser);
  await signIn(a, ann);
  await row(a, `Glaze ${run}`).click();
  await say(a, "before");
  const sent = (text: string) => messages(a).getByRole("listitem").filter({ hasText: text }).getByRole("img", { name: "Sent" });
  await expect(sent("before")).toBeVisible();

  // Suspended: the message is refused, and the app says why, over the list and in the
  // composer's place; nothing that would be refused is offered.
  test.skip(!labAdmin("suspend", ann), "the lab server cannot suspend an account");
  // (asaroton refuses a suspended account's typing notice as well: there the refusal comes
  // while the message is written, and the composer may give way before it is sent.)
  await composer(a).fill("while suspended");
  const sentWhileSuspended = await composer(a)
    .press("Enter", { timeout: 3_000 })
    .then(() => true)
    .catch(() => false);
  const words = "Your account is suspended: you can read, but not send";
  const overList = a.locator("aside .banner.account-suspended");
  const inPlaceOfComposer = a.locator(".banner.foot.account-suspended");
  await expect(overList).toHaveText(words);
  await expect(inPlaceOfComposer).toHaveText(words);
  await expect(composer(a)).toHaveCount(0);
  const unsent = messages(a).getByRole("group", { name: "This message was not sent" });
  if (sentWhileSuspended) await expect(unsent).toBeVisible();
  await expect(a.getByRole("button", { name: "New chat, room or space" })).toHaveCount(0);
  await messages(a).getByRole("listitem").filter({ hasText: "before" }).hover();
  await expect(a.getByRole("group", { name: "Message actions" }).getByRole("button", { name: "React" })).toHaveCount(0);
  await designShot(a, "account-suspended-light");
  // Reading goes on.
  await sayRaw(bobToken, roomId, "you can still read this");
  await expect(messages(a).getByText("you can still read this")).toBeVisible();
  // The profile cannot be changed, and says why.
  await a.getByTitle("Account", { exact: true }).click();
  await a.getByRole("tab", { name: "Profile" }).click();
  const account = a.getByRole("dialog", { name: "Account" });
  await expect(account.getByRole("button", { name: "Change name" })).toBeDisabled();
  await expect(account.getByText(words)).toBeVisible();
  await a.keyboard.press("Escape");

  // Lifted: the app finds that by itself, and the refused message goes when tried again.
  expect(labAdmin("unsuspend", ann)).toBe(true);
  await expect(overList).toHaveCount(0, { timeout: 30_000 });
  await expect(composer(a)).toBeEnabled();
  if (sentWhileSuspended) {
    await unsent.getByRole("button", { name: "Try again" }).click();
  } else {
    await say(a, "while suspended");
  }
  await expect(sent("while suspended")).toBeVisible();

  // Locked: everything gives way to what happened, and the way to sign out. (Bob's message
  // ends the sync's request under way; the next one is refused.)
  expect(labAdmin("lock", ann)).toBe(true);
  await sayRaw(bobToken, roomId, "something for the sync");
  const locked = a.getByRole("heading", { name: "Your account is locked" });
  await expect(locked).toBeVisible();
  await expect(a.getByRole("navigation", { name: "Rooms" })).toHaveCount(0);
  await designShot(a, "account-locked-light");
  // The session is kept: loaded again, the page is locked from the first moment.
  await a.reload();
  await expect(locked).toBeVisible();
  // Signing out is asked once more; not now.
  await a.getByRole("button", { name: "Sign out" }).click();
  const asked = a.getByRole("alertdialog", { name: "Sign out?" });
  await expect(asked).toBeVisible();
  await designShot(a, "account-locked-sign-out-light");
  await asked.getByRole("button", { name: "Cancel" }).click();
  await expect(asked).toHaveCount(0);

  // Unlocked: back to where it was, with no new start.
  expect(labAdmin("unlock", ann)).toBe(true);
  await expect(a.getByRole("navigation", { name: "Rooms" })).toBeVisible({ timeout: 30_000 });
  await row(a, `Glaze ${run}`).click();
  await sayRaw(bobToken, roomId, "after the lock");
  await expect(messages(a).getByText("after the lock")).toBeVisible({ timeout: 75_000 });
  await say(a, "back again");
  await expect(sent("back again")).toBeVisible();

  // Locked again: signing out works, and leaves the sign-in form.
  expect(labAdmin("lock", ann)).toBe(true);
  await sayRaw(bobToken, roomId, "once more for the sync");
  await expect(locked).toBeVisible();
  await a.getByRole("button", { name: "Sign out" }).click();
  await a.getByRole("alertdialog", { name: "Sign out?" }).getByRole("button", { name: "Sign out" }).click();
  await expect(a.getByLabel("Server")).toBeVisible({ timeout: 30_000 });
  expect(labAdmin("unlock", ann)).toBe(true);
});
