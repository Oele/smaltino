import { readFileSync } from "node:fs";
import { type Browser, expect, type Locator, type Page, test } from "@playwright/test";
import { apiToken, createPlainRoom, createSpace, joinRoom, LAB, rawEvents, register, runId, sendState, type User } from "./lab";

// Packs of emoji and stickers that come from somewhere else than the room itself: from the
// space it belongs to, and from other services. (A room's own packs, and those behind a link
// to a room, are chat.spec.ts's.)

const PICTURE = readFileSync(new URL("../../tests/fixtures/picture.png", import.meta.url));
const serverOf = (user: User) => user.userId.slice(user.userId.indexOf(":") + 1);
const PICKER = { name: "Emoji, GIFs and stickers" };

async function signIn(browser: Browser, user: User): Promise<Page> {
  const page = await (await browser.newContext({ reducedMotion: "reduce" })).newPage();
  await page.goto("/");
  await page.getByLabel("Server").fill(LAB);
  await page.getByLabel("Username").fill(user.name);
  await page.getByLabel("Password").fill(user.password);
  await page.getByRole("button", { name: "Sign in" }).click();
  await expect(page.getByRole("navigation", { name: "Rooms" })).toBeVisible();
  return page;
}

async function openRoom(page: Page, name: string) {
  await expect(async () => {
    await page.getByRole("navigation", { name: "Rooms" }).getByRole("listitem").filter({ hasText: name }).getByRole("button").first().click();
    await expect(page.locator(".room > header").getByRole("heading", { name })).toBeVisible({ timeout: 2000 });
  }).toPass();
}

const composer = (page: Page) => page.getByRole("textbox", { name: "Message" });

/** Opens the picker beside the box, on one of its tabs. */
async function openPicker(page: Page, tab: "Emoji" | "Stickers"): Promise<Locator> {
  await page.getByRole("button", { name: "Emoji", exact: true }).click();
  const picker = page.getByRole("dialog").filter({ has: page.getByRole("tablist", PICKER) });
  await picker.getByRole("tab", { name: tab, exact: true }).click();
  return picker;
}

/** A picture put at the lab server, for packs made through the API. */
async function upload(token: string): Promise<string> {
  const answer = await fetch(`${LAB}/_matrix/media/v3/upload`, {
    method: "POST",
    headers: { authorization: `Bearer ${token}`, "content-type": "image/png" },
    body: new Uint8Array(PICTURE),
  });
  expect(answer.ok).toBe(true);
  return ((await answer.json()) as { content_uri: string }).content_uri;
}

test("the packs of a space are managed from its info, and offered in the rooms that belong to it", async ({ browser }) => {
  const run = runId();
  const [ada, ben] = [await register(`packspaceada${run}`), await register(`packspaceben${run}`)];
  const [token, theirs] = [await apiToken(ada), await apiToken(ben)];
  const [shelfName, atticName] = [`Shelf ${run}`, `Attic ${run}`];
  const shelf = await createPlainRoom(token, shelfName, [ben]);
  const attic = await createPlainRoom(token, atticName, [ben]);
  const kiln = await createSpace(token, "Kiln", `packkiln-${run}`, [shelf, attic], serverOf(ada));
  // (The attic is listed by the space, and does not say that it belongs there.)
  await sendState(token, shelf, "m.space.parent", kiln, { via: [serverOf(ada)], canonical: true });
  await sendState(token, shelf, "m.room.image_pack", "", { pack: { display_name: "Bowls" }, images: { bowl: { url: await upload(token) } } });
  for (const room of [shelf, attic, kiln]) await joinRoom(theirs, room);

  // Its keeper finds no packs there yet, and makes one.
  const a = await signIn(browser, ada);
  const chip = a.getByRole("group", { name: "Spaces" }).getByRole("button", { name: "Kiln", exact: true });
  await chip.click();
  await expect(chip).toHaveAttribute("aria-pressed", "true");
  await chip.click();
  await a.getByRole("dialog", { name: "Space info" }).getByRole("button", { name: /^Emoji and stickers/ }).click();
  const packs = a.getByRole("dialog", { name: "Emoji and stickers" });
  await expect(packs).toContainText("This space has no emoji or stickers of its own.");
  await expect(packs).toContainText("The rooms made in this space offer its packs too");
  await packs.getByRole("button", { name: "New pack" }).click();
  const form = a.getByRole("dialog", { name: "New pack" });
  await form.getByLabel("Name", { exact: true }).fill("Glazes");
  await form.getByRole("button", { name: "Make" }).click();
  const glazes = packs.getByRole("region", { name: "Glazes" });
  const [chooser] = await Promise.all([a.waitForEvent("filechooser"), glazes.getByRole("button", { name: "Add pictures" }).click()]);
  await chooser.setFiles({ name: "celadon.png", mimeType: "image/png", buffer: PICTURE });
  await expect(glazes.getByRole("listitem")).toHaveText([":celadon:"]);
  // (Its link is shared from the space's info, not from here.)
  await expect(packs.getByRole("button", { name: /^Share these packs/ })).toHaveCount(0);
  await packs.getByRole("button", { name: "Back to Kiln" }).click();
  await expect(a.getByRole("dialog", { name: "Space info" }).getByRole("button", { name: /^Emoji and stickers/ })).toContainText("1");

  // In the room that belongs to it: after the room's own, saying where it comes from.
  const b = await signIn(browser, ben);
  await openRoom(b, shelfName);
  let picker = await openPicker(b, "Emoji");
  const own = picker.getByRole("group", { name: "Bowls" });
  const fromSpace = picker.getByRole("group", { name: "Glazes" });
  await expect(fromSpace).toContainText("From the space Kiln");
  await expect(own).toBeVisible();
  await expect(own).not.toContainText("From the space");
  await expect(picker.locator("h3").filter({ visible: true, hasText: /^(Bowls|Glazes)$/ })).toHaveText(["Bowls", "Glazes"]);
  await fromSpace.getByRole("button", { name: ":celadon:" }).click();
  await b.keyboard.press("Escape");
  await composer(b).press("Enter");
  await expect
    .poll(async () => (await rawEvents(theirs, shelf)).filter((e) => String(e.content.formatted_body ?? "").includes("data-mx-emoticon")).length)
    .toBe(1);

  // Among the stickers as well; there it is taken along, and then it no longer is there
  // because of the space: also in a room that says of no space that it belongs to it.
  picker = await openPicker(b, "Stickers");
  const stickers = picker.getByRole("group", { name: "Glazes" });
  await expect(stickers).toContainText("From the space Kiln");
  await expect(stickers.getByRole("button", { name: "Add", exact: true })).toHaveCount(0);
  await stickers.getByRole("button", { name: "Use in every room" }).click();
  await expect(stickers.getByRole("button", { name: "In every room" })).toBeVisible();
  await expect(stickers).not.toContainText("From the space");
  await b.keyboard.press("Escape");
  await openRoom(b, atticName);
  picker = await openPicker(b, "Stickers");
  await expect(stickers).toBeVisible();
  await stickers.getByRole("button", { name: "In every room" }).click();
  await expect(stickers).toHaveCount(0);
});
