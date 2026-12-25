// The web app's store and website screenshots (scripts/store-shots/README.md): Maya's account in
// the demo world of crates/smaltino-core/examples/store_shots.rs, on a desktop's window and a
// device's, each in light and dark. Runs only from scripts/store-shots/web.sh, which makes the
// world and says where it is (STORE_SHOTS, its JSON) and where the pictures go (STORE_SHOTS_OUT).
//
// The order matters: both windows sign in and are verified with the recovery key before
// anything is said (the world is said only to verified devices, so that no message carries the
// shield of a key from the backup), and the device's room list is pictured before either
// window opens a room (which marks it read).
import { mkdirSync, readFileSync } from "node:fs";
import { type Browser, expect, type Page, test } from "@playwright/test";

const WORLD = process.env.STORE_SHOTS;
const OUT = process.env.STORE_SHOTS_OUT;
// The time zone in which the world was said at about twenty to ten in the morning.
const ZONE = process.env.STORE_SHOTS_TZ;

test.skip(!WORLD || !OUT, "made by scripts/store-shots/web.sh");

interface World {
  lab: string;
  username: string;
  password: string;
  recovery_key: string;
  said: boolean;
}

const world = (): World => JSON.parse(readFileSync(WORLD!, "utf8")) as World;

type Look = "light" | "dark";

/** A window of `width` by `height`, as a desktop's or a device's, in English. */
async function window(browser: Browser, width: number, height: number, scale: number, device: boolean): Promise<Page> {
  const context = await browser.newContext({
    viewport: { width, height },
    deviceScaleFactor: scale,
    isMobile: device,
    hasTouch: device,
    reducedMotion: "reduce",
    colorScheme: "light",
    timezoneId: ZONE,
  });
  return context.newPage();
}

/** The screen in light and dark, as `NAME-light.png` and `NAME-dark.png` in `folder`. */
async function both(page: Page, folder: string, name: string, again: () => Promise<void> = async () => {}) {
  mkdirSync(`${OUT}/${folder}`, { recursive: true });
  for (const look of ["light", "dark"] as Look[]) {
    await page.emulateMedia({ colorScheme: look });
    await again();
    // (The colours come over in a moment, and pictures load as they will.)
    await page.waitForTimeout(700);
    await settled(page);
    // (No focus shown, nor what comes with it: a message's buttons.)
    await page.evaluate(() => (document.activeElement as HTMLElement | null)?.blur());
    await page.screenshot({ path: `${OUT}/${folder}/${name}-${look}.png` });
  }
  await page.emulateMedia({ colorScheme: "light" });
}

/** Every picture on the page loaded, and nothing still moving in. */
async function settled(page: Page) {
  await page.waitForFunction(() => [...document.images].every((img) => img.complete), undefined, { timeout: 30_000 });
  await page.evaluate(() => document.fonts.ready);
}

function rooms(page: Page) {
  return page.getByRole("navigation", { name: "Rooms" });
}

function row(page: Page, name: string) {
  return rooms(page).locator("button.room-row").filter({ hasText: name });
}

/** Opens a room by its row, and waits for its newest message. */
async function open(page: Page, name: string, newest: string | RegExp) {
  await row(page, name).first().click();
  await expect(page.locator(".room-main").getByRole("list", { name: "Messages" }).getByText(newest).first()).toBeVisible({ timeout: 60_000 });
}

/** Signs in through the form and lets the device in with the recovery key. */
async function signInVerified(page: Page, w: World) {
  await page.getByLabel("Server").fill(w.lab);
  await page.getByLabel("Username").fill(w.username);
  await page.getByLabel("Password").fill(w.password);
  await page.getByRole("button", { name: "Sign in" }).click();
  await expect(page.getByRole("heading", { name: "Verify this device" })).toBeVisible({ timeout: 60_000 });
  await expect(rooms(page)).toHaveCount(0);
  await page.getByLabel("Recovery key").fill(w.recovery_key);
  await page.getByRole("button", { name: "Verify this device" }).click();
  await expect(page.getByRole("main").getByRole("status")).toContainText("This device is verified", { timeout: 60_000 });
  await page.getByRole("button", { name: "Continue" }).click();
  await expect(rooms(page)).toBeVisible({ timeout: 60_000 });
  // (Not over a row, which would be lit.)
  await page.mouse.move(0, 0);
}

/** The account's security, this device verified, over what is on the screen. */
async function security(page: Page, folder: string) {
  await page.getByTitle("Account", { exact: true }).click();
  const account = page.getByRole("dialog", { name: "Account" });
  await account.getByRole("tab", { name: "Security" }).click();
  await expect(account.getByRole("status")).toContainText("This device is verified", { timeout: 60_000 });
  await page.mouse.move(0, 0);
  await both(page, folder, "05-security");
  await account.getByRole("button", { name: "Close" }).click();
  await page.mouse.move(0, 0);
}

test("store screenshots", async ({ browser }) => {
  test.setTimeout(30 * 60_000);
  const desktop = await window(browser, 1440, 900, 2, false);
  const device = await window(browser, 390, 844, 3, true);
  const windows = [
    [desktop, "web/desktop"],
    [device, "web/mobile"],
  ] as const;

  // The sign-in form, as it first comes.
  for (const [page, folder] of windows) {
    await page.goto("/");
    await page.getByLabel("Server").waitFor({ timeout: 30_000 });
    await both(page, folder, "04-sign-in");
  }
  for (const [page] of windows) await signInVerified(page, world());

  // Everything is said now (the world's maker waited for these two devices); then it has come.
  await expect.poll(() => world().said, { timeout: 15 * 60_000, intervals: [2_000] }).toBe(true);
  for (const [page] of windows) {
    await expect(row(page, "Weekend in Lisbon").first()).toContainText(/Voice message|Noor/, { timeout: 120_000 });
    await expect(rooms(page).locator("button.room-row").first()).toContainText("Weekend in Lisbon", { timeout: 60_000 });
  }
  // (Receipts, read marks and pictures settle.)
  await device.waitForTimeout(4_000);

  // The device's list of rooms, with what is unread; the account's security over it.
  await both(device, "web/mobile", "01-room-list");
  await security(device, "web/mobile");

  // The group in Lisbon: on the desktop beside the list, on the device by itself.
  await open(desktop, "Weekend in Lisbon", "Our street, by the way");
  await desktop.mouse.move(0, 0);
  await both(desktop, "web/desktop", "01-conversation");
  await security(desktop, "web/desktop");
  await open(device, "Weekend in Lisbon", "Our street, by the way");
  await both(device, "web/mobile", "02-conversation");

  // The poll, on the desktop: the conversation scrolled up to it.
  await desktop
    .locator(".room-main")
    .getByText("Dinner on Saturday?")
    .first()
    .evaluate((poll) => poll.closest("li")?.scrollIntoView({ block: "center" }));
  await both(desktop, "web/desktop", "02-poll");

  // The book club's thread, opened from under its message.
  for (const [page, folder, name] of [
    [desktop, "web/desktop", "03-thread"],
    [device, "web/mobile", "03-thread"],
  ] as const) {
    if (page === device) await page.getByRole("button", { name: "Back to rooms" }).click();
    await open(page, "Book club", "Perfect, see you all there!");
    const replies = page.locator(".room-main").getByRole("list", { name: "Messages" }).getByRole("button", { name: /4 replies/ });
    await replies.scrollIntoViewIfNeeded();
    await replies.click();
    const thread = page.getByRole("complementary", { name: "Thread" });
    await expect(thread.getByRole("list", { name: "Messages" }).getByText("No spoilers please")).toBeVisible({ timeout: 60_000 });
    await page.mouse.move(0, 0);
    await both(page, folder, name);
    await thread.getByRole("button", { name: "Close" }).click();
  }
});
