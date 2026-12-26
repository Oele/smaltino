// A walk through the screens of a populated account. With SHOTS=1 it saves screenshots to
// .lab/shots/ so that whoever changes the interface (human or AI) can look at the result;
// with A11Y=1 it has each screen looked over for accessibility, and fails on what is found.
// Either way it takes the walk a second time with the text at twice its size, each screen of a
// device's width measured for what docs/STYLE.md asks there, and fails on what is found.
// Runs only when asked: SHOTS=1 pnpm exec playwright test screens
import AxeBuilder from "@axe-core/playwright";
import { type Browser, expect, type Page, test } from "@playwright/test";
import { THEMES } from "../src/themes";
import { apiToken, createEncryptedRoom, LAB, register, roomInfo, runId, setAccountData, setRoomAddress, startNew } from "./lab";

test.skip(!process.env.SHOTS && !process.env.A11Y, "set SHOTS=1 to render screenshots, A11Y=1 to look the screens over");

const SHOTS = "../.lab/shots";

async function submitSignIn(page: Page, name: string, password: string) {
  await page.goto("/");
  await page.getByLabel("Server").fill(LAB);
  await page.getByLabel("Username").fill(name);
  await page.getByLabel("Password").fill(password);
  await page.getByRole("button", { name: "Sign in" }).click();
}

async function signIn(page: Page, name: string, password: string) {
  await submitSignIn(page, name, password);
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
//
// The walk is taken twice, side by side: at the usual size of text, looked over by axe, and with
// the text at twice its size (an accessibility size, textSize.ts) in a device's width, each
// screen measured for what docs/STYLE.md's "Large text" asks there (`largeTextFaults`).
interface Walk {
  /** The walk with the text at twice its size, ... */
  large: boolean;
  /** ... which these pages have (a device's width; the desktop's only leads the way). */
  twice: Set<Page>;
  /** What was found on the screens passed through. */
  found: string[];
}
function watched(page: Page, walk: Walk): Page {
  const picture = page.screenshot.bind(page);
  page.screenshot = async (options) => {
    const path = String(options?.path ?? "");
    const screen = path.split("/").pop() ?? "";
    if (walk.large) {
      // (The desktop's window, at the usual size there, only leads the way.)
      if (!walk.twice.has(page)) return Buffer.alloc(0);
      for (const fault of await page.evaluate(largeTextFaults, { onPurpose: CUT_ON_PURPOSE, waiting: WAITING.join(", ") || ":not(*)" })) walk.found.push(`${screen}: ${fault}`);
    } else if (process.env.A11Y) {
      const { violations } = await new AxeBuilder({ page }).options({ rules: { "target-size": { enabled: true } } }).analyze();
      for (const v of violations) {
        // (With the element as it stood, cut short: what it was is half of what was wrong with it.)
        for (const n of v.nodes) walk.found.push(`${screen}: ${v.id} (${v.impact}) at ${n.target.join(" ")}: ${n.any.map((c) => c.message).join("; ") || v.help} | ${n.html.slice(0, 260)}`);
      }
    }
    // (At twice the size, beside the usual ones: 200-<screen>.png.)
    return process.env.SHOTS ? picture({ ...options, path: walk.large ? path.replace(/[^/]+$/, "200-$&") : path }) : Buffer.alloc(0);
  };
  return page;
}

/**
 * The page's text at twice the usual size from its start, 32 px at its root over what the page
 * itself sets there, as a zoom of the text alone puts it: the page is marked as at an
 * accessibility size of text (textSize.ts) as it starts.
 */
async function twiceTheText(page: Page): Promise<void> {
  await page.addInitScript(() => {
    // (Not an element: a published page's policy lets none in that it did not come with.)
    const twice = new CSSStyleSheet();
    twice.replaceSync(":root { font-size: 200% !important; }");
    document.adoptedStyleSheets.push(twice);
  });
}

/**
 * What is cut short on purpose at an accessibility size of text too (docs/STYLE.md, "Large
 * text"), which `largeTextFaults` lets be: everything else that is cut short there is a fault.
 */
const CUT_ON_PURPOSE = [
  // A preview of what was said keeps three lines: a room's last message, a thread in the room's
  // threads and under its message, the message a reply quotes (in the message, and over the box
  // while the answer is written), a pinned message, in the list and in the bar over the conversation.
  ".list-row.preview .list-row-supporting",
  ".thread-under .muted",
  ".quote-text",
  ".pinned-words",
  ".pin-preview-text",
  ".drafting-words span",
  // Link previews and a room's topic in its preview keep the limits they have.
  ".link-card-words strong",
  ".link-card-about",
  ".room-seen-topic",
  // The titles of the bars keep their line: a side panel's, the account's name in the list's, the
  // name over a picture looked at of who sent it, and the room's name in the bar over its conversation,
  // which is one row there (the owner's choice, 2026-12-11).
  ".side-head h3",
  "button.me",
  ".me-name",
  ".viewer-back span",
  ".viewer-from strong",
  ".room > header h2",
  ".room > header .title-button",
].join(", ");

/**
 * Clicks the button `name` of the bar over the conversation; at an accessibility size of text,
 * where the bar is one row and holds its buttons in its "More" (RoomView.tsx), the menu's item.
 */
async function barButton(page: Page, name: string): Promise<void> {
  const header = page.locator(".room > header");
  const button = header.getByRole("button", { name, exact: true });
  if (await button.isVisible()) return button.click();
  await header.getByRole("button", { name: "More", exact: true }).click();
  await page.getByRole("menu", { name: "More" }).getByRole("menuitem", { name, exact: true }).click();
}

/**
 * What waits on a choice of design at an accessibility size of text, which `largeTextFaults`
 * passes over until it is made: nothing, now. (A dialog's title beside its × waited here, until it
 * went under the × where it does not fit beside it whole.)
 */
const WAITING: string[] = [];

/**
 * At an accessibility size of text, what a screen does that docs/STYLE.md's "Large text" says it
 * should not, measured in the page as it stands (run in it: nothing from outside):
 *
 * - A word broken over two lines that would have fitted, by itself, between where its words
 *   begin and the far edge of what it stands in (its dialog, menu or side panel, the list of
 *   rooms, the conversation, or else the window): whatever stands beside it at the end, or a
 *   share of the width, left it too little room. (What stands before its words, a row's picture
 *   or drawing, stays beside them.) A word is what lies between where a line may break: spaces,
 *   hyphens, dashes, slashes and emoji.
 * - The page scrolling sideways; or something reaching sideways past the edge of what holds
 *   it: the nearest that scrolls or cuts off sideways, or else what it stands in (the same, or
 *   the window). What scrolls sideways (a row of tabs) may hold more than its width; what is
 *   cut off is a fault, but for a picture, or what is cut short on purpose or ends in an
 *   ellipsis (told of as words cut short).
 * - Words cut short, with an ellipsis or without, or lines held to a number of them (a clamp),
 *   where wrapped they would be whole: but for what is cut short on purpose (`onPurpose`).
 * - A row's words that lie under what stands at the row's end, or right up against it.
 *
 * What is in `waiting` is passed over.
 */
function largeTextFaults({ onPurpose, waiting }: { onPurpose: string; waiting: string }): string[] {
  const faults: string[] = [];
  const named = (e: Element) => {
    const classes = typeof e.className === "string" ? e.className.trim().split(/\s+/).filter(Boolean).slice(0, 3) : [];
    return [e.tagName.toLowerCase(), ...classes].join(".");
  };
  const said = (e: Element) => (e.textContent ?? "").replace(/\s+/g, " ").trim().slice(0, 40);
  const shown = (e: Element) => e.checkVisibility({ visibilityProperty: true, opacityProperty: true });
  const window = new DOMRect(0, 0, document.documentElement.clientWidth, innerHeight);
  // What a thing stands in, whose edges it keeps within: a modal dialog, a menu that floats or
  // anything that stands fixed is in the window wherever it is in the document.
  const FRAMES = 'dialog, [role="dialog"], [role="alertdialog"], [role="menu"], [role="listbox"], aside, nav, main';
  // (A message's words are within its bubble, and a quote's within the quote, which are as wide
  // as they may be where they wrap.)
  const WORDS_IN = `${FRAMES}, .speech, .quote`;
  // (While a modal dialog is open, what is in it: what lies under its scrim is measured elsewhere.)
  const modals = [...document.querySelectorAll("dialog:modal")];
  const looked = (e: Element) => (modals.length === 0 || modals.some((modal) => modal.contains(e))) && !e.closest(waiting);
  // (One that is no box of its own, `display: contents`, is passed over.)
  const frameOf = (e: Element, frames = FRAMES): Element | null => {
    if (getComputedStyle(e).position === "fixed" || e.matches("dialog:modal, :popover-open")) return null;
    let frame = e.parentElement?.closest(frames) ?? null;
    while (frame && getComputedStyle(frame).display === "contents") frame = frame.parentElement?.closest(frames) ?? null;
    return frame;
  };
  const edges = (frame: Element | null) => (frame ? frame.getBoundingClientRect() : window);
  /** Where the inside of `e` (within its padding) begins and ends, sideways. */
  const inside = (e: Element) => {
    const r = e.getBoundingClientRect();
    const style = getComputedStyle(e);
    const start = r.left + e.clientLeft + parseFloat(style.paddingLeft);
    return { start, end: r.left + e.clientLeft + e.clientWidth - parseFloat(style.paddingRight) };
  };

  if (document.documentElement.scrollWidth > document.documentElement.clientWidth + 1) {
    faults.push(`the page scrolls sideways (${document.documentElement.scrollWidth} of ${document.documentElement.clientWidth} px)`);
  }

  // Each thing within what holds it sideways: the nearest that scrolls or cuts off sideways, or
  // else its frame. (Where that is something that scrolls sideways, it reaches past it on purpose;
  // where it cuts off, what reaches past it is cut off: a fault but in a picture, or where the
  // cut is on purpose or ends in an ellipsis, which is told of below.)
  const past = new Set<Element>();
  for (const e of document.body.querySelectorAll("*")) {
    if (!looked(e) || [...past].some((out) => out.contains(e)) || !shown(e)) continue;
    const r = e.getBoundingClientRect();
    if (r.width < 2 || r.height < 2) continue;
    const frame = frameOf(e);
    let holder: Element | null = null;
    for (let up = e.parentElement; up && up !== frame && up !== document.body; up = up.parentElement) {
      if (getComputedStyle(up).overflowX !== "visible" && getComputedStyle(up).display !== "contents") {
        holder = up;
        break;
      }
    }
    const edge = holder ? holder.getBoundingClientRect() : edges(frame);
    const over = Math.max(edge.left - r.left, r.right - edge.right);
    if (over <= 1) continue;
    if (holder) {
      const held = getComputedStyle(holder);
      if (["auto", "scroll"].includes(held.overflowX) || held.textOverflow === "ellipsis" || holder.closest(onPurpose)) continue;
      if (e.matches("img, video, canvas, picture, svg, svg *")) continue;
      past.add(e);
      faults.push(`${named(e)} "${said(e)}" cut off at the edge of ${named(holder)} by ${Math.round(over)} px`);
      continue;
    }
    past.add(e);
    faults.push(`${named(e)} "${said(e)}" past the edge of ${frame ? named(frame) : "the window"} by ${Math.round(over)} px`);
  }

  const probe = document.createElement("span");
  probe.style.cssText = "position: fixed; top: 0; left: 0; visibility: hidden; white-space: pre;";
  document.body.append(probe);
  const wide = (word: string, style: CSSStyleDeclaration) => {
    probe.style.font = style.font;
    probe.style.letterSpacing = style.letterSpacing;
    probe.style.textTransform = style.textTransform;
    probe.textContent = word;
    return probe.getBoundingClientRect().width;
  };
  const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
  for (let node = walker.nextNode(); node; node = walker.nextNode()) {
    const parent = node.parentElement;
    if (!parent || parent === probe || !looked(parent) || !shown(parent)) continue;
    const box = parent.getBoundingClientRect();
    if (box.width < 2 || box.height < 2) continue;
    const style = getComputedStyle(parent);
    for (const word of (node.textContent ?? "").matchAll(/[^\s\-\u2010-\u2014/\p{Extended_Pictographic}\u200d\ufe0f]+/gu)) {
      const range = document.createRange();
      range.setStart(node, word.index);
      range.setEnd(node, word.index + word[0].length);
      const lines = new Set([...range.getClientRects()].filter((line) => line.width > 0).map((line) => Math.round(line.bottom)));
      if (lines.size < 2) continue;
      // From where its words begin (in the box their lines are laid out in) to the frame's far edge,
      // less what keeps the boxes between from it at that end (their padding, border and margin):
      // that is drawn as it is, where what stands beside the words may move.
      let block = parent;
      while (block.parentElement && getComputedStyle(block).display === "inline") block = block.parentElement;
      const frame = frameOf(parent, WORDS_IN);
      let end = frame ? inside(frame).end : window.width;
      for (let up: Element | null = block; up && up !== frame && up !== document.body; up = up.parentElement) {
        const kept = getComputedStyle(up);
        end -= parseFloat(kept.paddingRight) + parseFloat(kept.borderRightWidth) + Math.max(0, parseFloat(kept.marginRight));
      }
      const room = end - inside(block).start;
      // (And what stands before it in its own box on its line, where nothing between may break: a
      // mention's picture in its pill.)
      let lead = 0;
      if (word.index === 0 && style.display === "inline") {
        const own = parent.getClientRects()[0];
        const first = [...range.getClientRects()].find((line) => line.width > 0);
        if (own && first && Math.abs(own.top - first.top) < first.height / 2) lead = first.left - own.left;
      }
      const needs = wide(word[0], style) + lead;
      if (needs <= room) faults.push(`"${word[0]}" broken in ${named(parent)} (${Math.round(needs)} px, ${Math.round(room)} to the edge of ${frame ? named(frame) : "the window"})`);
    }
  }
  probe.remove();

  for (const e of document.body.querySelectorAll("*")) {
    if (!looked(e) || e.closest(onPurpose) || !shown(e)) continue;
    const box = e.getBoundingClientRect();
    if (box.width < 2 || box.height < 2) continue;
    const style = getComputedStyle(e);
    if (style.webkitLineClamp !== "none" && style.webkitLineClamp !== "" && e.scrollHeight > e.clientHeight + 1) {
      faults.push(`${named(e)} "${said(e)}" held to ${style.webkitLineClamp} lines`);
      continue;
    }
    if (style.overflowX === "visible" || e.matches("input, textarea, select")) continue;
    // Its own words, where they reach past its edge (as far as its padding).
    const { start, end } = inside(e);
    for (const node of e.childNodes) {
      if (node.nodeType !== Node.TEXT_NODE || !node.textContent?.trim()) continue;
      const range = document.createRange();
      range.selectNodeContents(node);
      const words = range.getBoundingClientRect();
      if (words.width > 0 && (words.right > end + 1 || words.left < start - 1)) {
        faults.push(`${named(e)} "${said(e)}" cut short${style.textOverflow === "ellipsis" ? " (…)" : ""}`);
        break;
      }
    }
  }

  // Pictures of people and rooms are round, however little room the words beside them leave.
  for (const picture of document.body.querySelectorAll<HTMLElement>(".avatar")) {
    if (!looked(picture) || !shown(picture)) continue;
    if (Math.abs(picture.offsetWidth - picture.offsetHeight) > 1) faults.push(`${named(picture)} ${picture.offsetWidth} by ${picture.offsetHeight}, not round`);
  }

  // Words on more than one line stand clear of each other.
  for (const words of document.body.querySelectorAll<HTMLElement>("h1, h2, h3, h4, p, label, button")) {
    if (!looked(words) || !shown(words) || !words.textContent?.trim()) continue;
    const { fontSize, lineHeight } = getComputedStyle(words);
    const line = parseFloat(lineHeight), letters = parseFloat(fontSize);
    if (line < letters * 1.1 && words.clientHeight > line * 1.8 && words.children.length === 0) faults.push(`${named(words)} "${said(words)}": lines of ${line} px for letters of ${letters}`);
  }

  // A row's words beside what stands at its end, not under it.
  for (const row of document.body.querySelectorAll(".list-row")) {
    const at = row.querySelector(":scope > :is(.list-row-chevron, .list-row-control, .list-row-switch, .list-row-meta)");
    if (!at || !looked(row) || !shown(at)) continue;
    const end = at.getBoundingClientRect();
    if (end.width < 2) continue;
    for (const words of row.querySelectorAll(":is(.list-row-headline, .list-row-supporting)")) {
      if (at.contains(words) || !shown(words)) continue;
      const range = document.createRange();
      range.selectNodeContents(words);
      const under = [...range.getClientRects()].find(
        (line) => line.width > 0 && line.bottom > end.top + 1 && line.top < end.bottom - 1 && line.right > end.left + 1 && line.left < end.right - 1,
      );
      // (Touching it is one with it to the eye: 4 px at least.)
      const near = [...range.getClientRects()].find(
        (line) => line.width > 0 && line.bottom > end.top + 1 && line.top < end.bottom - 1 && line.left < end.left && line.right > end.left - 4,
      );
      if (under ?? near) faults.push(`${named(words)} "${said(words)}" ${under ? "under" : "against"} the ${named(at)} at its row's end`);
    }
  }
  return faults;
}

test("screenshots", async ({ browser }) => {
  // Looking each screen over takes its time.
  if (process.env.A11Y) test.setTimeout(300_000);
  await screens(browser, false);
});

// At twice the usual size of text, each screen of a device's width measured as `largeTextFaults`
// says. (Not a desktop's: its layout goes by the window's width in the page's own size of text
// (styles.css, `container: window`), so that at twice the text a window of 1200 is laid out as
// one of 600 is at the usual size, one pane at a time, as a device's is.)
test("screenshots at 200 % text", async ({ browser }) => {
  test.setTimeout(300_000);
  await screens(browser, true);
});

// In the usual walk the member on the narrow screen cannot add packs. Here the owner
// opens the same preview at every size and can cancel before anything is uploaded.
for (const [screen, large] of [["desktop", false], ["narrow", false], ["narrow", true]] as const) {
  test(`emoji ZIP preview on a ${screen} screen${large ? " at 200 % text" : ""}`, async ({ page }) => {
    const desktop = screen === "desktop";
    const walk: Walk = { large, twice: new Set([page]), found: [] };
    await page.setViewportSize(desktop ? { width: 1200, height: 760 } : { width: 390, height: large ? 1100 : 780 });
    await page.emulateMedia({ reducedMotion: "reduce", colorScheme: desktop ? "light" : "dark" });
    if (large) await twiceTheText(page);
    watched(page, walk);
    const owner = await register(`potter${runId()}`);
    await createEncryptedRoom(await apiToken(owner), "Workshop", []);
    await signIn(page, owner.name, owner.password);
    if (large) await expect(page.locator("html")).toHaveAttribute("data-large-text");
    await page.getByRole("navigation", { name: "Rooms" }).getByRole("button", { name: /^Workshop/ }).click();
    await page.getByRole("button", { name: "Emoji", exact: true }).click();
    await page.getByRole("button", { name: "Add emoji", exact: true }).click();
    const open = page.getByRole("button", { name: "Import ZIP" });
    await expect(open).toBeVisible();
    await page.screenshot({ path: `${SHOTS}/add-emoji-${screen}.png` });
    await open.click();
    const dialog = page.getByRole("dialog", { name: "Import ZIP" });
    await expect(dialog.getByLabel("ZIP file")).toBeVisible();
    await page.screenshot({ path: `${SHOTS}/choose-emoji-zip-${screen}.png` });
    await dialog.getByLabel("ZIP file").setInputFiles("../tests/fixtures/emoji.zip");
    await expect(dialog.getByRole("button", { name: "Import", exact: true })).toBeEnabled();
    await expect(dialog.getByRole("listitem")).toHaveCount(2);
    await page.screenshot({ path: `${SHOTS}/emoji-zip-${screen}.png` });
    await dialog.getByRole("button", { name: "Cancel" }).click();
    await expect(dialog).toHaveCount(0);
    expect(walk.found).toEqual([]);
  });
}

async function screens(browser: Browser, large: boolean) {
  const walk: Walk = { large, twice: new Set(), found: [] };
  // At twice the size of text, the device's: there words run out of room first. (A desktop's
  // window is not measured there: see "screenshots at 200 % text".)
  const opened = async (page: Page, device: boolean) => {
    if (large && device) {
      await twiceTheText(page);
      walk.twice.add(page);
    }
    return watched(page, walk);
  };
  const run = runId();
  const ada = await register(`ada${run}`);
  const grace = await register(`grace${run}`);
  const adaToken = await apiToken(ada);
  const mosaic = await createEncryptedRoom(adaToken, "Mosaic workshop", [grace]);
  await createEncryptedRoom(adaToken, "Kiln schedule", [grace]);
  // An address it goes by, under its name in its info.
  await setRoomAddress(adaToken, ada.userId, mosaic, `mosaic${run}`);

  const a = await opened(await (await browser.newContext({ reducedMotion: "reduce", viewport: { width: 1200, height: 760 } })).newPage(), false);
  // (At twice the size of text a device's window is taller than most: the message box, which
  // grows with the text, and the room's bar, until it was one row there, left the conversation
  // between them too little room to click in. Its width is a device's, as it is that which words
  // run out of.)
  const device = { width: 390, height: large ? 1100 : 780 };
  const g = await opened(await (await browser.newContext({ reducedMotion: "reduce", viewport: device, colorScheme: "dark" })).newPage(), true);
  await a.goto("/");
  // The form once it is there: before, the page is still starting (no heading yet), and axe
  // looked at that instead on a busy machine (2026-11-28).
  await a.getByLabel("Server").waitFor();
  await a.screenshot({ path: `${SHOTS}/login.png` });
  await signIn(a, ada.name, ada.password);
  await signIn(g, grace.name, grace.password);
  if (large) await expect(g.locator("html")).toHaveAttribute("data-large-text", "");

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
  await g.getByRole("button", { name: "Accept", exact: true }).click();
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
  // On the device, under the pointer, the actions of one's own message, the most there are:
  // over it, as many to a line as fit. (A click on the middle of the answer went to what it
  // quotes, the message it answers, which the conversation then scrolled to: what was pictured
  // was whichever message's actions lay under the pointer by then, Grace's own at times, which
  // at twice the size of text reached past the conversation's start.)
  const own = line(g, "Then we can finish the border");
  await own.locator(".text").hover();
  await expect(own.getByRole("group", { name: "Message actions" })).toBeVisible();
  await g.screenshot({ path: `${SHOTS}/actions-phone-dark.png` });

  // The moderator and the writer can both give a reason. Keep the message for the walk.
  for (const [page, name] of [[a, "desktop"], [g, "phone-dark"]] as const) {
    const message = line(page, "Then we can finish the border");
    await message.locator(".text").hover();
    await message.getByRole("button", { name: "Delete", exact: true }).click();
    const deleting = page.getByRole("alertdialog", { name: "Delete this message?" });
    await deleting.getByLabel("Reason (optional)").fill("The glass will arrive next week");
    await expect(deleting.getByText("Others in the room can see the reason.")).toBeVisible();
    await page.screenshot({ path: `${SHOTS}/delete-reason-${name}.png` });
    await deleting.getByRole("button", { name: "Cancel" }).click();
    await expect(deleting).toHaveCount(0);
  }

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
  await g.getByRole("button", { name: "Stop recording" }).click();
  // Stopped, it can be listened to there, and is sent or deleted.
  await g.locator(".composer .recorded").waitFor();
  await g.screenshot({ path: `${SHOTS}/recorded.png`, clip: (await g.locator(".composer").boundingBox())! });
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
  // (On the device, in the line under the room's name: which is left out of the bar at twice the
  // size of text, so there only come.)
  await g.getByText(/Cobalt, grout/).waitFor({ state: large ? "attached" : "visible" });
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

  // Lists of the user's own conversations, one with a long name: a new one, the chips with it
  // shown and nothing in it, what can be done with it, its page, and a conversation's lists.
  // Gone again at the end.
  const lists = g.getByRole("group", { name: "Conversation filters", exact: true });
  await lists.getByRole("button", { name: "New list", exact: true }).click();
  const list = g.getByRole("dialog", { name: "New list" });
  await list.getByLabel("Name of the list").fill("Wheel throwing on Thursday evenings");
  await list.getByRole("checkbox", { name: "Mosaic workshop" }).waitFor();
  await g.screenshot({ path: `${SHOTS}/new-list-phone-dark.png` });
  await list.getByRole("button", { name: "Make list" }).click();
  await g.getByText("Nothing in this list yet.").waitFor();
  await g.screenshot({ path: `${SHOTS}/empty-list-phone-dark.png` });
  await g.getByRole("button", { name: "Choose conversations" }).click();
  const filling = g.getByRole("dialog", { name: "Edit list" });
  await filling.getByRole("checkbox", { name: "Mosaic workshop" }).check();
  await g.screenshot({ path: `${SHOTS}/edit-list-phone-dark.png` });
  await filling.getByRole("button", { name: "Save" }).click();
  const inList = g.getByRole("navigation", { name: "Rooms" }).getByRole("button", { name: /^Mosaic workshop/ });
  await inList.waitFor();
  await g.screenshot({ path: `${SHOTS}/own-list-phone-dark.png` });
  await inList.click({ button: "right" });
  await g.getByRole("menuitem", { name: "Lists…" }).click();
  await g.getByRole("dialog", { name: "Lists with Mosaic workshop" }).getByText("1 conversation", { exact: true }).waitFor();
  await g.screenshot({ path: `${SHOTS}/room-lists-phone-dark.png` });
  await g.getByRole("dialog", { name: "Lists with Mosaic workshop" }).getByRole("button", { name: "Done" }).click();
  await g.getByRole("button", { name: /^More about the list/ }).click();
  await g.getByRole("menuitem", { name: "Move right" }).waitFor();
  await g.screenshot({ path: `${SHOTS}/list-menu-phone-dark.png` });
  await g.getByRole("menuitem", { name: "Delete list" }).click();
  const goodbye = g.getByRole("alertdialog", { name: /^Delete the list/ }).or(g.getByRole("dialog", { name: /^Delete the list/ }));
  await goodbye.getByRole("button", { name: "Delete", exact: true }).waitFor();
  await g.screenshot({ path: `${SHOTS}/delete-list-phone-dark.png` });
  await goodbye.getByRole("button", { name: "Delete", exact: true }).click();
  await lists.getByRole("button", { name: /^Wheel throwing/ }).waitFor({ state: "detached" });

  // At an accessibility size of text (textSize.ts: the page's text at 1.45 times the usual or
  // more; here twice, as the browser's own size of text would have it): what the design holds
  // to a line or two wraps rather than being cut short, a room's last message keeps three lines,
  // the bar over a conversation is one row, and the settings keep their words whole within the
  // dialog (docs/STYLE.md). (In the walk at the usual size: the one at twice
  // it measures each of its screens for these on its own.)
  if (!large) {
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
    // The bar over it one row, no higher than at the usual size: the name on one line, nothing
    // under it, the bar's buttons in its "More".
    expect((await g.locator(".room > header").boundingBox())!.height, "the bar one row").toBeLessThanOrEqual(65);
    await expect(g.locator(".room > header .room-about")).toBeHidden();
    await expect(g.locator(".room > header").getByRole("button", { name: "More", exact: true })).toBeVisible();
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
    // that would fit between where its words begin and the dialog's edge, nothing is cut short
    // (`largeTextFaults`), and a chip is chosen as a segment was.
    await g.getByTitle("Account", { exact: true }).click();
    await g.getByRole("tab", { name: "Settings" }).click();
    const account = g.getByRole("dialog");
    await expect(account.locator(".loading, .loading-rows")).toHaveCount(0);
    const appearance = account.getByRole("radiogroup", { name: "Appearance" });
    await appearance.waitFor();
    // (As each screen of the walk at that size is measured; the dialog's title too.)
    const laidOut = await g.evaluate(largeTextFaults, { onPurpose: CUT_ON_PURPOSE, waiting: ":not(*)" });
    expect(laidOut, "no word broken that fits, nothing past the dialog's edge, nothing cut short").toEqual([]);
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
  }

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
  // (What is pinned is asked again as something happens in the room: Grace has it since the poll.
  // At twice the size of text the bar's "More" holds it, with the bar's other buttons.)
  if (large) {
    await g.locator(".room > header").getByRole("button", { name: "More", exact: true }).click();
    await g.getByRole("menu", { name: "More" }).getByRole("menuitem", { name: "1 pinned message" }).waitFor();
    await g.screenshot({ path: `${SHOTS}/room-more-phone-dark.png` });
    await g.keyboard.press("Escape");
    await g.getByRole("menu", { name: "More" }).waitFor({ state: "detached" });
  }
  await barButton(g, "1 pinned message");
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
  await a.getByRole("complementary", { name: "Room info" }).getByRole("button", { name: /^Security & privacy/ }).click();
  await a.getByRole("complementary", { name: "Security & privacy" }).waitFor();
  await a.screenshot({ path: `${SHOTS}/room-settings-desktop.png` });
  await a.getByRole("button", { name: "Back to the room info" }).click();
  await a.getByRole("complementary", { name: "Room info" }).getByRole("button", { name: /^Roles & permissions/ }).click();
  await a.getByRole("complementary", { name: "Roles & permissions" }).waitFor();
  await a.screenshot({ path: `${SHOTS}/room-roles-desktop.png` });
  await a.getByRole("complementary", { name: "Roles & permissions" }).getByRole("button", { name: "Close" }).click();

  // The picture, the search and someone's details, at both sizes.
  await both(async (page, name) => {
    const other = page === a ? grace.name : "Ada Mosaic";
    await page.getByRole("button", { name: "Show picture: The sheets, unpacked" }).click();
    const viewer = page.getByRole("dialog", { name: /The sheets, unpacked/ });
    await viewer.locator("img").first().waitFor();
    await page.screenshot({ path: `${SHOTS}/viewer-${name}.png` });
    await page.keyboard.press("Escape");
    await viewer.waitFor({ state: "detached" });

    await barButton(page, "Search");
    const search = page.getByRole("complementary", { name: "Search" });
    await search.getByRole("searchbox").fill("cobalt");
    await search.getByRole("list", { name: "Results" }).getByRole("listitem").first().waitFor();
    await page.screenshot({ path: `${SHOTS}/search-${name}.png` });
    await search.getByRole("button", { name: "Close" }).click();

    // With the pointer on a sender's name, at either size, the actions of its message come up
    // clear of the name, which takes the click: in a device's width they lay over it (over the
    // top end of the ground, under the name), and the click met them.
    const named = page.getByRole("list", { name: "Messages" }).getByRole("listitem").filter({ has: page.getByRole("button", { name: `About ${other}` }) }).first();
    const sender = named.getByRole("button", { name: `About ${other}` });
    await sender.hover();
    const actions = named.getByRole("group", { name: "Message actions" });
    await actions.waitFor();
    const [box, bar] = await Promise.all([sender.boundingBox(), actions.boundingBox()]);
    const clear = bar!.x >= box!.x + box!.width - 1 || bar!.x + bar!.width <= box!.x + 1 || bar!.y >= box!.y + box!.height - 1 || bar!.y + bar!.height <= box!.y + 1;
    expect(clear, `the actions (${JSON.stringify(bar)}) clear of the name (${JSON.stringify(box)})`).toBe(true);
    await sender.click();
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
  const a2 = await opened(await (await browser.newContext({ reducedMotion: "reduce", viewport: device, colorScheme: "dark" })).newPage(), true);
  await submitSignIn(a2, ada.name, ada.password);
  await a2.getByLabel("Recovery key").waitFor();
  await a2.screenshot({ path: `${SHOTS}/security-confirm-phone-dark.png` });
  await a2.getByRole("button", { name: "Can't confirm?" }).click();
  await a2.getByRole("button", { name: "Continue without confirming" }).click();
  await a2.getByRole("navigation", { name: "Rooms" }).waitFor();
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
  await a.getByRole("button", { name: "Accept", exact: true }).click();
  await a.getByRole("list", { name: "Emoji to compare" }).waitFor();
  await a2.getByRole("list", { name: "Emoji to compare" }).waitFor();
  await a.screenshot({ path: `${SHOTS}/verify-emoji.png` });
  await a2.screenshot({ path: `${SHOTS}/verify-emoji-phone-dark.png` });
  await a2.getByRole("button", { name: "They match" }).click();
  await a.getByRole("button", { name: "They match" }).click();
  await a.getByText("verified each other").waitFor();
  await a.screenshot({ path: `${SHOTS}/verify-done.png` });
  await a.getByRole("button", { name: "Continue" }).click();
  // The account's devices, both vouched for now, and the question before signing one out. (The
  // dialog, opened to answer the request, went with it.)
  await a.getByRole("dialog").waitFor({ state: "detached" });
  await a.locator("button.me").click();
  await a.getByRole("tab", { name: "Devices" }).click({ timeout: 15_000 });
  const vouched = a.getByRole("list", { name: "Verified devices" });
  await vouched.getByRole("listitem").first().waitFor({ timeout: 15_000 });
  await vouched.getByRole("checkbox", { name: "Select: Smaltino web" }).check();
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
  // A public one, with the address proposed from its name.
  await a.getByRole("checkbox", { name: "Public room" }).check();
  await a.getByLabel("Address", { exact: true }).waitFor();
  await a.screenshot({ path: `${SHOTS}/new-chat-room-public.png` });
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
  const tab = await opened(await a.context().newPage(), false);
  await tab.goto("/");
  await tab.getByRole("button", { name: "Use it here" }).waitFor();
  await tab.screenshot({ path: `${SHOTS}/elsewhere.png` });
  await tab.close();
  expect(walk.found, large ? "what was found at twice the size of text" : "what axe found on the screens passed through").toEqual([]);
}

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
  await g.getByRole("button", { name: "Accept", exact: true }).click();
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
