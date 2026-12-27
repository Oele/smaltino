import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { type Browser, type BrowserContextOptions, expect, type Locator, type Page, type Route, test } from "@playwright/test";
import type { TimelineItem } from "../src/core";
import { foldRoomChanges } from "../src/room-changes";
import {
  apiToken, banFromRoom, createEncryptedRoom, createPlainRoom, downloadMedia, filesIn, joinRoom, LAB, rawEvents, redact, register, roomInfo, runId, sendRaw, sendState, setAccountData,
  type User,
} from "./lab";

// What a conversation keeps and shows of itself: the messages pinned over it (PinnedBar.tsx), the
// changes of its room, in one line where there are many (room-changes.ts), and what can be done
// with a picture that is looked at (Viewer.tsx).
// With SMALTINO_MEDIA_SHOTS, pictures of it go to that folder.

const errors: string[] = [];
const pages: Page[] = [];

test.beforeEach(() => {
  errors.length = 0;
  pages.length = 0;
});

// An error nobody caught, or data that did not fit what was there, fails the test that caused it.
test.afterEach(async () => {
  expect(errors).toEqual([]);
  if (test.info().status === test.info().expectedStatus) for (const page of pages) await page.context().close();
});

async function openPage(browser: Browser, size?: { width: number; height: number }, options?: BrowserContextOptions): Promise<Page> {
  const context = await browser.newContext({ reducedMotion: "reduce", ...(size && { viewport: size }), ...options });
  const page = await context.newPage();
  page.on("pageerror", (e) => errors.push(e.message));
  page.on("console", (message) => {
    // (Playwright's trace asks for the bytes of a picture that could not be drawn; the app does not.)
    if (message.text().startsWith("Connecting to 'blob:")) return;
    if (message.text().includes("Content Security Policy") || message.text().includes("did not fit what changed")) errors.push(message.text());
  });
  pages.push(page);
  return page;
}

async function signIn(page: Page, user: User) {
  await page.goto("/");
  await page.getByLabel("Server").fill(LAB);
  await page.getByLabel("Username").fill(user.name);
  await page.getByLabel("Password").fill(user.password);
  await page.getByRole("button", { name: "Sign in" }).click();
  await expect(page.getByRole("navigation", { name: "Rooms" })).toBeVisible();
}

/** Opens a room by its row, again until it is open: rooms just made move in the list. */
async function openRow(page: Page, name: string) {
  await expect(async () => {
    await page.getByRole("navigation", { name: "Rooms" }).locator("button.room-row").filter({ hasText: name }).click();
    await expect(page.locator(".room > header").getByRole("heading", { name })).toBeVisible({ timeout: 2000 });
  }).toPass();
}

const messages = (page: Page) => page.getByRole("list", { name: "Messages" });
const text = (token: string, room: string, body: string) => sendRaw(token, room, { msgtype: "m.text", body });
const pin = (token: string, room: string, ...events: string[]) => sendState(token, room, "m.room.pinned_events", "", { pinned: events });

/** A picture of the page as it is, in light and dark. */
async function shot(page: Page, name: string) {
  const folder = process.env.SMALTINO_MEDIA_SHOTS;
  if (!folder) return;
  for (const colorScheme of ["light", "dark"] as const) {
    await page.emulateMedia({ colorScheme, reducedMotion: "reduce" });
    await page.waitForTimeout(400);
    await page.screenshot({ path: `${folder}/${name}-${colorScheme}.png` });
  }
  await page.emulateMedia({ colorScheme: "light", reducedMotion: "reduce" });
}

/** How far down the page something stands, once it stands still. */
async function standsAt(it: Locator): Promise<number> {
  let last = NaN;
  await expect(async () => {
    const now = (await it.boundingBox())?.y ?? NaN;
    const same = Math.abs(now - last) < 0.5;
    last = now;
    expect(same).toBe(true);
  }).toPass({ intervals: [100, 150, 200] });
  return last;
}

const pinBar = (page: Page) => page.locator(".room-main").getByRole("group", { name: "Pinned messages" });
const preview = (page: Page) => pinBar(page).getByRole("button", { name: /pinned message/i });
const pinList = (page: Page) => page.getByRole("complementary", { name: "Pinned messages" });

test("the bar over a conversation steps through what is pinned, and leads to the list of it", async ({ browser }) => {
  const run = runId();
  const ida = await register(`pinida${run}`);
  const token = await apiToken(ida);
  const name = `Kiln notes ${run}`;
  const room = await createPlainRoom(token, name);
  const other = `Glazes ${run}`;
  await createPlainRoom(token, other);
  const first = await text(token, room, "Let the kiln cool");
  const picture = await sendRaw(token, room, { msgtype: "m.image", body: "shelf.png", url: "mxc://nowhere.example/shelf" });
  const last = await text(token, room, "Check the temperature");
  await pin(token, room, first, picture, last);
  const page = await openPage(browser);
  await signIn(page, ida);
  await openRow(page, name);
  const marked = messages(page).locator("li.message.found");

  // The one pinned last first. Pressed, it leads there, and the one before it is next, under the same key.
  await expect(preview(page)).toHaveAccessibleName(/^Pinned message 1 of 3 .*Check the temperature$/);
  await shot(page, "pin-bar");
  await preview(page).press("Enter");
  await expect(marked).toContainText("Check the temperature");
  await expect(preview(page)).toBeFocused();
  await expect(preview(page)).toHaveAccessibleName(/^Pinned message 2 of 3 .*shelf\.png$/);
  // What is said in the room does not move it back.
  await text(token, room, "Both noted.");
  await expect(messages(page).getByText("Both noted.")).toBeVisible();
  await expect(preview(page)).toHaveAccessibleName(/^Pinned message 2 of 3 /);
  await preview(page).click();
  await expect(preview(page)).toHaveAccessibleName(/^Pinned message 3 of 3 .*Let the kiln cool$/);
  await preview(page).click();
  await expect(marked).toContainText("Let the kiln cool");
  await expect(preview(page)).toHaveAccessibleName(/^Pinned message 1 of 3 /);

  // Another room has its own; and back here it begins at the last one again.
  await preview(page).click();
  await openRow(page, other);
  await expect(pinBar(page)).toHaveCount(0);
  await openRow(page, name);
  await expect(preview(page)).toHaveAccessibleName(/^Pinned message 1 of 3 /);

  // On a narrow page the list takes the conversation's place; what is unpinned there is gone from the bar.
  await page.setViewportSize({ width: 390, height: 780 });
  await shot(page, "pin-bar-narrow");
  await pinBar(page).getByRole("button", { name: "View all" }).click();
  await expect(pinList(page).getByRole("listitem")).toHaveCount(3);
  await pinList(page).getByRole("listitem").filter({ hasText: "Check the temperature" }).getByRole("button", { name: "Unpin" }).click();
  await expect(pinList(page).getByRole("listitem")).toHaveCount(2);
  await pinList(page).getByRole("button", { name: "Close" }).click();
  await expect(preview(page)).toHaveAccessibleName(/^Pinned message 1 of 2 .*shelf\.png$/);
  await pin(token, room, first);
  await text(token, room, "One rule left.");
  await expect(preview(page)).toHaveAccessibleName(/^1 pinned message .*Let the kiln cool$/);
  await pinBar(page).getByRole("button", { name: "View all" }).click();
  await pinList(page).getByRole("button", { name: "Unpin" }).click();
  await expect(pinList(page).getByText("Nothing is pinned here any more.")).toBeVisible();
  await pinList(page).getByRole("button", { name: "Close" }).click();
  await expect(pinBar(page)).toHaveCount(0);
});

test("the pin bar passes over whoever is ignored, and hides what a spoiler hides", async ({ browser }) => {
  const run = runId();
  const [ida, ben] = [await register(`pinown${run}`), await register(`pinign${run}`)];
  const [token, other] = [await apiToken(ida), await apiToken(ben)];
  const name = `Shelf ${run}`;
  const room = await createPlainRoom(token, name, [ben]);
  await joinRoom(other, room);
  const spoiler = await sendRaw(token, room, {
    msgtype: "m.text", body: "The winner is [Spoiler](the blue vase)", format: "org.matrix.custom.html",
    formatted_body: "The winner is <span data-mx-spoiler>the blue vase</span>",
  });
  const theirs = await text(other, room, "Mine is the best shelf");
  await text(token, room, "The kiln is cold");
  await pin(token, room, spoiler, theirs);
  const page = await openPage(browser);
  await signIn(page, ida);
  await openRow(page, name);
  await expect(preview(page)).toHaveAccessibleName(/^Pinned message 1 of 2 .*Mine is the best shelf$/);
  await setAccountData(token, ida.userId, "m.ignored_user_list", { ignored_users: { [ben.userId]: {} } });
  // (Nothing of such a message is told, as in a room's row and a notification.)
  await expect(preview(page)).toHaveAccessibleName(/^Pinned message 2 of 2 .*Message with a spoiler$/);
  await expect(pinBar(page)).not.toContainText("blue vase");
  await expect(pinBar(page)).not.toContainText("best shelf");
  // Round again it stays with what is shown.
  await preview(page).click();
  await expect(preview(page)).toHaveAccessibleName(/^Pinned message 2 of 2 /);
  // Nothing left to show: no bar; the button over the conversation still leads to the list.
  await pin(token, room, theirs);
  await text(token, room, "Swept the floor");
  await expect(pinBar(page)).toHaveCount(0);
  await expect(page.locator(".room > header").getByRole("button", { name: "1 pinned message" })).toBeVisible();
});

test("a pinned message that is deleted is gone from the bar and the list at once", async ({ browser }) => {
  const run = runId();
  const ida = await register(`pindel${run}`);
  const token = await apiToken(ida);
  const name = `Firing notes ${run}`;
  const room = await createPlainRoom(token, name);
  const kept = await text(token, room, "Never open it hot");
  const old = await text(token, room, "The old firing schedule");
  await pin(token, room, kept, old);
  await text(token, room, "A newer note");
  const page = await openPage(browser);
  await signIn(page, ida);
  await openRow(page, name);
  await expect(preview(page)).toHaveAccessibleName(/^Pinned message 1 of 2 .*The old firing schedule$/);
  await pinBar(page).getByRole("button", { name: "View all" }).click();
  await expect(pinList(page).getByRole("listitem")).toHaveCount(2);
  await expect(messages(page).getByText("A newer note")).toBeVisible();
  // Deleted elsewhere, with nothing said in the room after it, and the list open beside it.
  await redact(token, room, old);
  await expect(messages(page).getByText("Message deleted")).toBeVisible();
  await expect(pinList(page).getByRole("listitem")).toHaveCount(1);
  await expect(pinList(page)).not.toContainText("old firing schedule");
  await expect(preview(page)).toHaveAccessibleName(/^1 pinned message .*Never open it hot$/);
  await expect(page.locator(".room > header").getByRole("button", { name: "1 pinned message" })).toBeVisible();
  // Nor does it come back with the next word in the room, or a new look at the list.
  await text(token, room, "Swept the floor");
  await expect(messages(page).getByText("Swept the floor")).toBeVisible();
  await pinList(page).getByRole("button", { name: "Close" }).click();
  await pinBar(page).getByRole("button", { name: "View all" }).click();
  await expect(pinList(page).getByRole("listitem")).toHaveCount(1);
});

// (Above what the conversation holds nothing shows that it changed: the bar kept the old words, and
// a deleted message, until something was said in the room or the list was opened.)
test("a pinned message far back that is corrected or deleted changes in the bar, with nothing said after it", async ({ browser }) => {
  const run = runId();
  const lea = await register(`pinfar${run}`);
  const token = await apiToken(lea);
  const name = `Kiln diary ${run}`;
  const room = await createPlainRoom(token, name);
  const kept = await text(token, room, "Never open it hot");
  const old = await text(token, room, "The old firing schedule");
  await pin(token, room, kept, old);
  for (let day = 1; day <= 60; day += 1) await text(token, room, `day ${day} of the diary`);
  const page = await openPage(browser);
  await signIn(page, lea);
  await openRow(page, name);
  await expect(messages(page).getByText("day 60 of the diary")).toBeVisible();
  await expect(preview(page)).toHaveAccessibleName(/^Pinned message 1 of 2 .*The old firing schedule$/);
  await expect(messages(page).getByText("The old firing schedule")).toHaveCount(0);
  await sendRaw(token, room, {
    msgtype: "m.text",
    body: "* The new firing schedule",
    "m.new_content": { msgtype: "m.text", body: "The new firing schedule" },
    "m.relates_to": { rel_type: "m.replace", event_id: old },
  });
  await expect(preview(page)).toHaveAccessibleName(/^Pinned message 1 of 2 .*The new firing schedule$/);
  await redact(token, room, old);
  await expect(preview(page)).toHaveAccessibleName(/^1 pinned message .*Never open it hot$/);
  await redact(token, room, kept);
  await expect(pinBar(page)).toHaveCount(0);
});

test("what is being read stays where it is as the pin bar comes and goes", async ({ browser }) => {
  const run = runId();
  const ida = await register(`pinstill${run}`);
  const token = await apiToken(ida);
  const name = `Long log ${run}`;
  const room = await createPlainRoom(token, name);
  const events: string[] = [];
  for (let n = 1; n <= 45; n++) events.push(await text(token, room, `line ${n} of the log`));
  const page = await openPage(browser, { width: 1000, height: 640 });
  await signIn(page, ida);
  await openRow(page, name);
  await expect(messages(page).getByText("line 45 of the log")).toBeInViewport();
  await messages(page).getByText("line 40 of the log").hover();
  await page.mouse.wheel(0, -900);
  const inSight = async () => {
    const view = (await page.locator(".messages").boundingBox())!;
    for (let n = 45; n > 0; n--) {
      const box = await messages(page).getByText(`line ${n} of the log`, { exact: true }).boundingBox();
      if (box && box.y > view.y + 150 && box.y + box.height < view.y + view.height - 60) return n;
    }
    throw new Error("nothing in sight");
  };
  await expect(page.getByRole("button", { name: "Jump to the latest message" })).toBeVisible();
  const read = messages(page).getByText(`line ${await inSight()} of the log`, { exact: true });
  const before = await standsAt(read);
  // (Said after it, as only that tells an open conversation of a change of the pins.)
  await pin(token, room, events[2]!);
  await text(token, room, "pinned the third");
  await expect(preview(page)).toBeVisible();
  expect(Math.abs((await standsAt(read)) - before), "as the bar came").toBeLessThan(1.5);
  await pin(token, room);
  await text(token, room, "and off it again");
  await expect(pinBar(page)).toHaveCount(0);
  expect(Math.abs((await standsAt(read)) - before), "as the bar went").toBeLessThan(1.5);
  // At the end the end is kept, bar or not.
  await page.getByRole("button", { name: "Jump to the latest message" }).click();
  const latest = messages(page).getByText("and off it again");
  await expect(latest).toBeInViewport();
  await pin(token, room, events[2]!);
  await text(token, room, "pinned once more");
  await expect(preview(page)).toBeVisible();
  await expect(messages(page).getByText("pinned once more")).toBeInViewport();
});

const topic = (token: string, room: string, words: string) => sendState(token, room, "m.room.topic", "", { topic: words });
const changed = (page: Page, event: string) => messages(page).locator(`li.narration[data-event-id="${event}"]`);
const foldLine = (page: Page) => messages(page).getByRole("button", { name: /^\d+ room changes$/ });

test("only small changes of the room that follow each other make one line", () => {
  const event = (id: string, type: string, folds = false) => ({ kind: "event", id, event_id: `$${id}`, folds, body: { type } }) as TimelineItem;
  const run = [event("a", "membership", true), event("b", "profile_change", true), event("c", "state", true)];
  const more = [event("d", "state", true), event("e", "membership", true), event("f", "membership", true)];
  const none = new Set<string>();
  // (What does not fold is the core's to say: someone removed or banned, the room encrypted.)
  const between: TimelineItem[] = [
    event("removed", "membership"), event("sealed", "state"), event("call", "call"), event("message", "text"), event("deleted", "redacted"),
    { kind: "date_divider", id: "day", timestamp: 0 }, { kind: "read_marker", id: "new" }, { kind: "timeline_start", id: "start" },
  ];
  for (const other of between) {
    const short = [...run.slice(0, 2), other, more[0]!];
    expect(foldRoomChanges(short, none)).toEqual(short);
    const rows = foldRoomChanges([...run, other, ...more], none);
    expect(rows).toMatchObject([{ kind: "room_changes", changes: run, expanded: false }, other, { kind: "room_changes", changes: more, expanded: false }]);
    // Open for the one that is gone to, and for those that were opened; the other run stays as it is.
    expect(foldRoomChanges([...run, other, ...more], none, "$b").slice(1)).toEqual([...run, other, rows[2]]);
    expect(foldRoomChanges([...run, other, ...more], new Set(["$c"])).slice(1)).toEqual([...run, other, rows[2]]);
  }
  // A run that grows at its start keeps its line, and one that grows at either end stays open.
  const drawn = new Set(foldRoomChanges(run, none).map((row) => row.id));
  const grown = [event("earlier", "state", true), ...run, event("later", "state", true)];
  expect(foldRoomChanges(grown, none, undefined, drawn)).toMatchObject([{ id: "changes:$a", changes: grown }]);
  expect(foldRoomChanges(grown, new Set(["$a", "$b", "$c"]), undefined, drawn).slice(1)).toEqual(grown);
});

test("three changes of the room fold into a line that opens, and what matters stays in sight", async ({ browser }) => {
  const run = runId();
  const [vera, ben] = [await register(`fold${run}`), await register(`folded${run}`)];
  const [token, other] = [await apiToken(vera), await apiToken(ben)];
  const name = `Pottery ${run}`;
  const room = await createPlainRoom(token, name, [ben]);
  await joinRoom(other, room);
  await createPlainRoom(token, `Gallery ${run}`);
  await text(token, room, "Before the changes");
  const page = await openPage(browser);
  await signIn(page, vera);
  await openRow(page, name);
  await expect(messages(page).getByText("Before the changes")).toBeVisible();
  // (The room's own beginning, folded already.)
  const before = 1;
  await expect(foldLine(page)).toHaveCount(before);

  // Two stand by themselves; the third makes one line of them.
  const first = await topic(token, room, "Wheels");
  const second = await topic(token, room, "Glazes");
  await expect(changed(page, first)).toContainText("changed the topic");
  await expect(changed(page, second)).toBeVisible();
  const third = await topic(token, room, "Kilns");
  await expect(foldLine(page)).toHaveCount(before + 1);
  const line = foldLine(page).last();
  await expect(line).toHaveText("3 room changes");
  await expect(line).toHaveAttribute("aria-expanded", "false");
  for (const event of [first, second, third]) await expect(changed(page, event)).toHaveCount(0);
  await expect(messages(page).getByText("Before the changes")).toBeVisible();
  await shot(page, "changes-folded");

  // Opened by the keys, it keeps the focus, and stays open as one more comes.
  await line.press("Enter");
  await expect(line).toHaveAttribute("aria-expanded", "true");
  await expect(line).toBeFocused();
  const fourth = await topic(token, room, "Firing");
  await expect(line).toHaveText("4 room changes");
  for (const event of [first, second, third, fourth]) await expect(changed(page, event)).toContainText("changed the topic");
  await shot(page, "changes-open");

  // Whoever is removed or banned stays in sight, between other changes too.
  await banFromRoom(token, room, ben, "glaze in the sink");
  for (const words of ["Shelves", "Tools", "Aprons"]) await topic(token, room, words);
  await expect(foldLine(page)).toHaveCount(before + 2);
  await expect(messages(page).getByText("banned").filter({ hasText: "glaze in the sink" })).toBeVisible();
  await expect(foldLine(page).last()).toHaveText("3 room changes");
  await expect(foldLine(page).last()).toHaveAttribute("aria-expanded", "false");

  // Closed; a link to one of them opens its line, and marks it until one moves on.
  const lineOf = foldLine(page).nth(before);
  await lineOf.press("Space");
  await expect(lineOf).toHaveAttribute("aria-expanded", "false");
  await expect(lineOf).toBeFocused();
  await expect(changed(page, second)).toHaveCount(0);
  const link = `https://matrix.to/#/${room}/${second}`;
  await text(token, room, `The earlier topic: ${link}`);
  await messages(page).getByRole("link", { name: link }).click();
  await expect(changed(page, second)).toBeInViewport();
  await expect(changed(page, second)).toHaveClass(/found/);
  await expect(lineOf).toHaveAttribute("aria-expanded", "true");
  await expect(page.getByText("Looking for the message…")).toHaveCount(0);
  await shot(page, "changes-linked");
  await page.getByRole("textbox", { name: "Message" }).fill("moving on");
  await expect(changed(page, second)).not.toHaveClass(/found/);
  await page.getByRole("textbox", { name: "Message" }).clear();

  // Closed again for whoever comes back to the room; and legible, all of it, at twice the size of text.
  await openRow(page, `Gallery ${run}`);
  await openRow(page, name);
  await expect(lineOf).toHaveText("4 room changes");
  await expect(lineOf).toHaveAttribute("aria-expanded", "false");
  await page.setViewportSize({ width: 390, height: 844 });
  await page.evaluate(() => { document.documentElement.style.fontSize = "200%"; });
  await lineOf.scrollIntoViewIfNeeded();
  expect(await lineOf.evaluate((button) => button.scrollWidth <= button.clientWidth)).toBe(true);
  await shot(page, "changes-large");
  await lineOf.click();
  await expect(lineOf).toBeInViewport();
  await expect(changed(page, first)).toBeVisible();
});

test("a line of changes stays where it is as it opens and closes, and so does what is read as older ones come", async ({ browser }) => {
  test.setTimeout(150_000);
  const run = runId();
  const vera = await register(`foldstill${run}`);
  const token = await apiToken(vera);
  const name = `Long pottery ${run}`;
  const room = await createPlainRoom(token, name);
  for (let n = 1; n <= 30; n++) await text(token, room, `early ${n}`);
  for (let n = 1; n <= 45; n++) await topic(token, room, `Topic ${n}`);
  for (let n = 1; n <= 45; n++) await text(token, room, `late ${n}`);
  for (let n = 1; n <= 12; n++) await topic(token, room, `Last topic ${n}`);
  const page = await openPage(browser, { width: 1000, height: 640 });
  await signIn(page, vera);
  await openRow(page, name);
  const line = foldLine(page).last();
  await expect(line).toHaveText("12 room changes");
  await expect(line).toBeInViewport();
  await expect(messages(page).getByText("late 45", { exact: true })).toBeInViewport();

  // At the end, opened: the changes in sight with their line, and the end followed on. Closed, all as it was.
  const stood = await standsAt(line);
  await line.click();
  await expect(line).toHaveAttribute("aria-expanded", "true");
  const said = messages(page).getByText("changed the topic");
  await expect(said).toHaveCount(12);
  await expect(said.last()).toBeInViewport({ ratio: 1 });
  await expect(line).toBeInViewport({ ratio: 1 });
  await topic(token, room, "Last topic 13");
  await expect(said).toHaveCount(13);
  await expect(said.last()).toBeInViewport({ ratio: 1 });
  await expect(line).toHaveText("13 room changes");
  await line.click();
  await expect(line).toHaveAttribute("aria-expanded", "false");
  expect(Math.abs((await standsAt(line)) - stood), "as it closed at the end").toBeLessThan(1.5);
  await expect(messages(page).getByText("late 45", { exact: true })).toBeInViewport();
  await text(token, room, "late 46");
  await expect(messages(page).getByText("late 46", { exact: true })).toBeInViewport();

  // Up to what is loaded, with the next load held: what is read there stays, as the long run above it comes in pages.
  let held: Route[] | undefined = [];
  await page.context().route(/\/rooms\/[^/]+\/messages\?/, async (route) => {
    if (held) held.push(route);
    else await route.continue();
  });
  const view = page.locator(".messages");
  await messages(page).getByText("late 46", { exact: true }).hover();
  await expect(async () => {
    await page.mouse.wheel(0, -1200);
    expect(await view.evaluate((el) => el.scrollTop)).toBeLessThan(5);
  }).toPass();
  const inSight = async () => {
    const box = (await view.boundingBox())!;
    for (let n = 1; n <= 45; n++) {
      const it = messages(page).getByText(`late ${n}`, { exact: true });
      const at = (await it.count()) ? await it.boundingBox() : null;
      if (at && at.y > box.y + 120 && at.y + at.height < box.y + box.height - 60) return it;
    }
    throw new Error("nothing in sight");
  };
  const read = await inSight();
  const before = await standsAt(read);
  const loads = held;
  held = undefined;
  for (const route of loads) await route.continue();
  await expect(messages(page).getByText("early 30", { exact: true })).toBeAttached({ timeout: 30_000 });
  await expect(foldLine(page).filter({ hasText: "45 room changes" })).toBeAttached();
  expect(Math.abs((await standsAt(read)) - before), "as older ones came above it").toBeLessThan(1.5);

  // And in the middle: the line of the long run where it is, opened and closed.
  const long = foldLine(page).filter({ hasText: "45 room changes" });
  await long.scrollIntoViewIfNeeded();
  const there = await standsAt(long);
  await long.click();
  await expect(long).toHaveAttribute("aria-expanded", "true");
  expect(Math.abs((await standsAt(long)) - there), "as it opened further up").toBeLessThan(1.5);
  await long.click();
  await expect(long).toHaveAttribute("aria-expanded", "false");
  expect(Math.abs((await standsAt(long)) - there), "as it closed further up").toBeLessThan(1.5);
});

const PICTURE = readFileSync(resolve("../tests/fixtures/picture.png"));

/** Puts `bytes` at the server, and gives their address there. */
async function upload(token: string, bytes: Buffer, mime: string): Promise<string> {
  const answer = await fetch(`${LAB}/_matrix/media/v3/upload`, {
    method: "POST", headers: { authorization: `Bearer ${token}`, "content-type": mime }, body: new Uint8Array(bytes),
  });
  expect(answer.ok).toBe(true);
  return ((await answer.json()) as { content_uri: string }).content_uri;
}

const viewer = (page: Page) => page.locator("dialog.viewer");
const action = (page: Page, name: string) => viewer(page).getByRole("button", { name, exact: true });
const chooser = (page: Page) => page.getByRole("dialog", { name: "Forward to" });
const rooms = (page: Page) => page.getByRole("navigation", { name: "Rooms" }).locator("button.room-row");
const pictures = async (token: string, room: string) =>
  (await rawEvents(token, room)).filter((event) => event.type === "m.room.message" && event.content.msgtype === "m.image").map((event) => event.content);

/** Each of these has a file of its own, none of them the one at `original`; and it is the picture. */
async function haveTheirOwn(token: string, contents: { url?: unknown }[], original: string) {
  const urls = contents.map((content) => String(content.url));
  expect(new Set([original, ...urls]).size).toBe(contents.length + 1);
  for (const url of urls) expect((await downloadMedia(token, url)).equals(PICTURE)).toBe(true);
}

test("the picture that is looked at is shown in the conversation and forwarded, from the conversation and from the room's files", async ({ browser }) => {
  test.setTimeout(120_000);
  const run = runId();
  const ann = await register(`look${run}`);
  const token = await apiToken(ann);
  const [kiln, shed] = [await createPlainRoom(token, `Kiln ${run}`), await createPlainRoom(token, `Shed ${run}`)];
  // Two messages with the same file: neither its address nor the first of the list says which is meant.
  const url = await upload(token, PICTURE, "image/png");
  const picture = (body: string) => sendRaw(token, kiln, { msgtype: "m.image", body, url, info: { mimetype: "image/png", w: 64, h: 48 } });
  const first = await picture("first.png");
  const second = await picture("second.png");
  const page = await openPage(browser);
  await signIn(page, ann);
  await openRow(page, `Kiln ${run}`);
  const next = () => action(page, "Next picture or video").click();
  const start = messages(page).getByRole("button", { name: "Show picture: first.png" });
  const marked = messages(page).locator("li.message.found");

  await start.click();
  await next();
  await expect(viewer(page)).toHaveAccessibleName("second.png");
  await expect(action(page, "Open in new tab")).toBeVisible();
  await shot(page, "viewer");
  await action(page, "Show in conversation").click();
  await expect(viewer(page)).toHaveCount(0);
  await expect(marked).toHaveAttribute("data-event-id", second);

  // Asked where to, and left at that: nothing goes.
  await start.click();
  await next();
  await action(page, "Forward").click();
  await expect(viewer(page)).toHaveCount(0);
  await expect(chooser(page).getByRole("checkbox", { name: `Kiln ${run}` })).toHaveCount(0);
  await chooser(page).getByRole("checkbox", { name: `Shed ${run}` }).check();
  await chooser(page).getByRole("button", { name: "Cancel" }).click();
  await expect(chooser(page)).toHaveCount(0);
  expect(await pictures(token, shed)).toEqual([]);

  // From the room's files, with much said since, so that the message is not at hand: once.
  for (let n = 1; n <= 70; n++) await text(token, kiln, `said since, ${n}`);
  await page.reload();
  await openRow(page, `Kiln ${run}`);
  await expect(messages(page).getByText("said since, 70", { exact: true })).toBeVisible();
  const files = await roomInfo(page, "Files");
  await files.getByRole("button", { name: /^first[.]png/ }).click();
  await next();
  await action(page, "Forward").click();
  await expect(chooser(page)).toBeVisible({ timeout: 20_000 });
  expect(await pictures(token, shed)).toEqual([]);
  await chooser(page).getByRole("checkbox", { name: `Shed ${run}` }).check();
  await chooser(page).getByRole("textbox", { name: "Add a message (optional)" }).fill("the second one");
  await shot(page, "viewer-forward");
  await chooser(page).getByRole("button", { name: "Forward to 1 conversation" }).click();
  await expect(page.locator(".toast")).toHaveText(`Forwarded to Shed ${run}.`);
  // The words written with it, before it.
  await expect.poll(async () => (await rawEvents(token, shed)).filter((e) => e.type === "m.room.message").map((e) => e.content.body)).toEqual(["second.png", "the second one"]);
  await expect.poll(() => pictures(token, shed)).toEqual([expect.objectContaining({
    msgtype: "m.image", body: "second.png", info: expect.objectContaining({ mimetype: "image/png", w: 64, h: 48 }),
    "com.famedly.app.forwarded": expect.objectContaining({ room_id: kiln, event_id: second }),
  })]);
  await expect(chooser(page)).toHaveCount(0);
  // The reader is where they were: among the files, the conversation at its latest message.
  await expect(files.getByRole("button", { name: /^first[.]png/ })).toBeVisible();
  await expect(messages(page).getByText("said since, 70", { exact: true })).toBeInViewport();
  await expect(marked).toHaveCount(0);

  // Its words corrected since the files were listed: it is the same picture, and goes as it is now.
  const now = { msgtype: "m.image", body: "a glaze, corrected", filename: "second.png", url, info: { mimetype: "image/png", w: 64, h: 48 } };
  await sendRaw(token, kiln, { ...now, body: "* a glaze, corrected", "m.new_content": now, "m.relates_to": { rel_type: "m.replace", event_id: second } });
  await files.getByRole("button", { name: /^first[.]png/ }).click();
  await next();
  await action(page, "Forward").click();
  await chooser(page).getByRole("checkbox", { name: `Shed ${run}` }).check();
  await chooser(page).getByRole("button", { name: "Forward to 1 conversation" }).click();
  await expect.poll(() => pictures(token, shed)).toEqual([
    expect.objectContaining({ body: "a glaze, corrected", filename: "second.png" }), // (the newest first)
    expect.objectContaining({ body: "second.png" }),
  ]);
  await haveTheirOwn(token, await pictures(token, shed), url);

  // Deleted while it is asked where to: it is not forwarded any more.
  // (The files are still open beside the conversation.)
  await files.getByRole("button", { name: /^first[.]png/ }).click();
  await action(page, "Forward").click();
  await chooser(page).getByRole("checkbox", { name: `Shed ${run}` }).check();
  await redact(token, kiln, first);
  await expect(chooser(page)).toHaveCount(0);
  expect(await pictures(token, shed)).toHaveLength(2);
});

test("what is looked at is forwarded from a room beyond the first page of rooms, until one is no longer in it", async ({ browser }) => {
  const run = runId();
  const [ann, ben] = [await register(`far${run}`), await register(`farther${run}`)];
  const [token, other] = [await apiToken(ann), await apiToken(ben)];
  const [kiln, shed] = [await createPlainRoom(token, `Kiln ${run}`, [ben]), await createPlainRoom(token, `Shed ${run}`, [ben])];
  for (const room of [kiln, shed]) await joinRoom(other, room);
  const url = await upload(token, PICTURE, "image/png");
  const event = await sendRaw(token, kiln, { msgtype: "m.image", body: "older.png", url, info: { mimetype: "image/png", w: 64, h: 48 } });
  const page = await openPage(browser);
  await signIn(page, ben);
  await expect(rooms(page).filter({ hasText: `Kiln ${run}` })).toBeVisible();
  // The lists of rooms are cut to a page without Kiln; asked for by its ID, it comes as ever.
  await page.addInitScript(({ kiln, shed }) => {
    const Original = window.Worker;
    window.Worker = class extends Original {
      constructor(url: string | URL, options?: WorkerOptions) {
        super(url, options);
        this.addEventListener("message", ({ data }) => {
          const list = data?.value as { rooms: { id: string }[]; has_more: boolean } | undefined;
          if (!list || typeof list.has_more !== "boolean" || !Array.isArray(list.rooms)) return;
          if (!list.rooms.some((r) => r.id === shed) || !list.rooms.some((r) => r.id === kiln)) return;
          list.rooms = list.rooms.filter((r) => r.id !== kiln);
          list.has_more = true;
        });
      }
    };
  }, { kiln, shed });
  await page.goto(`/?room=${encodeURIComponent(kiln)}`);
  await expect(rooms(page).filter({ hasText: `Shed ${run}` })).toBeVisible();
  await expect(rooms(page).filter({ hasText: `Kiln ${run}` })).toHaveCount(0);
  const picture = messages(page).getByRole("button", { name: "Show picture: older.png" });
  await picture.click();
  await action(page, "Show in conversation").click();
  await expect(messages(page).locator("li.message.found")).toHaveAttribute("data-event-id", event);
  await picture.click();
  await action(page, "Forward").click();
  await chooser(page).getByRole("checkbox", { name: `Shed ${run}` }).check();
  // Left on another device meanwhile: nothing goes from there any more.
  const left = await fetch(`${LAB}/_matrix/client/v3/rooms/${encodeURIComponent(kiln)}/leave`, {
    method: "POST", headers: { authorization: `Bearer ${other}`, "content-type": "application/json" }, body: "{}",
  });
  expect(left.ok).toBe(true);
  await expect(chooser(page)).toHaveCount(0);
  expect(await pictures(token, shed)).toEqual([]);
});

test("only what is what it says opens in a tab of its own, and the viewer's tools fit a narrow window", async ({ browser }) => {
  const run = runId();
  const ann = await register(`tab${run}`);
  const token = await apiToken(ann);
  const name = `Pictures ${run}`;
  const room = await createPlainRoom(token, name);
  const picture = async (body: string, bytes: Buffer, mimetype: string) =>
    sendRaw(token, room, { msgtype: "m.image", body, url: await upload(token, bytes, mimetype), info: { mimetype, w: 64, h: 48 } });
  await picture("vector.svg", Buffer.from('<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8"><rect width="8" height="8"/></svg>'), "image/svg+xml");
  await picture("spoof.png", Buffer.from("<html><body>not a picture</body></html>"), "image/png");
  await picture("safe.png", PICTURE, "image/png");
  const page = await openPage(browser);
  await signIn(page, ann);
  await openRow(page, name);
  await messages(page).getByRole("button", { name: "Show picture: safe.png" }).click();
  await expect(action(page, "Open in new tab")).toBeVisible();
  // No other conversation to forward to.
  await expect(action(page, "Show in conversation")).toBeVisible();
  await expect(action(page, "Forward")).toHaveCount(0);
  const shown = await viewer(page).locator(".viewer-stage img").getAttribute("src");
  const [tab] = await Promise.all([page.context().waitForEvent("page"), action(page, "Open in new tab").click()]);
  await expect(tab).toHaveURL(shown!);
  expect(await tab.evaluate(() => window.opener === null)).toBe(true);
  await tab.close();

  await createPlainRoom(token, `Shed ${run}`);
  await expect(action(page, "Forward")).toBeVisible();
  await page.setViewportSize({ width: 360, height: 700 });
  for (const button of await viewer(page).getByRole("toolbar").getByRole("button").all()) await expect(button).toBeInViewport({ ratio: 1 });
  await expect(viewer(page).locator(".viewer-stage img")).toBeInViewport({ ratio: 1 });
  await shot(page, "viewer-narrow");
  for (const other of ["spoof.png", "vector.svg"]) {
    await action(page, "Previous picture or video").click();
    await expect(viewer(page)).toHaveAccessibleName(other);
    await expect(action(page, "Download")).toBeVisible();
    await page.waitForTimeout(700);
    await expect(action(page, "Open in new tab")).toHaveCount(0);
  }
});

test("a room's files stand under the month they were sent in, and its pictures and videos in a grid", async ({ browser }) => {
  const run = runId();
  const ann = await register(`month${run}`);
  const token = await apiToken(ann);
  const name = `Winter firings ${run}`;
  const room = await createPlainRoom(token, name);
  const [picture, film] = [await upload(token, PICTURE, "image/png"), await upload(token, readFileSync(resolve("../tests/fixtures/clip.webm")), "video/webm")];
  const image = (body: string) => sendRaw(token, room, { msgtype: "m.image", body, url: picture, info: { mimetype: "image/png", w: 64, h: 48 } });
  await image("first.png");
  // (Reached the server late: January stays one month around it.)
  const lastYear = await image("december.png");
  await sendRaw(token, room, {
    msgtype: "m.video", body: "clip.webm", url: film, info: { mimetype: "video/webm", w: 160, h: 120, duration: 1000, thumbnail_url: picture },
  });
  await image("last.png");
  // A first page of files without a picture or video among them.
  for (let n = 1; n <= 24; n++) {
    await sendRaw(token, room, { msgtype: "m.file", body: `notes-${n}.pdf`, url: `mxc://example.org/notes${n}`, info: { mimetype: "application/pdf" } });
  }
  const page = await openPage(browser, undefined, { timezoneId: "Europe/Amsterdam", locale: "en-GB" });
  await signIn(page, ann);
  await openRow(page, name);
  await expect(messages(page).getByText("notes-24.pdf")).toBeVisible();
  // Shorter pages from the server, and everything sent around the turn of the year where the
  // device is: by UTC it would all be December.
  await page.context().route((url) => decodeURIComponent(url.pathname).endsWith(`/rooms/${room}/messages`), async (route) => {
    if (route.request().method() !== "GET") return route.continue();
    const url = new URL(route.request().url());
    url.searchParams.set("limit", "24");
    const response = await route.fetch({ url: url.href });
    const json = await response.json() as { chunk: { event_id: string; origin_server_ts: number }[] };
    for (const event of json.chunk) event.origin_server_ts = Date.parse(event.event_id === lastYear ? "2023-12-31T22:59Z" : "2023-12-31T23:01Z");
    await route.fulfill({ response, json });
  });
  const files = await roomInfo(page, "Files");
  const all = files.getByRole("tab", { name: "All" });
  const media = files.getByRole("tab", { name: "Pictures and videos" });
  const rows = files.getByRole("list", { name: "Files" });
  await expect(all).toHaveAttribute("aria-selected", "true");
  await expect(filesIn(rows)).toHaveCount(24);
  await expect(rows.getByRole("heading")).toHaveText(["January 2024"]);
  await all.press("ArrowRight");
  await expect(media).toBeFocused();
  await expect(media).toHaveAttribute("aria-selected", "true");
  await expect(files.getByText("No pictures or videos among the latest messages.")).toBeVisible();
  await files.getByRole("button", { name: "Look further back" }).click();
  const tiles = files.getByRole("list", { name: "Pictures and videos" });
  await expect(tiles.getByRole("heading")).toHaveText(["January 2024", "December 2023"]);
  await expect(filesIn(tiles)).toHaveCount(4);
  await expect(tiles.locator("img")).toHaveCount(4);
  const squares = tiles.getByRole("button");
  await expect(squares.first()).toHaveAccessibleName(/^Show picture: last[.]png/);
  const first = (await squares.first().boundingBox())!;
  expect(Math.abs(first.width - first.height)).toBeLessThan(1);
  expect((await squares.nth(1).boundingBox())!.y).toBe(first.y);
  await shot(page, "files-grid");
  await squares.nth(1).click();
  await expect(viewer(page)).toHaveAccessibleName("clip.webm");
  // The viewer goes on as the messages were sent, past the one that came late.
  await action(page, "Previous picture or video").click();
  await expect(viewer(page)).toHaveAccessibleName("december.png");
  await page.keyboard.press("Escape");
  await expect(viewer(page)).toHaveCount(0);
  await media.press("Home");
  await expect(all).toBeFocused();
  await expect(filesIn(rows)).toHaveCount(28);
  await expect(rows.getByRole("heading")).toHaveText(["January 2024", "December 2023"]);
  await expect(filesIn(rows).first()).toContainText("notes-24.pdf");
  await shot(page, "files-months");
});

// A file that is forwarded goes into each conversation as a file of its own, encrypted where that
// conversation is, with its small version and its words; it is on its way for as long as it takes
// to fetch it, and one that cannot be fetched goes nowhere.
test("a forwarded file is a file of its own in each conversation", async ({ browser }) => {
  const run = runId();
  const [ann, ben] = [await register(`owned${run}`), await register(`owner${run}`)];
  const [token, other] = [await apiToken(ann), await apiToken(ben)];
  const kiln = await createPlainRoom(token, `Kiln ${run}`);
  const shed = await createPlainRoom(token, `Shed ${run}`);
  const vault = await createEncryptedRoom(token, `Vault ${run}`, [ben]);
  await joinRoom(other, vault);
  const url = await upload(token, PICTURE, "image/png");
  const info = {
    mimetype: "image/png", w: 64, h: 48, size: PICTURE.length, "xyz.amorgan.blurhash": "LEHV6nWB2yk8pyo0adR*.7kCMdnj",
    thumbnail_info: { mimetype: "image/png", w: 32, h: 24, size: PICTURE.length },
  };
  const words = { filename: "glaze.png", body: "the *blue* one", format: "org.matrix.custom.html", formatted_body: "the <em>blue</em> one" };
  await sendRaw(token, kiln, { msgtype: "m.image", ...words, url, info: { ...info, thumbnail_url: url } });
  const [page, theirs] = [await openPage(browser), await openPage(browser)];
  await signIn(theirs, ben);
  await openRow(theirs, `Vault ${run}`);
  await signIn(page, ann);
  await openRow(page, `Kiln ${run}`);
  const send = async (...to: string[]) => {
    for (const room of to) await chooser(page).getByRole("checkbox", { name: `${room} ${run}` }).check();
    await chooser(page).getByRole("button", { name: /^Forward to/ }).click();
  };
  await messages(page).getByRole("button", { name: "Show picture: the blue one" }).click();
  await action(page, "Forward").click();
  await send("Shed", "Vault");
  const summary = page.getByRole("dialog", { name: "Sent to 2 conversations" });
  await expect(summary).toBeVisible();
  await shot(page, "forwarded-files");
  await summary.getByRole("button", { name: "Done" }).click();
  const [plain] = await pictures(token, shed);
  const { thumbnail_url: small, ...said } = plain!.info as typeof info & { thumbnail_url: string };
  expect(said).toEqual(info);
  expect(plain).toEqual(expect.objectContaining(words));
  await haveTheirOwn(token, [plain!, { url: small }], url);
  const shown = messages(theirs).getByRole("button", { name: "Show picture: the blue one" }).locator("img");
  await expect(shown).toBeVisible();
  await expect.poll(() => shown.evaluate((img: HTMLImageElement) => img.naturalWidth)).toBeGreaterThan(0);

  // One that takes long to be fetched is said to be on its way, and then to be there.
  const [slow, gone] = [await upload(token, PICTURE, "image/png"), await upload(token, PICTURE, "image/png")];
  let answer = () => {};
  const held = new Promise<void>((go) => (answer = go));
  const mediaId = (mxc: string) => mxc.split("/").at(-1)!;
  await page.context().route((at) => at.pathname.includes(mediaId(slow)), async (route) => {
    await held;
    await route.continue();
  });
  await page.context().route((at) => at.pathname.includes(mediaId(gone)), (route) =>
    route.fulfill({ status: 404, json: { errcode: "M_NOT_FOUND", error: "Not found" } }));
  // (Not seen here before, so from its message: there is nothing to look at.)
  const forward = async (url: string, body: string) => {
    const event = await sendRaw(token, kiln, { msgtype: "m.file", body, url, info: { mimetype: "image/png", size: PICTURE.length } });
    const message = messages(page).locator(`li[data-event-id="${event}"]`);
    await message.getByText(body).hover();
    await message.getByRole("button", { name: "More", exact: true }).click();
    await page.getByRole("menu", { name: "Message actions" }).getByRole("menuitem", { name: "Forward", exact: true }).click();
    await send("Shed");
  };
  await forward(slow, "slow.png");
  await expect(page.locator(".toast")).toHaveText(`Forwarding to Shed ${run}…`);
  await shot(page, "forwarding");
  const files = async () => (await rawEvents(token, shed)).filter((event) => event.content.msgtype === "m.file").map((event) => event.content);
  expect(await files()).toEqual([]);
  // (It is nowhere but in this page yet: closing that would ask first.)
  const asksFirst = () => page.evaluate(() => !window.dispatchEvent(new Event("beforeunload", { cancelable: true })));
  expect(await asksFirst()).toBe(true);
  answer();
  await expect(page.locator(".toast")).toHaveText(`Forwarded to Shed ${run}.`);
  expect(await files()).toEqual([expect.objectContaining({ body: "slow.png", info: { mimetype: "image/png", size: PICTURE.length } })]);
  await haveTheirOwn(token, await files(), slow);
  expect(await asksFirst()).toBe(false);

  await forward(gone, "gone.png");
  const failed = page.getByRole("dialog", { name: "Not sent" });
  await expect(failed).toContainText("Not sent: the file could not be fetched.");
  await shot(page, "forward-failed");
  expect(await files()).toHaveLength(1);
});

// Several files sent as one message (MSC4274) are among the room's files each by itself, in their
// order; what is looked at is that one, and so is what is forwarded, from the files and from the
// conversation. (In a room that is not encrypted the server does not count such a message among
// those with a file: tests/lab.rs of the core has the encrypted one too.)
test("files sent as one message are among the room's files each by itself, and are found by their kinds", async ({ browser }) => {
  const run = runId();
  const ann = await register(`together${run}`);
  const token = await apiToken(ann);
  const [kiln, shed] = [await createPlainRoom(token, `Harbour ${run}`), await createPlainRoom(token, `Shed ${run}`)];
  // (One file three times: neither its address nor its message says which is meant.)
  const url = await upload(token, PICTURE, "image/png");
  const info = { mimetype: "image/png", w: 64, h: 48 };
  await sendRaw(token, kiln, { msgtype: "m.image", body: "before.png", url, info });
  const content = (words: string) => ({
    msgtype: "dm.filament.gallery", body: words,
    itemtypes: [
      { itemtype: "m.image", body: "morning.png", url, info },
      { itemtype: "m.image", body: "gone.png" },
      { itemtype: "m.image", body: "the *ferry*", filename: "evening.png", format: "org.matrix.custom.html", formatted_body: "the <em>ferry</em>", url, info },
      { itemtype: "m.file", body: "tides.pdf", url, info: { mimetype: "application/pdf", size: 25_000 } },
    ],
  });
  const together = await sendRaw(token, kiln, content("the habour"));
  await sendRaw(token, kiln, {
    ...content("* the harbour, twice"), "m.new_content": content("the harbour, twice"), "m.relates_to": { rel_type: "m.replace", event_id: together },
  });
  await sendRaw(token, kiln, { msgtype: "m.image", body: "after.png", url, info });
  const page = await openPage(browser);
  await signIn(page, ann);
  await openRow(page, `Harbour ${run}`);
  await expect(messages(page).getByText("the harbour, twice")).toBeVisible();

  const files = await roomInfo(page, "Files");
  const rows = filesIn(files.getByRole("list", { name: "Files" }));
  await expect(rows).toHaveCount(5);
  await expect(rows.locator(".list-row-headline")).toHaveText(["after.png", "morning.png", "evening.png", "tides.pdf", "before.png"]);
  await expect(rows.nth(3)).toContainText("File, 25 kB");
  await shot(page, "files-together");
  await files.getByRole("tab", { name: "Pictures and videos" }).click();
  const tiles = files.getByRole("list", { name: "Pictures and videos" }).getByRole("button");
  await expect(tiles).toHaveCount(4);
  await expect(tiles.nth(2)).toHaveAccessibleName(/^Show picture: evening[.]png/);

  // Looked at, the messages go by as they were sent, and those of one in their order; with what was
  // said under each, or else of them all.
  await tiles.nth(3).click();
  for (const [name, said] of [["before.png", undefined], ["morning.png", "the harbour, twice"], ["the ferry", "the ferry"], ["after.png", undefined]] as const) {
    if (name !== "before.png") await action(page, "Next picture or video").click();
    await expect(viewer(page)).toHaveAccessibleName(name);
    if (said) await expect(viewer(page).locator(".viewer-caption")).toHaveText(said);
    else await expect(viewer(page).locator(".viewer-caption")).toHaveCount(0);
  }
  await expect(action(page, "Next picture or video")).toBeDisabled();
  await action(page, "Previous picture or video").click();
  await expect(viewer(page)).toHaveAccessibleName("the ferry");
  await action(page, "Forward").click();
  const send = async () => {
    await chooser(page).getByRole("checkbox", { name: `Shed ${run}` }).check();
    await chooser(page).getByRole("button", { name: "Forward to 1 conversation" }).click();
  };
  await send();
  const origin = { "com.famedly.app.forwarded": expect.objectContaining({ room_id: kiln, event_id: together }) };
  const evening = expect.objectContaining({ msgtype: "m.image", body: "the *ferry*", filename: "evening.png", formatted_body: "the <em>ferry</em>", ...origin });
  await expect.poll(() => pictures(token, shed)).toEqual([evening]);

  // From the files to their message; and from the conversation one of them is forwarded as well.
  await files.getByRole("tab", { name: "All" }).click();
  await rows.nth(3).getByRole("button", { name: "Show in conversation" }).click();
  await expect(messages(page).locator("li.message.found")).toHaveAttribute("data-event-id", together);
  await messages(page).getByRole("button", { name: "Show picture: morning.png" }).click();
  await action(page, "Forward").click();
  await send();
  await expect.poll(() => pictures(token, shed)).toEqual([expect.objectContaining({ msgtype: "m.image", body: "morning.png", ...origin }), evening]);
  await haveTheirOwn(token, await pictures(token, shed), url);

  // By its kind, where the server that searches takes that (asaroton).
  await page.locator(".room > header").getByRole("button", { name: "Search", exact: true }).click();
  const search = page.getByRole("complementary", { name: "Search" });
  const filters = search.getByRole("group", { name: "Filters" });
  const kind = async (from: string, to: string) => {
    await filters.getByRole("button", { name: from }).click();
    await page.getByRole("menu", { name: "Kind" }).getByRole("menuitemradio", { name: to }).click();
  };
  const versions = await (await fetch(`${LAB}/_matrix/client/versions`)).json() as { unstable_features?: Record<string, boolean> };
  test.info().annotations.push({ type: "search by kind", description: String(!!versions.unstable_features?.["net.oele.search_filters"]) });
  if (!versions.unstable_features?.["net.oele.search_filters"]) return;
  const hits = search.getByRole("list", { name: "Results" }).getByRole("listitem");
  await kind("Any kind", "Files");
  await expect(hits).toHaveCount(1);
  await expect(hits).toContainText("the harbour, twice");
  await kind("Files", "Pictures and videos");
  await expect(hits).toHaveCount(3);
});
