// A walk through the screens of a populated account. With SHOTS=1 it saves screenshots to
// .lab/shots/ so that whoever changes the interface (human or AI) can look at the result;
// with A11Y=1 it has each screen looked over for accessibility, and fails on what is found.
// Runs only when asked: SHOTS=1 pnpm exec playwright test screens
import AxeBuilder from "@axe-core/playwright";
import { expect, type Page, test } from "@playwright/test";
import { THEMES } from "../src/themes";
import { apiToken, createEncryptedRoom, LAB, register, roomInfo, runId, setAccountData, startNew } from "./lab";

test.skip(!process.env.SHOTS && !process.env.A11Y, "set SHOTS=1 to render screenshots, A11Y=1 to look the screens over");

const SHOTS = "../.lab/shots";

async function signIn(page: Page, name: string, password: string) {
  await page.goto("/");
  await page.getByLabel("Server").fill(LAB);
  await page.getByLabel("Username").fill(name);
  await page.getByLabel("Password").fill(password);
  await page.getByRole("button", { name: "Sign in" }).click();
  await page.getByRole("navigation", { name: "Rooms" }).waitFor();
}

/**
 * With A11Y=1 every screen that is passed through is also looked over by axe, for what can
 * be told by rule about its accessibility (names, roles, contrast, landmarks, headings, the
 * size of what is clicked), in a light desktop window and a dark phone-sized one. Anything
 * it finds fails the test, which is how scripts/check.sh runs it; the pictures are only
 * kept with SHOTS=1.
 *
 * The size of what is clicked (`target-size`, WCAG 2.2's 2.5.8) axe leaves out unless it
 * is asked for, and it is, as iOS's audit has its touch targets of 44 points (Audit.swift)
 * and Android's checks theirs of 40 dp (AppTest.kt): 24 px each way, or less with room
 * enough around it that a circle of 24 about its middle reaches no other target. axe
 * weighs each element as it is laid out, at a mouse's pointer: the larger area a finger
 * is given (styles.css, "Touch") is a pseudo-element, which it does not see.
 */
// (The pages are asked for less motion: a thing is looked over as it stands once it has
// come, not half-way through coming.)
const found: string[] = [];
function watched(page: Page): Page {
  const picture = page.screenshot.bind(page);
  page.screenshot = async (options) => {
    if (process.env.A11Y) {
      const screen = String(options?.path ?? "").split("/").pop() ?? "";
      const { violations } = await new AxeBuilder({ page }).options({ rules: { "target-size": { enabled: true } } }).analyze();
      for (const v of violations) {
        // (With the element as it stood, cut short: what it was is half of what was wrong with it.)
        for (const n of v.nodes) found.push(`${screen}: ${v.id} (${v.impact}) at ${n.target.join(" ")}: ${n.any.map((c) => c.message).join("; ") || v.help} | ${n.html.slice(0, 260)}`);
      }
    }
    return process.env.SHOTS ? picture(options) : Buffer.alloc(0);
  };
  return page;
}

test("screenshots", async ({ browser }) => {
  // Looking each screen over takes its time.
  if (process.env.A11Y) test.setTimeout(300_000);
  const run = runId();
  const ada = await register(`ada${run}`);
  const grace = await register(`grace${run}`);
  const adaToken = await apiToken(ada);
  await createEncryptedRoom(adaToken, "Mosaic workshop", [grace]);
  await createEncryptedRoom(adaToken, "Kiln schedule", [grace]);

  const a = watched(await (await browser.newContext({ reducedMotion: "reduce", viewport: { width: 1200, height: 760 } })).newPage());
  const g = watched(await (await browser.newContext({ reducedMotion: "reduce", viewport: { width: 390, height: 780 }, colorScheme: "dark" })).newPage());
  await a.goto("/");
  // The form once it is there: before, the page is still starting (no heading yet), and axe
  // looked at that instead on a busy machine (2026-11-28).
  await a.getByLabel("Server").waitFor();
  await a.screenshot({ path: `${SHOTS}/login.png` });
  await signIn(a, ada.name, ada.password);
  await signIn(g, grace.name, grace.password);

  // Ada gives herself a name and a picture.
  await a.getByTitle("Account", { exact: true }).click();
  await a.getByRole("tab", { name: "Profile" }).click();
  await a.getByRole("button", { name: "Change name" }).click();
  await a.getByRole("dialog", { name: "Your name" }).getByLabel("Name", { exact: true }).fill("Ada Mosaic");
  await a.getByRole("dialog", { name: "Your name" }).getByRole("button", { name: "Save" }).click();
  await a.locator('input[type="file"][accept="image/*"]').setInputFiles("../tests/fixtures/picture.png");
  await a.locator(".profile img.avatar").waitFor();
  await a.screenshot({ path: `${SHOTS}/account.png` });
  // The settings: this browser's, and what is heard of across the account.
  await a.getByRole("tab", { name: "Settings" }).click();
  await a.getByRole("radiogroup", { name: "Groups" }).waitFor();
  await a.screenshot({ path: `${SHOTS}/settings.png`, fullPage: true });
  await a.getByRole("button", { name: "Close" }).click();

  await g.getByTitle("Show Invites").click();
  await g.getByRole("navigation", { name: "Rooms" }).getByRole("button", { name: /^Mosaic workshop/ }).click();
  await g.screenshot({ path: `${SHOTS}/invite-phone-dark.png` });
  await g.getByRole("button", { name: "Accept" }).click();
  await g.getByRole("textbox", { name: "Message" }).waitFor();
  await a.getByRole("navigation", { name: "Rooms" }).getByRole("button", { name: /^Mosaic workshop/ }).click();

  const say = async (page: Page, text: string) => {
    await page.getByRole("textbox", { name: "Message" }).fill(text);
    await page.getByRole("textbox", { name: "Message" }).press("Enter");
    await a.getByRole("list", { name: "Messages" }).getByText(text).waitFor();
    await g.getByRole("list", { name: "Messages" }).getByText(text).waitFor();
  };
  await say(a, "The cobalt glass arrived this morning.");
  await say(a, "Three sheets, all intact.");
  await say(g, "Wonderful. Is it the deep blue or the lighter one?");
  await say(a, "Deep blue. Smaltino, properly speaking: potash glass coloured with cobalt oxide, ground to a pigment since the sixteenth century.");
  await say(g, "Then we can finish the border this week 🎉");
  // Markdown, shown as formatting.
  await a.getByRole("textbox", { name: "Message" }).fill("Still to order:\n- **two** sheets of the pale blue\n- grout, the `G-12` kind\n\nPrices are at https://example.org/glass");
  await a.getByRole("textbox", { name: "Message" }).press("Enter");
  await g.getByRole("list", { name: "Messages" }).locator("strong", { hasText: "two" }).waitFor();
  // A reaction, an answer in the making, and the actions of the message under the pointer.
  const line = (page: Page, text: string) => page.getByRole("listitem").filter({ has: page.locator(".text", { hasText: text }) });
  await line(g, "Three sheets, all intact.").hover();
  await line(g, "Three sheets, all intact.").getByRole("button", { name: "React", exact: true }).click();
  await line(g, "Three sheets, all intact.").getByRole("button", { name: "React with 🎉" }).click();
  await line(a, "Three sheets, all intact.").getByRole("button", { name: "🎉, 1" }).waitFor();
  await line(a, "Wonderful. Is it the deep blue").hover();
  await line(a, "Wonderful. Is it the deep blue").getByRole("button", { name: "Reply" }).click();
  await a.getByRole("textbox", { name: "Message" }).fill("The deep one");
  await line(a, "Then we can finish the border").hover();
  await a.screenshot({ path: `${SHOTS}/actions-desktop.png` });
  await a.getByRole("textbox", { name: "Message" }).press("Enter");
  await line(g, "The deep one").waitFor();
  await line(g, "The deep one").locator(".line").click();
  await g.screenshot({ path: `${SHOTS}/actions-phone-dark.png` });
  await line(g, "The deep one").locator(".line").click();

  // Naming someone: the list while typing an @, then the name as a pill, and the message
  // marked for Grace on her side.
  await a.getByRole("textbox", { name: "Message" }).pressSequentially("Could @gr");
  await a.getByRole("listbox", { name: "People to mention" }).getByRole("option").first().waitFor();
  await a.screenshot({ path: `${SHOTS}/mention-list.png` });
  await a.getByRole("textbox", { name: "Message" }).press("Enter");
  await a.getByRole("textbox", { name: "Message" }).pressSequentially("check the kiln on Friday?");
  await a.locator(".composer .field-pills .pill").waitFor();
  await a.screenshot({ path: `${SHOTS}/mention-composer.png` });
  await a.getByRole("textbox", { name: "Message" }).press("Enter");
  await g.getByRole("list", { name: "Messages" }).getByRole("link", { name: /grace/ }).waitFor();

  // A voice message from Grace, played on Ada's side so that the bars show progress.
  await g.getByRole("button", { name: "Record a voice message" }).click();
  await g.waitForTimeout(1500);
  // The recording takes the composer's row, its send button where the microphone was.
  await g.screenshot({ path: `${SHOTS}/recording.png`, clip: (await g.locator(".composer").boundingBox())! });
  await g.getByRole("button", { name: "Send recording" }).click();
  const voice = a.getByRole("group", { name: /^Voice message/ });
  await voice.waitFor();
  await voice.getByRole("button", { name: "Play voice message" }).click();
  await voice.getByRole("button", { name: "Pause voice message" }).waitFor();
  await a.waitForTimeout(600);

  // A picture with a caption, and a file.
  await g.getByRole("textbox", { name: "Message" }).fill("The sheets, unpacked");
  await g.locator('.composer input[type="file"]').setInputFiles("../tests/fixtures/picture.png");
  await g.screenshot({ path: `${SHOTS}/picked-phone-dark.png` });
  await g.getByRole("button", { name: "Send", exact: true }).click();
  await a.getByRole("button", { name: "Show picture: The sheets, unpacked" }).locator("img").waitFor();
  await a.locator('.composer input[type="file"]').setInputFiles({
    name: "border-pattern.pdf",
    mimeType: "application/pdf",
    buffer: Buffer.alloc(48_200, 1),
  });
  await a.getByRole("button", { name: "Send", exact: true }).click();
  await g.getByRole("button", { name: /border-pattern\.pdf/ }).waitFor();
  // Grace starts on an answer, so that Ada's side shows someone typing; both have read
  // everything, which puts their marks on the last message.
  await g.getByRole("textbox", { name: "Message" }).pressSequentially("Shall I bring the");
  await a.getByText(/is typing/).waitFor();
  await a.getByRole("button", { name: /^Read by/ }).waitFor();
  await a.waitForTimeout(800);
  await a.screenshot({ path: `${SHOTS}/room-desktop.png` });
  await g.screenshot({ path: `${SHOTS}/room-phone-dark.png` });
  // A right click on a message, and on a room in the list: a menu of the app's own.
  for (const [page, name] of [[a, "desktop"], [g, "phone-dark"]] as const) {
    await line(page, "Three sheets, all intact.").locator(".text").click({ button: "right", position: { x: 6, y: 6 } });
    await page.getByRole("menu", { name: "Message actions" }).getByRole("menuitem").first().waitFor();
    await page.screenshot({ path: `${SHOTS}/message-menu-${name}.png` });
    await page.keyboard.press("Escape");
  }
  await a.getByRole("navigation", { name: "Rooms" }).getByRole("button", { name: /^Mosaic workshop/ }).click({ button: "right" });
  await a.getByRole("menu", { name: "Mosaic workshop" }).getByRole("menuitem").first().waitFor();
  await a.screenshot({ path: `${SHOTS}/room-menu-desktop.png` });
  await a.keyboard.press("Escape");
  // A call, where the homeserver has the means for one: begun by Ada, which rings Grace
  // (they are two in the room). Declined, and left again.
  await a.getByRole("button", { name: "Start a call" }).click();
  const calling = a.locator(".in-call-bar");
  await calling.getByText(/Nobody else is yet|The call ended/).waitFor({ timeout: 30_000 });
  if (await calling.getByText(/Nobody else is yet/).isVisible()) {
    const rung = g.getByRole("alert").filter({ hasText: "is calling" });
    await rung.waitFor({ timeout: 30_000 });
    await a.screenshot({ path: `${SHOTS}/call-alone-desktop.png` });
    await g.screenshot({ path: `${SHOTS}/ringing-phone-dark.png` });
    await rung.getByRole("button", { name: "Decline", exact: true }).click();
    // With nobody else in it, the call ends for Ada too, and says why (call.ts). (Leaving it
    // by hand raced that: once the word came first, and stayed.)
    await calling.getByText(/declined the call/).waitFor();
    await calling.getByRole("button", { name: "Close" }).click();
  } else {
    await calling.getByRole("button", { name: "Close" }).click();
  }
  await calling.waitFor({ state: "detached" });
  await g.getByRole("textbox", { name: "Message" }).fill("");

  // A video and a sound: asked for on the phone, playing on the desktop.
  await g.locator('.composer input[type="file"]').setInputFiles(["../tests/fixtures/clip.webm", "../tests/fixtures/tone.ogg"]);
  await g.getByRole("button", { name: "Send", exact: true }).click();
  await a.getByRole("button", { name: "Play sound: tone.ogg" }).waitFor();
  await g.getByRole("button", { name: "Play sound: tone.ogg" }).waitFor();
  await a.getByRole("button", { name: "Play video: clip.webm" }).click();
  await a.locator("video").waitFor();
  await a.waitForTimeout(600);
  await a.screenshot({ path: `${SHOTS}/media-desktop.png` });
  await g.screenshot({ path: `${SHOTS}/media-phone-dark.png` });

  // The room looked at closely, by the one who may change it and by the one who may not.
  // Its info, beside the conversation: the topic is changed with "Edit", as on Android.
  const info = await roomInfo(a);
  await info.getByRole("button", { name: "Edit" }).click();
  await a.getByRole("dialog", { name: "Name and topic" }).getByLabel("Topic").fill("Cobalt, grout and the border pattern");
  await a.screenshot({ path: `${SHOTS}/edit-room-desktop.png` });
  await a.getByRole("dialog", { name: "Name and topic" }).getByRole("button", { name: "Save" }).click();
  await g.getByText(/Cobalt, grout/).waitFor();
  await info.getByText(/Cobalt, grout/).waitFor();
  await a.screenshot({ path: `${SHOTS}/details-desktop.png` });
  await info.getByRole("button", { name: /^People/ }).click();
  await a.getByRole("list", { name: "People" }).getByText("Ada Mosaic").waitFor();
  await a.screenshot({ path: `${SHOTS}/people-desktop.png` });
  // And the files sent into the room.
  await a.getByRole("button", { name: "Back to the room info" }).click();
  await info.getByRole("button", { name: "Files" }).click();
  await a.getByRole("list", { name: "Files" }).getByText("border-pattern.pdf").waitFor();
  await a.screenshot({ path: `${SHOTS}/files-desktop.png` });
  await a.getByRole("button", { name: "Close" }).click();
  await roomInfo(g);
  await g.getByRole("complementary", { name: "Room info" }).getByText(/Cobalt, grout/).waitFor();
  await g.screenshot({ path: `${SHOTS}/info-phone-dark.png` });
  await g.getByRole("complementary", { name: "Room info" }).getByRole("button", { name: /^People/ }).click();
  await g.getByRole("list", { name: "People" }).getByText("Ada Mosaic").waitFor();
  await g.screenshot({ path: `${SHOTS}/details-phone-dark.png` });
  await g.getByRole("button", { name: "Close" }).click();
  await g.getByRole("button", { name: "Back to rooms" }).click();
  await g.screenshot({ path: `${SHOTS}/list-phone-dark.png` });

  // At an accessibility size of text (textSize.ts: the page's text at 1.45 times the usual or
  // more; here twice, as the browser's own size of text would have it): what the design holds
  // to a line or two wraps rather than being cut short, the room's name and the line under it
  // in the bar too, a room's last message keeps three lines, and the settings keep their words
  // whole within the dialog (docs/STYLE.md).
  const html = g.locator("html");
  await expect(html).not.toHaveAttribute("data-large-text");
  await g.evaluate(() => document.documentElement.style.setProperty("font-size", "200%"));
  await expect(html).toHaveAttribute("data-large-text", "");
  await g.screenshot({ path: `${SHOTS}/large-text-list-phone-dark.png` });
  const cutShort = (selector: string) =>
    g.locator(selector).evaluateAll((all) => all.filter((e) => e.scrollWidth > e.clientWidth + 1).map((e) => e.textContent));
  expect(await cutShort(".list-row-headline"), "no room's name cut short").toEqual([]);
  await g.getByRole("navigation", { name: "Rooms" }).getByRole("button", { name: /^Mosaic workshop/ }).click();
  await g.locator(".room > header h2").getByText("Mosaic workshop").waitFor();
  expect(await cutShort(".room > header :is(h2, .title-button, .room-about)"), "the bar's words whole").toEqual([]);
  // The message box keeps room for its words: they have a line of their own in it, the plus
  // and the emoji under them, and what it asks for fits on that line.
  const box = await g.locator(".composer textarea").evaluate((field: HTMLTextAreaElement) => {
    const style = getComputedStyle(field);
    const probe = document.createElement("span");
    probe.style.cssText = "position: fixed; visibility: hidden; white-space: pre;";
    probe.style.font = style.font;
    probe.style.letterSpacing = style.letterSpacing;
    probe.textContent = field.placeholder;
    document.body.append(probe);
    const asked = probe.getBoundingClientRect().width;
    probe.remove();
    return { asked, room: field.clientWidth - parseFloat(style.paddingLeft) - parseFloat(style.paddingRight) };
  });
  expect(box.room, `room for "Message…" (${box.asked} px) on one line`).toBeGreaterThanOrEqual(box.asked);
  await g.screenshot({ path: `${SHOTS}/large-text-room-phone-dark.png` });
  await g.getByRole("button", { name: "Back to rooms" }).click();
  // The account's settings: their segmented choices are chips there, one for each, the chosen
  // one ticked, going whole to the next line; a switch or a button at a row's end that would
  // break the longest of its words stands under them (the switch of "Effects" left them a
  // letter or two to a line, and the appearance's four reached past the dialog's edge). Nothing
  // reaches past the dialog's edge but in what scrolls sideways (its tabs), no word is broken
  // that would fit on a line of the dialog, and a chip is chosen as a segment was.
  await g.getByTitle("Account", { exact: true }).click();
  await g.getByRole("tab", { name: "Settings" }).click();
  const account = g.getByRole("dialog");
  await expect(account.locator(".loading, .loading-rows")).toHaveCount(0);
  const appearance = account.getByRole("radiogroup", { name: "Appearance" });
  await appearance.waitFor();
  const laidOut = await account.evaluate((dialog) => {
    const body = dialog.querySelector(".dialog-body") as HTMLElement;
    const padded = getComputedStyle(body);
    const line = body.clientWidth - parseFloat(padded.paddingLeft) - parseFloat(padded.paddingRight);
    // A word (between spaces, hyphens and slashes, where a line may break) on more than one line,
    // that would have fitted on a line of the dialog by itself.
    const broken: string[] = [];
    const walker = document.createTreeWalker(dialog, NodeFilter.SHOW_TEXT);
    for (let node = walker.nextNode(); node; node = walker.nextNode()) {
      for (const word of (node.textContent ?? "").matchAll(/[^\s\-\u2010-\u2014/]+/g)) {
        const range = document.createRange();
        range.setStart(node, word.index);
        range.setEnd(node, word.index + word[0].length);
        const lines = new Set([...range.getClientRects()].filter((r) => r.width > 0).map((r) => Math.round(r.bottom)));
        if (lines.size < 2) continue;
        const probe = document.createElement("span");
        probe.style.cssText = "position: fixed; visibility: hidden; white-space: pre;";
        probe.style.font = getComputedStyle(node.parentElement!).font;
        probe.textContent = word[0];
        document.body.append(probe);
        const wide = probe.getBoundingClientRect().width;
        probe.remove();
        if (wide <= line) broken.push(`"${word[0]}" (${Math.round(wide)} of ${Math.round(line)} px) in ${node.parentElement!.className}`);
      }
    }
    const edge = dialog.getBoundingClientRect();
    const scrolled = (e: Element) => {
      for (let up = e.parentElement; up && up !== dialog; up = up.parentElement) {
        if (["auto", "scroll"].includes(getComputedStyle(up).overflowX) && up.scrollWidth > up.clientWidth) return true;
      }
      return false;
    };
    const past = [...dialog.querySelectorAll("*")]
      .filter((e) => {
        const r = e.getBoundingClientRect();
        return r.width > 0 && r.height > 0 && (r.left < edge.left - 1 || r.right > edge.right + 1) && !scrolled(e);
      })
      .map((e) => `${e.tagName.toLowerCase()}.${e.className} "${(e.textContent ?? "").slice(0, 30)}"`);
    return { broken, past };
  });
  expect(laidOut.past, "nothing past the dialog's edge").toEqual([]);
  expect(laidOut.broken, "no word broken that fits on a line").toEqual([]);
  const chips = await appearance.getByRole("radio").all();
  expect(new Set(await Promise.all(chips.map(async (one) => Math.round((await one.boundingBox())!.y)))).size, "the appearance's chips on more lines than one").toBeGreaterThan(1);
  const effects = account.getByRole("switch", { name: "Effects", exact: true });
  const [words, turned] = await Promise.all([effects.locator(".list-row-text").boundingBox(), effects.locator(".list-row-switch").boundingBox()]);
  expect(turned!.y, "the switch of Effects under its words").toBeGreaterThanOrEqual(words!.y + words!.height);
  expect(Math.abs(turned!.x - words!.x), "the switch of Effects where its words begin").toBeLessThan(1);
  await g.screenshot({ path: `${SHOTS}/large-text-settings-phone-dark.png` });
  // A chip chosen, ticked, alone; and the one before chosen again.
  const dark = appearance.getByRole("radio", { name: "Dark" });
  const system = appearance.getByRole("radio", { name: "System" });
  await expect(system.locator("svg.icon")).toBeVisible();
  await dark.click();
  await expect(dark).toHaveAttribute("aria-checked", "true");
  await expect(system).toHaveAttribute("aria-checked", "false");
  await expect(dark.locator("svg.icon")).toBeVisible();
  await expect(appearance.locator("svg.icon")).toHaveCount(1);
  await effects.scrollIntoViewIfNeeded();
  await g.screenshot({ path: `${SHOTS}/large-text-settings-effects-phone-dark.png` });
  await system.click();
  await expect(system).toHaveAttribute("aria-checked", "true");
  await account.getByRole("button", { name: "Close" }).click();
  await g.evaluate(() => document.documentElement.style.removeProperty("font-size"));
  await expect(html).not.toHaveAttribute("data-large-text");

  // What opens over or beside the conversation, at each size: what is pinned (with Unpin for
  // Ada, who may change it); the emoji and the stickers; the attach panel, the formatting
  // bar, a poll asked and answered; a reply and a correction in the making; a thread and the
  // room's threads; a picture looked at; a search; the room's settings; someone's details.
  await g.getByRole("navigation", { name: "Rooms" }).getByRole("button", { name: /^Mosaic workshop/ }).click();
  await g.getByRole("textbox", { name: "Message" }).waitFor();
  const deep = line(a, "Deep blue. Smaltino");
  await deep.locator(".text").hover();
  await deep.getByRole("button", { name: "More", exact: true }).click();
  await a.getByRole("menu", { name: "Message actions" }).getByRole("menuitem", { name: "Pin", exact: true }).click();
  const pinned = (page: Page) => page.getByRole("complementary", { name: "Pinned messages" });
  const pins = (page: Page) => page.locator(".room > header").getByRole("button", { name: "1 pinned message" });
  await pins(a).click();
  await pinned(a).getByRole("button", { name: "Unpin" }).waitFor();
  await a.screenshot({ path: `${SHOTS}/pinned-desktop.png` });
  await pinned(a).getByRole("button", { name: "Close" }).click();

  // (Here and below the desktop and the phone at once, each on its own: looking each screen
  // over takes its time.)
  const both = (each: (page: Page, name: string) => Promise<void>) => Promise.all([each(a, "desktop"), each(g, "phone-dark")]);
  await both(async (page, name) => {
    await page.getByRole("button", { name: "Emoji", exact: true }).click();
    const picker = page.getByRole("dialog", { name: "Emoji, GIFs and stickers" });
    await picker.getByRole("tablist", { name: "Groups of emoji" }).waitFor();
    await page.screenshot({ path: `${SHOTS}/emoji-${name}.png` });
    await picker.getByRole("tab", { name: "Stickers" }).click();
    await expect(picker.getByRole("tab", { name: "Stickers" })).toHaveAttribute("aria-selected", "true");
    await expect(picker.getByText("Fetching the stickers…")).toHaveCount(0);
    await page.screenshot({ path: `${SHOTS}/stickers-${name}.png` });
    await page.keyboard.press("Escape");
    await picker.waitFor({ state: "detached" });

    const attach = page.getByRole("dialog", { name: "Attach" });
    await page.getByRole("button", { name: "Attach" }).click();
    await attach.getByRole("button", { name: "Formatting" }).waitFor();
    await page.screenshot({ path: `${SHOTS}/attach-${name}.png` });
    await attach.getByRole("button", { name: "Formatting" }).click();
    await page.getByRole("textbox", { name: "Message" }).fill("the **pale** blue");
    await page.getByRole("toolbar", { name: "Text formatting" }).waitFor();
    await page.screenshot({ path: `${SHOTS}/formatting-${name}.png` });
    await page.getByRole("button", { name: "Close text formatting" }).click();
    await page.getByRole("textbox", { name: "Message" }).fill("");
  });

  await a.getByRole("button", { name: "Attach" }).click();
  await a.getByRole("dialog", { name: "Attach" }).getByRole("button", { name: "Poll" }).click();
  const asking = a.getByRole("dialog", { name: "Poll" });
  await asking.getByLabel("Question", { exact: true }).fill("Which grout for the border?");
  await asking.getByLabel("Answer 1", { exact: true }).fill("Charcoal");
  await asking.getByLabel("Answer 2", { exact: true }).fill("Ivory");
  await a.screenshot({ path: `${SHOTS}/poll-dialog-desktop.png` });
  await asking.getByRole("button", { name: "Ask" }).click();
  const poll = (page: Page) => page.getByRole("list", { name: "Messages" }).getByRole("group", { name: "Poll: Which grout for the border?" });
  await poll(g).getByRole("button", { name: "Charcoal" }).click();
  await poll(a).getByText("1 person voted.").waitFor();
  await a.screenshot({ path: `${SHOTS}/poll-desktop.png` });
  await g.screenshot({ path: `${SHOTS}/poll-phone-dark.png` });
  // (What is pinned is asked again as something happens in the room: Grace has it since the poll.)
  await pins(g).click();
  await pinned(g).getByRole("listitem").waitFor();
  await g.screenshot({ path: `${SHOTS}/pinned-phone-dark.png` });
  await pinned(g).getByRole("button", { name: "Close" }).click();
  await pins(a).click();
  await pinned(a).getByRole("button", { name: "Unpin" }).click();
  await pinned(a).getByText("Nothing is pinned here any more.").waitFor();
  await pinned(a).getByRole("button", { name: "Close" }).click();

  // An answer begun on the phone, a correction on the desktop.
  await line(g, "Three sheets, all intact.").locator(".line").click();
  await line(g, "Three sheets, all intact.").getByRole("button", { name: "Reply", exact: true }).click();
  await g.getByRole("group", { name: /^Replying to/ }).waitFor();
  await g.screenshot({ path: `${SHOTS}/replying-phone-dark.png` });
  await g.getByRole("group", { name: /^Replying to/ }).getByRole("button", { name: "Cancel" }).click();
  await line(a, "The cobalt glass arrived").hover();
  await line(a, "The cobalt glass arrived").getByRole("button", { name: "Edit", exact: true }).click();
  await expect(a.getByRole("textbox", { name: "Message" })).toHaveValue("The cobalt glass arrived this morning.");
  await a.screenshot({ path: `${SHOTS}/editing-desktop.png` });
  await a.keyboard.press("Escape");
  await expect(a.getByRole("group", { name: "Editing your message" })).toHaveCount(0);

  // A thread, begun by Ada and read by Grace; then the room's threads, and its settings.
  const sheets = line(a, "Three sheets, all intact.");
  await sheets.locator(".text").hover();
  await sheets.getByRole("button", { name: "More", exact: true }).click();
  await a.getByRole("menu", { name: "Message actions" }).getByRole("menuitem", { name: "Reply in thread" }).click();
  const thread = (page: Page) => page.getByRole("complementary", { name: "Thread" });
  await thread(a).getByRole("textbox", { name: "Message" }).fill("One of them has a chipped corner after all.");
  await thread(a).getByRole("textbox", { name: "Message" }).press("Enter");
  await thread(a).getByRole("list", { name: "Messages" }).getByText("One of them has a chipped corner").waitFor();
  await a.screenshot({ path: `${SHOTS}/thread-desktop.png` });
  await thread(a).getByRole("button", { name: "Close" }).click();
  await g.getByRole("list", { name: "Messages" }).getByRole("button", { name: /1 reply/ }).click();
  await thread(g).getByRole("list", { name: "Messages" }).getByText("One of them has a chipped corner").waitFor();
  await g.screenshot({ path: `${SHOTS}/thread-phone-dark.png` });
  await thread(g).getByRole("button", { name: "Close" }).click();
  const threads = await roomInfo(a, "Threads");
  await threads.getByRole("list", { name: "Threads" }).getByRole("button").waitFor();
  await a.screenshot({ path: `${SHOTS}/threads-desktop.png` });
  await a.getByRole("button", { name: "Back to the room info" }).click();
  await a.getByRole("complementary", { name: "Room info" }).getByRole("button", { name: /^Settings/ }).click();
  await a.getByRole("complementary", { name: "Room settings" }).waitFor();
  await a.screenshot({ path: `${SHOTS}/room-settings-desktop.png` });
  await a.getByRole("complementary", { name: "Room settings" }).getByRole("button", { name: "Close" }).click();

  // The picture, the search and someone's details, at both sizes.
  await both(async (page, name) => {
    const other = page === a ? grace.name : "Ada Mosaic";
    await page.getByRole("button", { name: "Show picture: The sheets, unpacked" }).click();
    const viewer = page.getByRole("dialog", { name: /The sheets, unpacked/ });
    await viewer.locator("img").first().waitFor();
    await page.screenshot({ path: `${SHOTS}/viewer-${name}.png` });
    await page.keyboard.press("Escape");
    await viewer.waitFor({ state: "detached" });

    await page.locator(".room > header").getByRole("button", { name: "Search", exact: true }).click();
    const search = page.getByRole("complementary", { name: "Search" });
    await search.getByRole("searchbox").fill("cobalt");
    await search.getByRole("list", { name: "Results" }).getByRole("listitem").first().waitFor();
    await page.screenshot({ path: `${SHOTS}/search-${name}.png` });
    await search.getByRole("button", { name: "Close" }).click();

    await page.getByRole("list", { name: "Messages" }).getByRole("button", { name: `About ${other}` }).first().click();
    const about = page.getByRole("complementary", { name: `About ${other}` });
    await about.getByRole("button", { name: "Close" }).waitFor();
    await page.screenshot({ path: `${SHOTS}/person-${name}.png` });
    await about.getByRole("button", { name: "Close" }).click();
  });

  // The keys there are, and a new space, on the desktop; the account's tabs on the phone.
  await Promise.all([
    (async () => {
      await a.keyboard.press("ControlOrMeta+/");
      await a.getByRole("dialog", { name: "Keyboard shortcuts" }).waitFor();
      await a.screenshot({ path: `${SHOTS}/shortcuts.png` });
      await a.keyboard.press("Escape");
      await startNew(a, "New space");
      const space = a.getByRole("dialog", { name: "New space" });
      await space.getByLabel("Space name").fill("Studio");
      await a.screenshot({ path: `${SHOTS}/new-space.png` });
      await space.getByRole("button", { name: "Close" }).click();
    })(),
    (async () => {
      await g.getByRole("button", { name: "Back to rooms" }).click();
      await g.getByTitle("Account", { exact: true }).click();
      for (const tab of ["Profile", "Settings", "Security", "Devices"]) {
        await g.getByRole("tab", { name: tab }).click();
        await expect(g.getByRole("tab", { name: tab })).toHaveAttribute("aria-selected", "true");
        // (Once what the tab fetches is there.)
        await expect(g.getByRole("dialog").locator(".loading, .loading-rows")).toHaveCount(0);
        await g.screenshot({ path: `${SHOTS}/account-${tab.toLowerCase()}-phone-dark.png` });
      }
      await g.getByRole("button", { name: "Close" }).click();
    })(),
  ]);

  // Security: a new account is asked to set up recovery and gets a key to keep. Another
  // sign-in to the same account is then asked to prove itself.
  await a.getByRole("button", { name: "Set up recovery" }).click();
  await a.screenshot({ path: `${SHOTS}/security-setup.png` });
  await a.getByRole("button", { name: "Create recovery key" }).click();
  await a.getByLabel("Recovery key").waitFor();
  await a.screenshot({ path: `${SHOTS}/security-key.png` });
  await a.getByRole("button", { name: "I have saved it" }).click();
  await a.getByTitle("Account", { exact: true }).click();
  await a.getByRole("tab", { name: "Security" }).click();
  // (Not while the device is still being checked, which is a status too.)
  await a.getByRole("dialog").getByRole("status").filter({ hasText: "This device is verified" }).waitFor();
  await a.screenshot({ path: `${SHOTS}/security-ok.png` });
  await a.getByRole("button", { name: "Close" }).click();
  const a2 = watched(await (await browser.newContext({ reducedMotion: "reduce", viewport: { width: 390, height: 780 }, colorScheme: "dark" })).newPage());
  await signIn(a2, ada.name, ada.password);
  await a2.getByRole("button", { name: "Verify", exact: true }).waitFor();
  await a2.screenshot({ path: `${SHOTS}/security-banner-phone-dark.png` });
  await a2.getByRole("button", { name: "Verify", exact: true }).click();
  await a2.screenshot({ path: `${SHOTS}/security-verify-phone-dark.png` });

  // The other way to verify: comparing emoji with the device that is already trusted.
  await a2.getByRole("button", { name: "Verify with another device" }).click();
  await a2.getByRole("dialog").getByRole("status").waitFor();
  await a2.screenshot({ path: `${SHOTS}/verify-waiting-phone-dark.png` });
  const respond = a.getByRole("button", { name: "Respond" });
  for (let i = 0; i < 5 && !(await respond.isVisible()); i++) {
    await a.waitForTimeout(2000);
    if (!(await respond.isVisible())) await a2.getByRole("button", { name: "Ask again" }).click();
  }
  await a.screenshot({ path: `${SHOTS}/verify-banner.png` });
  await respond.click();
  await a.screenshot({ path: `${SHOTS}/verify-request.png` });
  await a.getByRole("button", { name: "Accept" }).click();
  await a.getByRole("list", { name: "Emoji to compare" }).waitFor();
  await a2.getByRole("list", { name: "Emoji to compare" }).waitFor();
  await a.screenshot({ path: `${SHOTS}/verify-emoji.png` });
  await a2.screenshot({ path: `${SHOTS}/verify-emoji-phone-dark.png` });
  await a2.getByRole("button", { name: "They match" }).click();
  await a.getByRole("button", { name: "They match" }).click();
  await a.getByText("verified each other").waitFor();
  await a.screenshot({ path: `${SHOTS}/verify-done.png` });
  await a.getByRole("button", { name: "Continue" }).click();
  // The account's devices, both vouched for now, and the question before signing one out.
  await a.getByRole("tab", { name: "Devices" }).click({ timeout: 15_000 });
  const vouched = a.getByRole("list", { name: "Verified devices" });
  await vouched.getByRole("listitem").first().waitFor({ timeout: 15_000 });
  await vouched.getByRole("checkbox", { name: "Select: smaltino web" }).check();
  await a.screenshot({ path: `${SHOTS}/devices.png`, fullPage: true });
  await a.getByRole("button", { name: "Close" }).click();
  await a2.close();

  // Starting a conversation: by name through the user directory, and a new room.
  await startNew(a, "Chat with someone");
  await a.getByLabel("Who do you want to talk to?").fill("grace");
  await a.getByRole("button", { name: grace.userId }).waitFor();
  await a.screenshot({ path: `${SHOTS}/new-chat-person.png` });
  await a.getByRole("button", { name: "Close" }).click();
  await startNew(a, "New room");
  await a.getByLabel("Room name").fill("Tile delivery");
  await a.getByLabel("Invite someone (optional)").fill(grace.userId);
  await a.getByRole("button", { name: grace.userId }).click();
  await a.screenshot({ path: `${SHOTS}/new-chat-room.png` });
  await a.getByRole("button", { name: "Close" }).click();

  await startNew(g, "Chat with someone");
  await g.getByLabel("Who do you want to talk to?").fill(grace.userId.replace(/^@[^:]+/, "@nobody"));
  await g.getByText("Nobody has that address.").waitFor();
  await g.screenshot({ path: `${SHOTS}/new-chat-phone-dark.png` });
  await g.getByRole("button", { name: "Close" }).click();

  // Inviting from inside a room, and the question asked before leaving one.
  // Both from the room's info.
  const aInfo = await roomInfo(a);
  await aInfo.getByRole("button", { name: "Invite", exact: true }).click();
  await a.getByLabel("Who do you want to invite?").fill("gra");
  await a.waitForTimeout(600);
  await a.screenshot({ path: `${SHOTS}/invite-desktop.png` });
  await a.getByRole("dialog").getByRole("button", { name: "Close" }).click();
  await aInfo.getByRole("button", { name: "Leave room" }).click();
  await a.getByRole("alertdialog").waitFor();
  await a.screenshot({ path: `${SHOTS}/leave-desktop.png` });
  await g.getByRole("navigation", { name: "Rooms" }).getByRole("button", { name: /^Mosaic workshop/ }).click();
  await (await roomInfo(g)).getByRole("button", { name: "Leave room" }).click();
  await g.getByRole("alertdialog").waitFor();
  await g.screenshot({ path: `${SHOTS}/leave-phone-dark.png` });

  // A second tab of the same browser is told that the session is in use.
  const tab = watched(await a.context().newPage());
  await tab.goto("/");
  await tab.getByRole("button", { name: "Use it here" }).waitFor();
  await tab.screenshot({ path: `${SHOTS}/elsewhere.png` });
  await tab.close();
  expect(found, "what axe found on the screens passed through").toEqual([]);
});

// Each theme (themes.ts), pictured: the room list beside a conversation at a desktop's width
// (theme-<name>-rooms), and a conversation at a device's width (theme-<name>-conversation), in
// light and dark where it has both, into .lab/design/shots/web. Only with SHOTS=1.
test("themes", async ({ browser }) => {
  test.skip(!process.env.SHOTS, "set SHOTS=1 to picture the themes");
  test.setTimeout(300_000);
  const run = runId();
  const ada = await register(`ada${run}`);
  const grace = await register(`grace${run}`);
  const adaToken = await apiToken(ada);
  await createEncryptedRoom(adaToken, "Kiln schedule", [grace]);
  await createEncryptedRoom(adaToken, "Mosaic workshop", [grace]);
  const a = await (await browser.newContext({ reducedMotion: "reduce", viewport: { width: 1200, height: 760 } })).newPage();
  const g = await (await browser.newContext({ reducedMotion: "reduce", viewport: { width: 390, height: 780 } })).newPage();
  await signIn(a, ada.name, ada.password);
  await signIn(g, grace.name, grace.password);
  await g.getByTitle("Show Invites").click();
  await g.getByRole("navigation", { name: "Rooms" }).getByRole("button", { name: /^Mosaic workshop/ }).click();
  await g.getByRole("button", { name: "Accept" }).click();
  await g.getByRole("textbox", { name: "Message" }).waitFor();
  await a.getByRole("navigation", { name: "Rooms" }).getByRole("button", { name: /^Mosaic workshop/ }).click();
  const say = async (page: Page, text: string, seen: string) => {
    await page.getByRole("textbox", { name: "Message" }).fill(text);
    await page.getByRole("textbox", { name: "Message" }).press("Enter");
    await a.getByRole("list", { name: "Messages" }).getByText(seen).first().waitFor();
    await g.getByRole("list", { name: "Messages" }).getByText(seen).first().waitFor();
  };
  await say(a, "The cobalt glass arrived this morning.", "The cobalt glass arrived");
  await say(g, "Wonderful. Is it the deep blue or the lighter one?", "Is it the deep blue");
  await say(a, "Deep blue. Prices are at https://example.org/glass", "Prices are at");
  await say(g, "**Then** we can finish the border this week 🎉", "we can finish the border");
  await g.getByRole("textbox", { name: "Message" }).pressSequentially("Could @ad");
  await g.getByRole("listbox", { name: "People to mention" }).getByRole("option").first().waitFor();
  await g.getByRole("textbox", { name: "Message" }).press("Enter");
  await g.getByRole("textbox", { name: "Message" }).pressSequentially("bring the grout?");
  await g.getByRole("textbox", { name: "Message" }).press("Enter");
  await a.getByRole("list", { name: "Messages" }).getByText("bring the grout?").waitFor();
  const shots = "../.lab/design/shots/web";
  type Look = [name: string, theme: string, accent: string, scheme: "light" | "dark"];
  const looks: Look[] = [
    ["smaltino-light", "smaltino", "gold", "light"],
    ["smaltino-dark", "smaltino", "gold", "dark"],
    ["smaltino-teal-light", "smaltino", "teal", "light"],
    ...THEMES.slice(1).flatMap((theme): Look[] =>
      theme.light
        ? [
            [`${theme.id}-light`, theme.id, "gold", "light"],
            [`${theme.id}-dark`, theme.id, "gold", "dark"],
          ]
        : [[theme.id, theme.id, "gold", "dark"]],
    ),
  ];
  const graceToken = await apiToken(grace);
  for (const [name, theme, accent, scheme] of looks) {
    // Chosen for each account as another device of it would, and shown as it arrives.
    for (const [page, token, user] of [[a, adaToken, ada.userId], [g, graceToken, grace.userId]] as const) {
      await page.emulateMedia({ colorScheme: scheme });
      await setAccountData(token, user, "net.oele.smaltino.theme", { theme, accent });
      if (theme !== "smaltino") await expect(page.locator("html")).toHaveAttribute("data-palette", theme);
      else if (accent !== "gold") await expect(page.locator("html")).toHaveAttribute("data-accent", accent);
      else await expect(page.locator("html")).not.toHaveAttribute("data-palette");
    }
    await a.waitForTimeout(600);
    await a.screenshot({ path: `${shots}/theme-${name}-rooms.png` });
    await g.waitForTimeout(600);
    await g.screenshot({ path: `${shots}/theme-${name}-conversation.png` });
  }
});
