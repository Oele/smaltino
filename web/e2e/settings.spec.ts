// The settings: a list of subjects, each a page of its own (SettingsList.tsx, Security.tsx), with
// every setting on one of them, the browser's Back and an address for each. And settings that
// Element X has and Smaltino gained with them: an eye on every secret field, the typing
// notifications kept to oneself, the people one ignores (each to be let go again), and under
// About the privacy policy and the open-source licences. As on Android (SettingsExtrasTest)
// and iOS (SettingsExtrasTests).
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { type Browser, expect, type Page, test } from "@playwright/test";
import { SETTINGS_PAGES, type SettingsPage } from "../src/settingsPlace";
import { accountData, apiToken, createPlainRoom, joinRoom, LAB, openSettings, register, runId, setAccountData, settingsDialog, settingsPage, SUBJECTS, type User } from "./lab";

// An error nobody caught, or the "Something went wrong" screen, fails the test that caused it.
const opened: Page[] = [];
const pageErrors: string[] = [];

async function openPage(browser: Browser): Promise<Page> {
  const context = await browser.newContext({ reducedMotion: "reduce" });
  const page = await context.newPage();
  page.on("pageerror", (error) => pageErrors.push(error.message));
  page.on("console", (message) => {
    if (message.text().includes("Content Security Policy")) pageErrors.push(message.text());
  });
  opened.push(page);
  return page;
}

test.afterEach(async ({}, testInfo) => {
  const pages = opened.splice(0);
  for (const page of pages) {
    if (!page.isClosed()) await expect(page.getByRole("heading", { name: "Something went wrong" })).toHaveCount(0);
  }
  expect(pageErrors.splice(0)).toEqual([]);
  if (testInfo.status === testInfo.expectedStatus) for (const page of pages) if (!page.isClosed()) await page.context().close();
});

async function openSignInForm(page: Page) {
  await page.goto("/");
  await page.getByLabel("Server").waitFor({ timeout: 15_000 }).catch(() => page.reload());
}

async function submitSignIn(page: Page, user: User) {
  await openSignInForm(page);
  await page.getByLabel("Server").fill(LAB);
  await page.getByLabel("Username").fill(user.name);
  await page.getByLabel("Password").fill(user.password);
  await page.getByRole("button", { name: "Sign in" }).click();
}

async function signIn(page: Page, user: User) {
  await submitSignIn(page, user);
  await expect(page.getByRole("navigation", { name: "Rooms" })).toBeVisible();
}

function composer(page: Page) {
  return page.getByRole("textbox", { name: "Message" });
}

/**
 * Waits until the conversation on the screen is open. Its box is there before that, and what is
 * sent from it waits: a test that goes on to anything else needs this.
 */
async function conversationOpen(page: Page, box = "Message") {
  const composing = page.locator(".composer", { has: page.getByRole("textbox", { name: box }) });
  await expect(composing.locator('button[aria-haspopup="dialog"]').first()).toBeEnabled();
}

test("a secret is hidden until its eye shows it: the password, and the recovery key over three lines", async ({ browser }) => {
  test.setTimeout(150_000);
  const alice = await register(`eyealice${run()}`);
  const a = await openPage(browser);
  await openSignInForm(a);
  await a.getByLabel("Server").fill(LAB);
  await a.getByLabel("Username").fill(alice.name);
  const password = a.getByLabel("Password");
  await password.fill(alice.password);
  // Hidden at first; the eye says what it does, and once pressed, what it does now.
  await expect(password).toHaveAttribute("type", "password");
  await a.getByRole("button", { name: "Show password" }).click();
  await expect(password).not.toHaveAttribute("type", "password");
  await expect(password).toHaveValue(alice.password);
  // (The field keeps the keyboard while its eye is pressed.)
  await expect(password).toBeFocused();
  await a.getByRole("button", { name: "Hide password" }).click();
  await expect(password).toHaveAttribute("type", "password");
  await expect(a.getByRole("button", { name: "Show password" })).toBeVisible();
  await a.getByRole("button", { name: "Sign in" }).click();
  await expect(a.getByRole("navigation", { name: "Rooms" })).toBeVisible();

  await a.getByRole("button", { name: "Set up recovery" }).click();
  await a.getByRole("button", { name: "Create recovery key" }).click();
  const key = (await a.getByLabel("Recovery key").innerText()).trim();
  expect(key).toMatch(/^\w{4}( \w{4}){11}$/);
  await a.getByRole("button", { name: "I have saved it" }).click();
  await expect(a.getByRole("button", { name: "Set up recovery" })).toHaveCount(0);

  // A second device asks for it: hidden as a password is, shown over three lines.
  const a2 = await openPage(browser);
  await submitSignIn(a2, alice);
  await expect(a2.getByRole("heading", { name: "Verify this device" })).toBeVisible();
  await expect(a2.getByRole("navigation", { name: "Rooms" })).toHaveCount(0);
  const field = a2.getByLabel("Recovery key");
  await expect(field).toHaveAttribute("type", "password");
  await field.fill(key);
  await a2.getByRole("button", { name: "Show recovery key" }).click();
  await expect(field).toHaveJSProperty("tagName", "TEXTAREA");
  await expect(field).toHaveValue(key);
  await a2.getByRole("button", { name: "Hide recovery key" }).click();
  await expect(field).toHaveAttribute("type", "password");
  await expect(field).toHaveValue(key);
  await a2.getByRole("button", { name: "Verify this device" }).click();
  await expect(a2.getByRole("main").getByRole("status")).toContainText("This device is verified");
  await a2.getByRole("button", { name: "Continue" }).click();
  await expect(a2.getByRole("navigation", { name: "Rooms" })).toBeVisible();
  await expect((await openSettings(a2, "security")).getByRole("status")).toContainText("This device is verified");
});

test("typing kept to oneself: the other sees nothing, and the choice outlasts a reload", async ({ browser }) => {
  test.setTimeout(150_000);
  const id = run();
  const ann = await register(`typann${id}`);
  const ben = await register(`typben${id}`);
  const room = await createPlainRoom(await apiToken(ann), "Quiet keys", [ben]);
  await joinRoom(await apiToken(ben), room);
  const a = await openPage(browser);
  const b = await openPage(browser);
  await signIn(a, ann);
  await signIn(b, ben);
  for (const page of [a, b]) await page.getByRole("navigation", { name: "Rooms" }).locator("button.room-row").filter({ hasText: "Quiet keys" }).click();
  await conversationOpen(a);
  await conversationOpen(b);

  // On at first, as everywhere: Ben sees Ann typing.
  await composer(a).pressSequentially("hel");
  await expect(b.getByText(`${ann.name} is typing…`)).toBeVisible();
  await composer(a).fill("");
  await expect(b.getByText(`${ann.name} is typing…`)).toHaveCount(0);

  // Off: what she types reaches nobody.
  let settings = await openSettings(a, "privacy");
  const typing = settings.getByRole("switch", { name: "Send typing notifications" });
  await expect(typing).toBeChecked();
  await expect(settings.getByText("On: others in a room see when you are typing.")).toBeVisible();
  await typing.click();
  await expect(typing).not.toBeChecked();
  await expect(settings.getByText("Off: others do not see when you are typing. You still see when they are.")).toBeVisible();
  // Kept with the account, where its other devices find it.
  const annToken = await apiToken(ann);
  await expect.poll(async () => (await accountData(annToken, ann.userId, "net.oele.smaltino.privacy"))?.typing_notices).toBe(false);
  await a.getByRole("button", { name: "Close" }).click();
  await composer(a).pressSequentially("hello there", { delay: 150 });
  await a.waitForTimeout(3_000);
  await expect(b.getByText(`${ann.name} is typing…`)).toHaveCount(0);
  await composer(a).fill("");

  // After a reload it is still off; and turned on again, Ben sees her typing.
  await a.reload();
  await expect(a.getByRole("navigation", { name: "Rooms" })).toBeVisible();
  settings = await openSettings(a, "privacy");
  await expect(settings.getByRole("switch", { name: "Send typing notifications" })).not.toBeChecked();
  await settings.getByRole("switch", { name: "Send typing notifications" }).click();
  await expect(settings.getByRole("switch", { name: "Send typing notifications" })).toBeChecked();
  // The switch turns at once. The core only shares typing after the server accepts the change.
  await expect.poll(async () => (await accountData(annToken, ann.userId, "net.oele.smaltino.privacy"))?.typing_notices).toBe(true);
  await a.getByRole("button", { name: "Close" }).click();
  await a.getByRole("navigation", { name: "Rooms" }).locator("button.room-row").filter({ hasText: "Quiet keys" }).click();
  await composer(a).pressSequentially("hel");
  await expect(b.getByText(`${ann.name} is typing…`)).toBeVisible();
});

test("the people one ignores are listed in the settings, by name, and let go there", async ({ browser }) => {
  const id = run();
  const ida = await register(`ignida${id}`);
  // An unregistered ID guarantees there is no profile. A server may set a default name at registration.
  const ben = ida.userId.replace("@ignida", "@ignben");
  const carl = await register(`igncarl${id}`);
  const carlToken = await apiToken(carl);
  await fetch(`${LAB}/_matrix/client/v3/profile/${encodeURIComponent(carl.userId)}/displayname`, {
    method: "PUT",
    headers: { authorization: `Bearer ${carlToken}`, "content-type": "application/json" },
    body: JSON.stringify({ displayname: "Zeno Kiln" }),
  });
  const idaToken = await apiToken(ida);
  // Ignored from another device: a person without a name, and one with.
  await setAccountData(idaToken, ida.userId, "m.ignored_user_list", { ignored_users: { [ben]: {}, [carl.userId]: {} } });
  const a = await openPage(browser);
  await signIn(a, ida);
  const settings = await openSettings(a, "privacy");
  await settings.getByRole("button", { name: "Ignored people" }).click();
  const page = a.getByRole("dialog", { name: "Ignored people" });
  await expect(page.getByText("You do not see what the people you ignore write, and they cannot invite you. They are not told.")).toBeVisible();
  const list = page.getByRole("list", { name: "Ignored people" });
  // In the order of their names; the one without a name by his Matrix ID, the other by her name over it.
  await expect(list.locator(".list-row-headline")).toHaveText([ben, "Zeno Kiln"]);
  await expect(list.getByText(carl.userId)).toBeVisible();

  await page.getByRole("button", { name: `Stop ignoring ${ben}` }).click();
  await expect(list.locator(".list-row-headline")).toHaveText(["Zeno Kiln"]);
  await page.getByRole("button", { name: "Stop ignoring Zeno Kiln" }).click();
  await expect(page.getByText("You are not ignoring anyone.")).toBeVisible();
  // And so at the server: nobody left on the account's list.
  await expect.poll(async () => Object.keys(((await accountData(idaToken, ida.userId, "m.ignored_user_list"))?.ignored_users ?? {}) as object)).toEqual([]);
});

test("About has the privacy policy and the open-source licences of what the client holds", async ({ browser }) => {
  const ola = await register(`aboutola${run()}`);
  const a = await openPage(browser);
  await signIn(a, ola);
  const about = await openSettings(a, "about");
  await expect(about.getByRole("link", { name: /Privacy policy/ })).toHaveAttribute("href", "https://smaltino.org/privacy/");
  await expect(about.getByRole("link", { name: /Community rules/ })).toHaveAttribute("href", "https://smaltino.org/terms/");
  await about.getByRole("button", { name: "Open-source licences" }).click();
  const licences = a.getByRole("dialog", { name: "Open-source licences" });
  await expect(licences.getByText(/^Smaltino is open source, under the Apache License 2\.0\./)).toBeVisible();
  await expect(licences.getByRole("link", { name: /Source code/ })).toHaveAttribute("href", "https://github.com/Oele/smaltino");
  // Each group from what the build went by: the core's crates, the client's packages, and the rest.
  const core = licences.getByRole("list", { name: "The core (Rust)" });
  await expect(core.getByRole("listitem").filter({ has: a.getByText("matrix-sdk", { exact: true }) })).toContainText("Apache-2.0");
  const libraries = licences.getByRole("list", { name: "Libraries of the app" });
  await expect(libraries.getByRole("listitem").filter({ has: a.getByText("react", { exact: true }) })).toContainText("MIT");
  const material = licences.getByRole("list", { name: "Fonts, emoji and pictures" });
  await expect(material.getByRole("listitem").filter({ has: a.getByText("OpenMoji (stickers)", { exact: true }) })).toContainText("CC-BY-SA-4.0");
  expect(await core.getByRole("listitem").count()).toBeGreaterThan(100);
});

// Effects' words name six commands, /confetti to /bubbles. Where they wrap, in a narrow window
// at a large size of text, a line ends before a command, never between its slash and its name
// nor inside it: Firefox ended lines after the slash (SMALTINO_E2E_BROWSER=firefox), which then
// stood alone. Their text and the switch's description (what a screen reader hears) are the
// words as they are written. As on Android (LargeTextTest) and iOS (EffectsWordsTests).
test("Effects' commands keep their slash where its words wrap", async ({ browser }) => {
  const ola = await register(`slashola${run()}`);
  const a = await openPage(browser);
  await a.setViewportSize({ width: 360, height: 780 });
  await signIn(a, ola);
  const settings = await openSettings(a, "conversations");
  const words =
    "A message with 🎉, 🎆, ❄️, 💝, 🎈 or 🫧 plays confetti, fireworks, snow, hearts, balloons or bubbles over the conversation as it arrives. Also with /confetti, /fireworks, /snow, /hearts, /balloons and /bubbles. Never where the device asks for less motion.";
  const effects = settings.getByRole("switch", { name: "Effects", exact: true });
  await effects.scrollIntoViewIfNeeded();
  await expect(effects).toHaveAccessibleDescription(words);
  const meaning = effects.locator(".list-row-supporting");
  expect(await meaning.evaluate((shown) => shown.textContent), "the words' text, as written").toBe(words);
  const cut: string[] = [];
  let measured = 0;
  for (const size of ["150%", "200%"]) {
    await a.evaluate((size) => document.documentElement.style.setProperty("font-size", size), size);
    for (let width = 320; width <= 480; width += 8) {
      await a.setViewportSize({ width, height: 780 });
      // Where each line of the words begins (a character lower than the one before it), and
      // whether one begins inside a command: after its slash, up to its last letter.
      const found = await meaning.evaluate((shown) => {
        const tops: number[] = [];
        const range = document.createRange();
        const walker = document.createTreeWalker(shown, NodeFilter.SHOW_TEXT);
        for (let node = walker.nextNode() as Text | null; node; node = walker.nextNode() as Text | null) {
          for (let at = 0; at < node.data.length; at++) {
            range.setStart(node, at);
            range.setEnd(node, at + 1);
            tops.push(range.getClientRects()[0]?.top ?? Number.NaN);
          }
        }
        const text = shown.textContent ?? "";
        const starts: number[] = [];
        let last = Number.NaN;
        tops.forEach((top, at) => {
          if (top > last + 4) starts.push(at);
          if (!Number.isNaN(top)) last = top;
        });
        return [...text.matchAll(/\/\p{L}+/gu)].flatMap((command) => {
          const from = command.index ?? 0;
          const to = from + command[0].length - 1;
          return starts.filter((start) => start > from && start <= to).map((start) => `${text.slice(from, start)}|${text.slice(start, to + 1)}`);
        });
      });
      measured++;
      cut.push(...found.map((one) => `${size}, ${width} px: ${one}`));
    }
  }
  expect(measured).toBe(42);
  expect(cut, "commands cut where a line ends").toEqual([]);
});

// What stands on which page, on all three apps the same division (the plan of 26 December 2026):
// each setting by its role and its name. A setting that is moved, or added, is moved or added here.
const DIVISION: Record<SettingsPage, [role: "button" | "switch" | "radiogroup" | "group" | "combobox" | "link" | "textbox" | "list" | "status", name: string | RegExp][]> = {
  account: [
    ["button", "Change name"],
    ["button", "Change picture"],
    ["button", "Set a status"],
    ["button", "Add account"],
    ["button", "Change password"],
    ["button", "Delete account"],
    ["button", "Add an email address"],
  ],
  devices: [
    ["button", "Show a code"],
    ["list", "This device"],
  ],
  security: [["button", "Create recovery key"]],
  notifications: [
    ["switch", "Notifications"],
    ["radiogroup", "Show in notifications"],
    ["radiogroup", "Message sound"],
    ["radiogroup", "Call ringtone"],
    ["group", "Push"],
    ["radiogroup", "Conversations of two"],
    ["radiogroup", "Groups"],
    ["switch", "Messages to everyone (@room)"],
    ["switch", "Invitations"],
    ["textbox", "New keyword"],
  ],
  privacy: [
    ["switch", "Read receipts"],
    ["switch", "Online status"],
    ["switch", "Send typing notifications"],
    ["switch", "Link previews in encrypted rooms"],
    ["switch", "Maps in encrypted rooms"],
    ["button", "Ignored people"],
  ],
  conversations: [
    ["radiogroup", "Show pictures and videos"],
    ["switch", "Pictures in invitations"],
    ["switch", "Send pictures smaller"],
    ["switch", "Show unread counts"],
    ["switch", "Effects"],
    ["switch", "Show rooms marked as adult in the directory"],
    ["group", "Matrix links"],
  ],
  appearance: [
    ["radiogroup", "Theme"],
    ["radiogroup", "Accent colour"],
    ["radiogroup", "Appearance"],
    ["radiogroup", "Text size"],
    ["combobox", "Typeface of the interface"],
    ["combobox", "Typeface of conversations"],
  ],
  language: [["radiogroup", "Language"]],
  about: [
    ["button", "Report a problem"],
    ["link", /^Contact/],
    ["link", /^Help/],
    ["link", /^Community rules/],
    ["link", /^Privacy policy/],
    ["button", "Open-source licences"],
    ["button", "Keyboard shortcuts"],
    ["switch", "Developer mode"],
  ],
};

for (const [window, viewport] of [
  ["wide", { width: 1280, height: 800 }],
  ["narrow", { width: 390, height: 800 }],
] as const) {
  test(`every setting stands on the page of its subject, on one page alone, in a ${window} window`, async ({ browser }) => {
    test.setTimeout(150_000);
    const ola = await register(`walkola${run()}`);
    const a = await openPage(browser);
    await a.setViewportSize(viewport);
    await signIn(a, ola);
    // The list: who is signed in, and the subjects in their order, each leading to its page.
    const settings = await openSettings(a);
    await expect(settings).toHaveAccessibleName("Settings");
    await expect(settings.getByRole("heading", { name: "Settings" })).toBeVisible();
    const list = settings.getByRole("navigation", { name: "Settings" });
    await expect(list.locator("[data-testid^='settings-'] .list-row-headline")).toHaveText([ola.name, ...SETTINGS_PAGES.slice(1).map((page) => SUBJECTS[page])]);
    await expect(list.getByRole("button", { name: "Sign out", exact: true })).toBeVisible();
    await expect(a).toHaveURL(/\/#settings$/);
    if (window === "narrow") await expect(settingsPage(a)).toHaveCount(0);

    for (const subject of SETTINGS_PAGES) {
      const page = await openSettings(a, subject);
      await expect(page).toHaveAccessibleName(SUBJECTS[subject]);
      await expect(settings.getByRole("heading", { name: SUBJECTS[subject], exact: true }).first()).toBeVisible();
      await expect(a).toHaveURL(new RegExp(`/#settings/${subject}$`));
      if (window === "wide") {
        await expect(list).toBeVisible();
        await expect(list.locator("[aria-current='page']")).toHaveCount(1);
        await expect(list.getByTestId(`settings-${subject}`)).toHaveAttribute("aria-current", "page");
      } else {
        await expect(list).toHaveCount(0);
      }
      for (const [role, name] of DIVISION[subject]) await expect(page.getByRole(role, { name, exact: true }), `${subject}: ${name}`).toHaveCount(1);
      // And nothing that belongs on another.
      for (const other of SETTINGS_PAGES) {
        if (other === subject) continue;
        for (const [role, name] of DIVISION[other]) expect(await page.getByRole(role, { name, exact: true }).count(), `${name}, of ${other}, on ${subject}`).toBe(0);
      }
    }
    await settings.getByRole("button", { name: "Close" }).click();
    await expect(settings).toHaveCount(0);
    await expect(a).toHaveURL(/\/$/);
  });
}

test("the browser's Back, a link and a reload keep to the settings' pages", async ({ browser }) => {
  test.setTimeout(150_000);
  const ola = await register(`backola${run()}`);
  await createPlainRoom(await apiToken(ola), "Kiln");
  const a = await openPage(browser);
  await a.setViewportSize({ width: 390, height: 800 });
  await signIn(a, ola);
  const settings = settingsDialog(a);
  const list = settings.getByRole("navigation", { name: "Settings" });
  const room = a.getByRole("navigation", { name: "Rooms" }).locator("button.room-row").filter({ hasText: "Kiln" });
  await expect(room).toBeVisible();

  // Narrow: a page goes back to the list, by the browser and by its own button, and with Escape;
  // the list goes back to where one was.
  await openSettings(a, "privacy");
  await expect(settings.getByRole("heading", { name: "Privacy" })).toBeFocused();
  await a.goBack();
  await expect(list).toBeVisible();
  await expect(a).toHaveURL(/\/#settings$/);
  await openSettings(a, "about");
  await settings.getByRole("button", { name: "Back to Settings" }).click();
  await expect(list).toBeVisible();
  await expect(a).toHaveURL(/\/#settings$/);
  await openSettings(a, "language");
  await a.keyboard.press("Escape");
  await expect(list).toBeVisible();
  await a.goBack();
  await expect(settings).toHaveCount(0);
  await expect(a).toHaveURL(/\/$/);
  await expect(room).toBeVisible();
  // And on again, to where one had been.
  await a.goForward();
  await expect(list).toBeVisible();
  await settings.getByRole("button", { name: "Close" }).click();
  await expect(settings).toHaveCount(0);
  await expect(a).toHaveURL(/\/$/);

  // A reload stays on the page; from there the way back is the list, and out of it the rooms.
  await openSettings(a, "appearance");
  await a.reload();
  await expect(settingsPage(a, "appearance")).toBeVisible();
  await settings.getByRole("button", { name: "Back to Settings" }).click();
  await expect(list).toBeVisible();
  await settings.getByRole("button", { name: "Close" }).click();
  await expect(settings).toHaveCount(0);
  await expect(a).toHaveURL(/\/$/);

  // A link leads straight to a page, in a window that has the app open and in one of its own;
  // Back leads out of the settings, to the rooms. One to a page that is not there is the list.
  await a.evaluate(() => (location.hash = "#settings/notifications"));
  await expect(settingsPage(a, "notifications")).toBeVisible();
  await a.goBack();
  await expect(settings).toHaveCount(0);
  await expect(room).toBeVisible();
  const other = await a.context().newPage();
  opened.push(other);
  await a.close();
  await other.setViewportSize({ width: 1280, height: 800 });
  await other.goto("/#settings/security");
  await expect(settingsPage(other, "security")).toBeVisible({ timeout: 30_000 });
  await other.goBack();
  await expect(settingsDialog(other)).toHaveCount(0);
  await expect(other.getByRole("navigation", { name: "Rooms" })).toBeVisible();
  await other.goto("/#settings/nothing-of-the-kind");
  await expect(settingsDialog(other).getByRole("navigation", { name: "Settings" })).toBeVisible();

  // Wide: the list stays, and each page is a step back.
  await openSettings(other, "privacy");
  await openSettings(other, "appearance");
  await other.goBack();
  await expect(settingsPage(other, "privacy")).toBeVisible();
  // Closing leads past all of them.
  await openSettings(other, "about");
  await settingsDialog(other).getByRole("button", { name: "Close" }).click();
  await expect(settingsDialog(other)).toHaveCount(0);
  await expect(other).toHaveURL(/\/$/);
  // From wide to narrow the page stays, with its way back.
  await openSettings(other, "privacy");
  await other.setViewportSize({ width: 390, height: 800 });
  await expect(settingsPage(other, "privacy")).toBeVisible();
  await settingsDialog(other).getByRole("button", { name: "Back to Settings" }).click();
  await expect(settingsDialog(other).getByRole("navigation", { name: "Settings" })).toBeVisible();
});

test("the settings' list says what is urgent and how each subject stands", async ({ browser }) => {
  const ola = await register(`urgeola${run()}`);
  const a = await openPage(browser);
  await a.setViewportSize({ width: 390, height: 800 });
  await signIn(a, ola);
  const settings = await openSettings(a);
  const row = (subject: SettingsPage) => settings.getByTestId(`settings-${subject}`).locator(".list-row-supporting");
  await expect(row("account")).toHaveText(ola.userId);
  await expect(row("security")).toHaveText("No recovery key");
  await expect(row("notifications")).toHaveText("Off");
  await expect(row("appearance")).toHaveText("System");
  await expect(row("language")).toHaveText("As the browser has it");
  for (const subject of ["devices", "privacy", "conversations"] as const) await expect(row(subject)).toHaveCount(0);
  await expect(settings.locator(".settings-silent")).toHaveCount(0);

  // Recovery that is not set up, over the list: the way to its page, and gone once it is.
  await settings.locator(".security-advice").getByRole("button", { name: "Set up recovery" }).click();
  await settingsPage(a, "security").getByRole("button", { name: "Create recovery key" }).click();
  await settings.getByRole("button", { name: "I have saved it" }).click();
  await expect(settings).toHaveCount(0);
  await openSettings(a);
  await expect(row("security")).toHaveText("Verified");
  await expect(settings.locator(".security-advice")).toHaveCount(0);

  // Notifications that were asked for and that the browser blocks (as this one does): said, with
  // the way to their page.
  await a.evaluate(() => localStorage.setItem("smaltino.notify", "on"));
  await a.reload();
  const silent = settings.locator(".settings-silent");
  await expect(silent).toContainText("Notifications do not arrive in this browser.");
  await silent.getByRole("button", { name: "See why" }).click();
  await expect(settingsPage(a, "notifications")).toBeVisible();

  // Let through (a stand-in for the browser's own, which refuses here), they are on, but for the
  // rooms that are muted.
  const token = await apiToken(ola);
  const kiln = await createPlainRoom(token, "Kiln");
  await createPlainRoom(token, "Glaze");
  const mute = await fetch(`${LAB}/_matrix/client/v3/pushrules/global/override/${encodeURIComponent(kiln)}`, {
    method: "PUT",
    headers: { Authorization: `Bearer ${token}` },
    body: JSON.stringify({ actions: [], conditions: [{ kind: "event_match", key: "room_id", pattern: kiln }] }),
  });
  expect(mute.ok, "the room, muted at the server").toBe(true);
  await a.addInitScript(() => {
    Object.assign(window, {
      Notification: class {
        static permission = "granted";
        static requestPermission(): Promise<string> {
          return Promise.resolve("granted");
        }
        close() {}
      },
    });
  });
  await a.reload();
  // (Loaded again on that page, which stays.)
  await expect(settingsPage(a, "notifications")).toBeVisible();
  await openSettings(a);
  await expect(row("notifications")).toHaveText("On, except 1 room", { timeout: 30_000 });

  // What is chosen on a page is what its row says.
  await (await openSettings(a, "appearance")).getByRole("radiogroup", { name: "Appearance" }).getByRole("radio", { name: "Dark" }).click();
  await openSettings(a);
  await expect(row("appearance")).toHaveText("Dark");
});

// No row of the settings' list is cut short, in any language, width or size of text: each name
// and what it says of its page whole, within the row, and the dialog no wider than the window.
for (const [code, locale] of [
  ["en", "en-US"],
  ["nl", "nl-NL"],
  ["es", "es-ES"],
] as const) {
  test(`no subject of the settings is cut short in ${code}, at any width or size of text`, async ({ browser }) => {
    test.setTimeout(120_000);
    const words = code === "en" ? {} : (JSON.parse(readFileSync(resolve(import.meta.dirname, `../src/i18n/${code}.json`), "utf8")) as Record<string, string>);
    const L = (english: string) => words[english] ?? english;
    const tia = await register(`subtia${run()}`);
    const context = await browser.newContext({ locale, reducedMotion: "reduce" });
    const a = await context.newPage();
    a.on("pageerror", (error) => pageErrors.push(error.message));
    opened.push(a);
    await a.goto("/");
    await a.getByLabel(L("Server")).waitFor({ timeout: 15_000 }).catch(() => a.reload());
    await a.getByLabel(L("Server")).fill(LAB);
    await a.getByLabel(L("Username")).fill(tia.name);
    await a.getByLabel(L("Password")).fill(tia.password);
    await a.getByRole("button", { name: L("Sign in") }).click();
    await expect(a.getByRole("navigation", { name: L("Rooms") })).toBeVisible();
    const settings = await openSettings(a);
    await expect(settings.locator("[data-testid^='settings-'] .list-row-headline")).toHaveText([tia.name, ...SETTINGS_PAGES.slice(1).map((page) => L(SUBJECTS[page]))]);
    // (With what asks for something over it: recovery that is not set up.)
    await expect(settings.locator(".security-advice")).toBeVisible();
    const cut: string[] = [];
    let measured = 0;
    for (const size of ["100%", "125%", "150%", "200%"]) {
      await a.evaluate((size) => document.documentElement.style.setProperty("font-size", size), size);
      for (const width of [320, 360, 393, 412, 480, 600, 1024, 1280]) {
        await a.setViewportSize({ width, height: 800 });
        // (Beside the list a page is open; on a narrower window the list stands alone.)
        // (From 56 rem, in the page's own size of text.)
        await expect(settings).toHaveClass(width > 56 * 16 * (parseFloat(size) / 100) ? /beside/ : /^(?!.*beside)/);
        if (!(await settings.locator(".settings-list").isVisible())) await openSettings(a);
        const found = await settings.evaluate((dialog) => {
          const faults: string[] = [];
          /** On how many lines a word of an element stands. */
          const lines = (part: HTMLElement, word: string) => {
            const text = part.firstChild!;
            const at = document.createRange();
            at.setStart(text, text.textContent!.indexOf(word));
            at.setEnd(text, text.textContent!.indexOf(word) + word.length);
            return new Set([...at.getClientRects()].map((line) => Math.round(line.top))).size;
          };
          for (const row of dialog.querySelectorAll<HTMLElement>(".settings-list [data-testid^='settings-']")) {
            const name = row.dataset.testid;
            for (const part of row.querySelectorAll<HTMLElement>(".list-row-headline, .list-row-supporting")) {
              // (The account's address may be longer than a narrow list is wide.)
              if (name === "settings-account" && !document.documentElement.hasAttribute("data-large-text")) continue;
              // (In large text on a narrow window no line holds the longest of them.)
              const broken = name === "settings-account" || document.documentElement.hasAttribute("data-large-text") ? undefined : (part.textContent ?? "").split(/\s+/).find((word) => lines(part, word) > 1);
              if (broken) faults.push(`${name}: "${broken}" broken over two lines`);
              if (part.scrollWidth > part.clientWidth + 1) faults.push(`${name}: "${part.textContent}" cut short (${part.scrollWidth} in ${part.clientWidth})`);
            }
            if (row.scrollWidth > row.clientWidth + 1) faults.push(`${name}: wider than its row`);
          }
          for (const one of [dialog, ...dialog.querySelectorAll<HTMLElement>(".settings-panes, .settings-list, .settings-page")]) {
            if (one.scrollWidth > one.clientWidth + 1) faults.push(`${one.className} scrolls sideways (${one.scrollWidth} in ${one.clientWidth})`);
          }
          if (dialog.getBoundingClientRect().right > innerWidth + 0.5) faults.push("the dialog wider than the window");
          return faults;
        });
        measured++;
        cut.push(...found.map((fault) => `${size}, ${width} px: ${fault}`));
      }
    }
    expect(measured).toBe(32);
    expect(cut, `cut short in ${code}`).toEqual([]);
  });
}

/** A suffix of names, new with every test. */
function run(): string {
  return runId();
}
