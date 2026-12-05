// Not a test of what the app should do, but of what it must never do, whatever is done to
// it: someone signs in and then touches things at random (buttons, tabs, boxes to write
// in, Escape, Enter, Tab) a few hundred times. It fails when a script error goes
// uncaught, when the page falls back on its "Something went wrong", when nothing on the
// page can be touched any more, or when the Tab key stops moving through the page.
//
// Runs only when asked: FUZZ=400 pnpm exec playwright test fuzz    (the number of touches)
// A run says its seed; FUZZ_SEED=... does the same touches again, as far as the server's
// timing allows. scripts/fuzz.sh runs it, and the nightly soak does through that.
import { expect, type Page, test } from "@playwright/test";
import { apiToken, createEncryptedRoom, createPublicRoom, LAB, register, runId, sendRaw, startNew } from "./lab";

const TOUCHES = Number(process.env.FUZZ ?? 0);
test.skip(!TOUCHES, "set FUZZ to a number of touches");

/** A random number generator that gives the same numbers for the same seed (mulberry32). */
function seeded(seed: number): () => number {
  let a = seed >>> 0;
  return () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = a;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

/** What may be touched: anything a person can press or write in, that is in view. */
const TOUCHABLE = 'button, [role="tab"], [role="menuitem"], [role="menuitemradio"], [role="option"], input:not([type="file"]), textarea, select, summary';

/**
 * What is left alone, by what it is called: the ways out of the account (the run would go
 * on at the sign-in form, where there is little to find) and out of the lab's rooms.
 */
const LEFT_ALONE = /sign out|sign-out|log out|deactivate|delete (the |my )?account|^leave|forget/i;

/** Marks one touchable thing at random and says what it is; nothing if there is none. */
async function mark(page: Page, pick: number): Promise<string | undefined> {
  return page.evaluate(
    ([selector, leftAlone, pick]) => {
      document.querySelectorAll("[data-fuzz]").forEach((el) => el.removeAttribute("data-fuzz"));
      const spared = new RegExp(leftAlone as string, "i");
      const name = (el: Element) => (el.getAttribute("aria-label") || el.getAttribute("title") || (el as HTMLElement).innerText || el.getAttribute("placeholder") || el.tagName).trim().slice(0, 60);
      const seen = [...document.querySelectorAll<HTMLElement>(selector as string)].filter((el) => {
        if ((el as HTMLButtonElement).disabled || el.getAttribute("aria-disabled") === "true") return false;
        const box = el.getBoundingClientRect();
        if (box.width < 2 || box.height < 2 || box.bottom < 0 || box.top > innerHeight || box.right < 0 || box.left > innerWidth) return false;
        const style = getComputedStyle(el);
        if (style.visibility === "hidden" || style.display === "none") return false;
        // On top there, not under a dialog or a picker.
        const top = document.elementFromPoint(box.left + box.width / 2, box.top + box.height / 2);
        if (!top || !(el === top || el.contains(top) || top.contains(el))) return false;
        return !spared.test(name(el));
      });
      if (seen.length === 0) return undefined;
      const el = seen[Math.floor((pick as number) * seen.length)]!;
      el.setAttribute("data-fuzz", "1");
      return `${el.tagName.toLowerCase()}${el.getAttribute("role") ? `[${el.getAttribute("role")}]` : ""} “${name(el)}”`;
    },
    [TOUCHABLE, LEFT_ALONE.source, pick] as const,
  );
}

const WORDS = ["", "a", "kiln", "@", "/", "/me waves", ":)", "https://example.org/x?y=1&z=2", "**bold** `code`", "ünïcödé 🎉", "x".repeat(300), "line\nbreak", "<b>not html</b>", "> quote", "   "];

test("touched at random, the app neither breaks nor locks up", async ({ browser }) => {
  test.setTimeout(120_000 + TOUCHES * 1500);
  const seed = Number(process.env.FUZZ_SEED ?? Date.now() % 1_000_000_000);
  const random = seeded(seed);
  console.log(`fuzz: seed ${seed}, ${TOUCHES} touches`);

  // An account with something in it: two conversations with things said, one of them public.
  const run = runId();
  const ann = await register(`fuzza${run}`);
  const ben = await register(`fuzzb${run}`);
  const token = await apiToken(ben);
  const server = ben.userId.split(":").slice(1).join(":");
  const open = await createPublicRoom(token, `Fuzz ${run}`, `fuzz-${run}`, "Anything goes");
  for (let n = 1; n <= 12; n++) await sendRaw(token, open, { msgtype: "m.text", body: `said ${n}` });
  await createEncryptedRoom(token, `Quiet ${run}`, [ann]);

  const page = await (await browser.newContext({ viewport: random() < 0.5 ? { width: 1200, height: 760 } : { width: 390, height: 780 } })).newPage();
  const errors: string[] = [];
  page.on("pageerror", (error) => errors.push(`${error.name}: ${error.message}`));
  page.on("dialog", (dialog) => void dialog.dismiss().catch(() => undefined));
  // Nothing leaves the lab: a link that would open another site opens nothing.
  await page.context().route(/^https?:\/\/(?!localhost|127\.0\.0\.1)/, (route) => route.abort());
  await page.context().on("page", (other) => void other.close().catch(() => undefined));

  await page.goto("/");
  await page.getByLabel("Server").fill(LAB);
  await page.getByLabel("Username").fill(ann.name);
  await page.getByLabel("Password").fill(ann.password);
  await page.getByRole("button", { name: "Sign in" }).click();
  await page.getByRole("navigation", { name: "Rooms" }).waitFor();
  await startNew(page, "Join a room");
  await page.getByLabel("Room name or address").fill(`#fuzz-${run}:${server}`);
  await page.getByRole("button", { name: `Join #fuzz-${run}:${server}` }).click();
  await page.getByRole("textbox", { name: "Message" }).waitFor();

  const done: string[] = [];
  const say = (what: string) => {
    done.push(what);
    if (done.length > 40) done.shift();
  };
  const told = () => `seed ${seed}; the last touches:\n${done.join("\n")}`;

  for (let n = 1; n <= TOUCHES; n++) {
    const kind = random();
    if (kind < 0.7) {
      const what = await mark(page, random());
      if (what) {
        say(`${n}: click ${what}`);
        // Gone or covered by the time it is clicked: that is the page moving on, no fault.
        await page.locator('[data-fuzz="1"]').first().click({ timeout: 1000 }).catch(() => undefined);
      } else {
        say(`${n}: nothing to click`);
      }
    } else if (kind < 0.82) {
      const text = WORDS[Math.floor(random() * WORDS.length)]!;
      say(`${n}: type ${JSON.stringify(text.slice(0, 30))}`);
      await page.keyboard.insertText(text).catch(() => undefined);
    } else if (kind < 0.88) {
      say(`${n}: Enter`);
      await page.keyboard.press("Enter").catch(() => undefined);
    } else if (kind < 0.96) {
      say(`${n}: Escape`);
      await page.keyboard.press("Escape").catch(() => undefined);
    } else {
      say(`${n}: Tab`);
      await page.keyboard.press(random() < 0.3 ? "Shift+Tab" : "Tab").catch(() => undefined);
    }

    expect(errors, `a script error went uncaught. ${told()}`).toEqual([]);
    if (n % 10 === 0) {
      expect(await page.getByText("Something went wrong").count(), `the page gave up. ${told()}`).toBe(0);
    }
    // Every so often: can the page still be worked? Escape out of whatever is open, and
    // there must be something to touch; and Tab must still move through the page.
    if (n % 50 === 0) {
      for (let i = 0; i < 4; i++) await page.keyboard.press("Escape").catch(() => undefined);
      await expect.poll(() => mark(page, 0), { message: `nothing on the page can be touched. ${told()}`, timeout: 25_000 }).toBeTruthy();
      const stops = new Set<string>();
      for (let i = 0; i < 25; i++) {
        await page.keyboard.press("Tab");
        stops.add(await page.evaluate(() => {
          const el = document.activeElement;
          return el ? `${el.tagName}.${el.className}.${el.getAttribute("aria-label") ?? el.textContent?.slice(0, 20) ?? ""}` : "none";
        }));
      }
      expect(stops.size, `the Tab key is caught: it only reaches ${[...stops].join(" | ")}. ${told()}`).toBeGreaterThan(2);
      say(`${n}: looked: still workable`);
    }
  }
});
