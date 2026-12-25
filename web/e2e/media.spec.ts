import { type Browser, expect, type Locator, type Page, test } from "@playwright/test";
import {
  apiToken, createPlainRoom, joinRoom, LAB, redact, register, runId, sendRaw, sendState, setAccountData, type User,
} from "./lab";

// What a conversation keeps and shows of itself: the messages pinned over it (PinnedBar.tsx).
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

async function openPage(browser: Browser, size?: { width: number; height: number }): Promise<Page> {
  const context = await browser.newContext({ reducedMotion: "reduce", ...(size && { viewport: size }) });
  const page = await context.newPage();
  page.on("pageerror", (e) => errors.push(e.message));
  page.on("console", (message) => {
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
  await expect(preview(page)).toHaveAccessibleName(/^Pinned message 2 of 2 .*The winner is/);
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
