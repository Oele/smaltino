import { readFileSync } from "node:fs";
import { type Browser, expect, type Locator, type Page, test } from "@playwright/test";
import { accountData, apiToken, createPlainRoom, createSpace, downloadMedia, joinedRooms, joinRoom, LAB, rawEvents, register, roomInfo, runId, sendState, setAccountData, type User } from "./lab";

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
  // (The attic is listed by the space, and does not say that it belongs there, as most rooms
  // that were added to one later.)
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
  // because of the space. In every room no more, the attic still has it: from the space.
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
  await expect(stickers).not.toContainText("From the space");
  await stickers.getByRole("button", { name: "In every room" }).click();
  await expect(stickers).toContainText("From the space Kiln");
  await expect(stickers.getByRole("button", { name: "Use in every room" })).toBeVisible();
});

/** Opens "Add emoji" from the picker beside the box. */
async function addEmoji(page: Page): Promise<Locator> {
  const picker = await openPicker(page, "Emoji");
  await picker.getByRole("button", { name: "Add emoji" }).click();
  return page.getByRole("dialog", { name: "Add emoji" });
}

const packsOf = async (token: string, room: string) =>
  (await rawEvents(token, room))
    .filter((e) => e.type === "m.room.image_pack")
    .map((e) => e.content as { pack?: { display_name?: string; attribution?: string }; images?: Record<string, { url: string; body?: string }> });

/** The pictures in the one pack of a room that has any: what it says of each, and what is at its address. */
async function heldPictures(token: string, room: string) {
  type Held = { images?: Record<string, { url: string; info: { mimetype: string; w: number; h: number; size: number } }> };
  const state = await fetch(`${LAB}/_matrix/client/v3/rooms/${encodeURIComponent(room)}/state`, { headers: { authorization: `Bearer ${token}` } });
  const packs = ((await state.json()) as { type: string; content: Held }[])
    .filter((e) => e.type === "m.room.image_pack")
    .map((e) => Object.entries(e.content.images ?? {}))
    .filter((images) => images.length > 0);
  expect(packs).toHaveLength(1);
  return Object.fromEntries(
    await Promise.all(packs[0]!.map(async ([name, { url, info }]) => [name, { info, bytes: await downloadMedia(token, url) }] as const)),
  );
}

test("pictures added to a pack go up as every app can show them, and one that cannot is named", async ({ browser }) => {
  const run = runId();
  const ada = await register(`packpicsada${run}`);
  const token = await apiToken(ada);
  const name = `Kiln ${run}`;
  const room = await createPlainRoom(token, name, []);
  await sendState(token, room, "m.room.image_pack", "glazes", { pack: { display_name: "Glazes" }, images: {} });
  const page = await signIn(browser, ada);
  await openRoom(page, name);
  // Photos of 3000 by 2000, and of 1200 by 900 with a note that says to turn it.
  const [photo, turned] = await page.evaluate(async () => {
    const jpeg = async (width: number, height: number) => {
      const canvas = Object.assign(document.createElement("canvas"), { width, height });
      const ctx = canvas.getContext("2d")!;
      ctx.fillStyle = "#3a6";
      ctx.fillRect(0, 0, width, height);
      ctx.fillStyle = "#c33";
      ctx.fillRect(0, 0, width / 2, height / 2);
      const blob = await new Promise<Blob>((done) => canvas.toBlob((b) => done(b!), "image/jpeg", 0.9));
      return btoa(String.fromCharCode(...new Uint8Array(await blob.arrayBuffer())));
    };
    return [await jpeg(3000, 2000), await jpeg(1200, 900)];
  }).then((both) => both.map((one) => Buffer.from(one, "base64")));
  // (An EXIF segment with nothing but "turn it a quarter clockwise".)
  const quarter = Buffer.from("ffe1002245786966000049492a0008000000010012010300010000000600000000000000", "hex");
  const upright = Buffer.concat([turned!.subarray(0, 2), quarter, turned!.subarray(2)]);
  const drawing = Buffer.from('<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64"><rect width="64" height="64"/></svg>');
  const moving = readFileSync(new URL("../../tests/fixtures/metadata/moving.png", import.meta.url));

  // To the room's pack, all at once: the drawing is said not to be in it, the rest is.
  await (await roomInfo(page)).getByRole("button", { name: /^Emoji and stickers/ }).click();
  const packs = page.getByRole("complementary", { name: "Emoji and stickers" });
  const glazes = packs.getByRole("region", { name: "Glazes" });
  const [chooser] = await Promise.all([page.waitForEvent("filechooser"), glazes.getByRole("button", { name: "Add pictures" }).click()]);
  await chooser.setFiles([
    { name: "field.jpg", mimeType: "image/jpeg", buffer: photo! },
    { name: "drawing.svg", mimeType: "image/svg+xml", buffer: drawing },
    { name: "standing.jpg", mimeType: "image/jpeg", buffer: upright },
    { name: "moving.png", mimeType: "image/png", buffer: moving },
    { name: "celadon.png", mimeType: "image/png", buffer: PICTURE },
  ]);
  await expect(packs.getByRole("alert")).toHaveText(
    "Pictures added: 4 of 5. drawing.svg cannot be shown by every app. Choose a PNG, JPEG, GIF or WebP picture.",
  );
  await expect(glazes.getByRole("listitem")).toHaveText([":celadon:", ":field:", ":moving:", ":standing:"]);
  if (process.env.SHOTS) await page.screenshot({ path: "../.lab/shots/pack-pictures-refused.png" });
  const held = await heldPictures(token, room);
  expect(held.field!.info).toEqual({ mimetype: "image/jpeg", w: 512, h: 341, size: held.field!.bytes.length });
  expect(held.standing!.info).toEqual({ mimetype: "image/jpeg", w: 384, h: 512, size: held.standing!.bytes.length });
  for (const { info, bytes } of Object.values(held)) expect(bytes.length).toBe(info.size);
  // What moves still does (an APNG's own part is there), and a small one is as it was.
  expect(held.moving!.info.mimetype).toBe("image/png");
  expect(held.moving!.bytes.includes("acTL")).toBe(true);
  expect(held.celadon!.bytes.equals(PICTURE)).toBe(true);

  // To one's own, as a sticker: a photo alone, and then a drawing alone, which is refused in
  // its own words.
  const picker = await openPicker(page, "Stickers");
  const mine = picker.getByRole("group", { name: "My stickers" });
  const add = async (file: { name: string; mimeType: string; buffer: Buffer }) => {
    const [chosen] = await Promise.all([page.waitForEvent("filechooser"), mine.getByRole("button", { name: "Add", exact: true }).click()]);
    await chosen.setFiles(file);
  };
  await add({ name: "bowl.jpg", mimeType: "image/jpeg", buffer: photo! });
  await expect(mine.getByRole("button", { name: "Send sticker: bowl" })).toBeVisible();
  await add({ name: "drawing.svg", mimeType: "image/svg+xml", buffer: drawing });
  await expect(picker.getByRole("alert")).toHaveText("drawing.svg cannot be shown by every app. Choose a PNG, JPEG, GIF or WebP picture.");
  const everywhere = (await accountData(token, ada.userId, "m.image_pack.rooms")) as { rooms: Record<string, object> };
  const own = await heldPictures(token, Object.keys(everywhere.rooms)[0]!);
  expect(Object.keys(own)).toEqual(["bowl"]);
  expect(own.bowl!.info).toEqual({ mimetype: "image/jpeg", w: 512, h: 341, size: own.bowl!.bytes.length });

  // In "Add emoji", where it gets a name of its own: named after its file all the same.
  await page.keyboard.press("Escape");
  const adding = await addEmoji(page);
  await adding.getByLabel("Picture").setInputFiles({ name: "drawing.svg", mimeType: "image/svg+xml", buffer: drawing });
  await adding.getByLabel("Name", { exact: true }).fill("plan");
  await adding.getByRole("button", { name: "Add", exact: true }).click();
  await expect(adding.getByRole("alert")).toHaveText("drawing.svg cannot be shown by every app. Choose a PNG, JPEG, GIF or WebP picture.");
});

/** A GIF of two frames of noise, about as many bytes as it has pixels (its LZW never packs). */
function movingGif(width: number, height: number): Buffer {
  const word = (n: number) => [n & 255, n >> 8];
  const palette = Array.from({ length: 128 }, (_, i) => [i * 2, 255 - i * 2, (i * 37) % 256]).flat();
  const frame = (seed: number) => {
    const codes: number[] = [];
    // (Codes of eight bits, one a byte: cleared before the table would make them longer.)
    for (let i = 0; i < width * height; i++) {
      if (i % 120 === 0) codes.push(128);
      codes.push((i * 31 + (i >> 5) * seed) % 128);
    }
    codes.push(129);
    const blocks: Buffer[] = [];
    for (let i = 0; i < codes.length; i += 255) {
      const part = codes.slice(i, i + 255);
      blocks.push(Buffer.from([part.length, ...part]));
    }
    const head = [0x21, 0xf9, 4, 4, 20, 0, 0, 0, 0x2c, 0, 0, 0, 0, ...word(width), ...word(height), 0, 7];
    return Buffer.concat([Buffer.from(head), ...blocks, Buffer.from([0])]);
  };
  const screen = Buffer.from([...Buffer.from("GIF89a"), ...word(width), ...word(height), 0xf6, 0, 0, ...palette]);
  return Buffer.concat([screen, frame(3), frame(7), Buffer.from([0x3b])]);
}

test("a pack with a large picture that moves is saved as a ZIP, and read again from it", async ({ browser }) => {
  const run = runId();
  const ada = await register(`packlargeada${run}`);
  const token = await apiToken(ada);
  const name = `Kiln ${run}`;
  const room = await createPlainRoom(token, name, []);
  await sendState(token, room, "m.room.image_pack", "glazes", { pack: { display_name: "Glazes" }, images: {} });
  const page = await signIn(browser, ada);
  await openRoom(page, name);
  // Over 1 MiB, and over 1024 pixels wide: what a still picture may not be.
  const spin = movingGif(1100, 500);
  expect(spin.length).toBeGreaterThan(1024 * 1024);
  await (await roomInfo(page)).getByRole("button", { name: /^Emoji and stickers/ }).click();
  const packs = page.getByRole("complementary", { name: "Emoji and stickers" });
  const glazes = packs.getByRole("region", { name: "Glazes" });
  const [chooser] = await Promise.all([page.waitForEvent("filechooser"), glazes.getByRole("button", { name: "Add pictures" }).click()]);
  await chooser.setFiles([
    { name: "spin.gif", mimeType: "image/gif", buffer: spin },
    { name: "celadon.png", mimeType: "image/png", buffer: PICTURE },
  ]);
  await expect(glazes.getByRole("listitem")).toHaveText([":celadon:", ":spin:"]);
  const [download] = await Promise.all([page.waitForEvent("download"), glazes.getByRole("button", { name: "Save as ZIP" }).click()]);
  const zip = readFileSync(await download.path());
  await expect(packs.getByRole("alert")).toHaveCount(0);

  // Read again, it is as it was put into the pack.
  const adding = await addEmoji(page);
  await adding.getByRole("button", { name: "Import ZIP" }).click();
  const importing = page.getByRole("dialog", { name: "Import ZIP" });
  await importing.getByLabel("ZIP file").setInputFiles({ name: "emoji.zip", mimeType: "application/zip", buffer: zip });
  await expect(importing).toContainText("Ready to import 2 emoji. Skipped 0.");
  const rows = importing.getByRole("list", { name: "Emoji preview" }).getByRole("listitem");
  // (Under names of their own, as the room has the others already.)
  await expect(rows).toHaveText([":celadon_2:", ":spin_2:"]);
  await expect.poll(() => rows.locator("img").nth(1).evaluate((image) => (image as HTMLImageElement).naturalWidth)).toBe(1100);
  const shown = (await rows.locator("img").nth(1).getAttribute("src"))!.split(",")[1]!;
  expect(Buffer.from(shown, "base64").equals(spin)).toBe(true);
});

/** 52° 22' 12.3", as a camera writes it. */
const PLACE = Buffer.from("00000034000000010000001600000001000004ce00000064", "hex");

/** A photo's file with what a camera writes: where it was taken, in EXIF; and to be turned, if `turn` is 6. */
function withPlace(photo: Buffer, turn: number): Buffer {
  const notes = Buffer.concat([
    Buffer.from("Exif\0\0MM\0*\0\0\0\x08\0\x02", "latin1"),
    Buffer.from([0x01, 0x12, 0, 3, 0, 0, 0, 1, 0, turn, 0, 0]),
    Buffer.from([0x88, 0x25, 0, 4, 0, 0, 0, 1, 0, 0, 0, 0x26, 0, 0, 0, 0]),
    Buffer.from([0, 2, 0, 1, 0, 2, 0, 0, 0, 2, 0x4e, 0, 0, 0]),
    Buffer.from([0, 2, 0, 5, 0, 0, 0, 3, 0, 0, 0, 0x44, 0, 0, 0, 0]),
    PLACE,
  ]);
  const part = Buffer.concat([Buffer.from([0xff, 0xe1, 0, notes.length + 2]), notes]);
  return Buffer.concat([photo.subarray(0, 2), part, photo.subarray(2)]);
}

test("where a photo was taken does not go up with imported pictures", async ({ browser }) => {
  const run = runId();
  const ada = await register(`packplaceada${run}`);
  const token = await apiToken(ada);
  const name = `Kiln ${run}`;
  const room = await createPlainRoom(token, name, []);
  const page = await signIn(browser, ada);
  await openRoom(page, name);
  const plain = Buffer.from(
    await page.evaluate(async () => {
      const canvas = Object.assign(document.createElement("canvas"), { width: 80, height: 60 });
      const ctx = canvas.getContext("2d")!;
      ctx.fillStyle = "#3a6";
      ctx.fillRect(0, 0, 80, 60);
      const blob = await new Promise<Blob>((done) => canvas.toBlob((b) => done(b!), "image/jpeg", 0.9));
      return btoa(String.fromCharCode(...new Uint8Array(await blob.arrayBuffer())));
    }),
    "base64",
  );
  const [lying, standing] = [withPlace(plain, 1), withPlace(plain, 6)];
  for (const photo of [lying, standing]) expect(photo.includes(PLACE)).toBe(true);

  const adding = await addEmoji(page);
  await adding.getByRole("button", { name: "Import pictures" }).click();
  const importing = page.getByRole("dialog", { name: "Import pictures" });
  await importing.getByLabel("Picture files").setInputFiles([
    { name: "lying.jpg", mimeType: "image/jpeg", buffer: lying },
    { name: "standing.jpg", mimeType: "image/jpeg", buffer: standing },
  ]);
  await expect(importing).toContainText("Ready to import 2 emoji. Skipped 0.");
  await importing.getByRole("button", { name: "Import", exact: true }).click();
  await expect(importing).toHaveCount(0);
  const held = await heldPictures(token, room);
  expect(Object.keys(held).sort()).toEqual(["lying", "standing"]);
  for (const { info, bytes } of Object.values(held)) {
    expect(bytes.includes(PLACE)).toBe(false);
    expect(bytes.includes("Exif")).toBe(false);
    expect(bytes.length).toBe(info.size);
  }
  // The one is as it was besides, and the other stands upright, without a note that says to turn it.
  expect(held.lying!.bytes.equals(plain)).toBe(true);
  expect([held.lying!.info.w, held.lying!.info.h, held.standing!.info.w, held.standing!.info.h]).toEqual([80, 60, 60, 80]);
});

test("the emoji of a Mastodon server are looked through, and those chosen go into a pack", async ({ browser }) => {
  const run = runId();
  const [ada, ben] = [await register(`packstootada${run}`), await register(`packstootben${run}`)];
  const token = await apiToken(ada);
  const name = `Kiln ${run}`;
  const kiln = await createPlainRoom(token, name, [ben]);
  await joinRoom(await apiToken(ben), kiln);

  // (No test asks a real server: these answer in its place.)
  const asked: string[] = [];
  const answerFor = async (page: Page) => {
    await page.context().route("https://example.social/**", async (route) => {
      const { pathname } = new URL(route.request().url());
      asked.push(pathname);
      const headers = await route.request().allHeaders();
      for (const told of ["cookie", "authorization", "referer"]) expect(headers[told], told).toBeUndefined();
      const emoji = (shortcode: string, category?: string) => ({ shortcode, category, url: `https://example.social/media/${shortcode}.png`, visible_in_picker: true });
      if (pathname === "/api/v1/custom_emojis")
        return route.fulfill({ json: [emoji("wave"), emoji("flame", "Clay"), emoji("bowl", "Clay"), emoji("gone", "Clay")] });
      return pathname.endsWith("/gone.png") ? route.fulfill({ status: 404 }) : route.fulfill({ contentType: "image/png", body: PICTURE });
    });
    // One that does not let other websites ask, and one that is no server of the kind.
    await page.context().route("https://closed.example/**", (route) =>
      route.fulfill({ json: [], headers: { "access-control-allow-origin": "https://closed.example" } }),
    );
    await page.context().route("https://plain.example/**", (route) => route.fulfill({ status: 404 }));
  };

  const a = await signIn(browser, ada);
  await answerFor(a);
  await openRoom(a, name);
  await (await addEmoji(a)).getByRole("button", { name: "From a Mastodon server" }).click();
  const from = a.getByRole("dialog", { name: "Emoji of a Mastodon server" });
  const field = from.getByLabel("Name of the server");
  const show = from.getByRole("button", { name: "Show emoji" });
  await expect(field).toBeFocused();
  await expect(show).toBeDisabled();
  await expect(from.getByRole("note")).toHaveText("The server you name sees your network address. It is asked once you choose Show emoji.");
  await field.fill("closed.example");
  await expect(from.getByRole("note")).toContainText("closed.example sees your network address");
  await show.click();
  await expect(from.getByRole("alert")).toContainText("your browser got no answer from closed.example that it may read");
  await field.fill("plain.example");
  await expect(from.getByRole("alert")).toHaveCount(0);
  await show.click();
  await expect(from.getByRole("alert")).toContainText("plain.example does not tell which emoji it has");
  await field.fill("https://example.social/@ada");
  await expect(from.getByRole("note")).toContainText("example.social sees your network address, and so does the server that keeps its pictures.");
  expect(asked).toEqual([]);
  await field.press("Enter");

  const shown = a.getByRole("dialog", { name: "Emoji of example.social" });
  await expect(shown.getByRole("heading", { level: 3 })).toHaveText(["Clay", "Other emoji", "For whom"]);
  const add = shown.getByRole("button", { name: "Add", exact: true });
  await expect(add).toBeDisabled();
  await expect(shown.getByRole("button", { name: ":bowl:" }).locator("img")).toBeVisible();
  // Searched, all that is found chosen, and one of them let go again.
  await shown.getByRole("searchbox").fill("w");
  await expect(shown.getByRole("button", { name: /^:/ })).toHaveCount(2);
  await shown.getByRole("button", { name: "Choose all" }).click();
  await expect(shown.getByRole("status")).toHaveText("2 chosen");
  await shown.getByRole("searchbox").fill("");
  await expect(shown.getByRole("button", { name: ":wave:" })).toHaveAttribute("aria-pressed", "true");
  await shown.getByRole("button", { name: ":wave:" }).click();
  await shown.getByRole("button", { name: ":gone:" }).click();
  await expect(shown.getByRole("status")).toHaveText("2 chosen");
  await expect(shown).toContainText("Pack pictures are not encrypted. The server can see them.");
  await expect(shown).toContainText("Others made these pictures: add them only if you may use them.");
  await shown.getByRole("radio", { name: "Everyone in this room" }).check();
  await expect(shown.getByLabel("Pack name")).toHaveValue("example.social");
  await shown.getByLabel("Pack name").fill("Clay things");
  await add.click();
  // The one that was gone is told of before the window goes.
  await expect(shown.getByRole("status").filter({ hasText: "Added" })).toHaveText("Added 1. 1 could not be had or used.");
  await shown.getByRole("button", { name: "Close" }).last().click();
  await expect(a.getByRole("dialog").filter({ has: a.getByRole("tablist", PICKER) }).getByRole("group", { name: "Clay things" }).getByRole("button", { name: ":bowl:" })).toBeVisible();
  const [pack] = await packsOf(token, kiln);
  expect(pack?.pack).toMatchObject({ display_name: "Clay things", attribution: "example.social" });
  expect(Object.keys(pack?.images ?? {})).toEqual(["bowl"]);
  expect(pack?.images?.bowl?.url).toMatch(/^mxc:\/\//);

  // Who may not change the room's packs has them for themselves, and is offered nothing else.
  const b = await signIn(browser, ben);
  await answerFor(b);
  await openRoom(b, name);
  await (await addEmoji(b)).getByRole("button", { name: "From a Mastodon server" }).click();
  await b.getByLabel("Name of the server").fill("example.social");
  await b.getByRole("button", { name: "Show emoji" }).click();
  const theirs = b.getByRole("dialog", { name: "Emoji of example.social" });
  await theirs.getByRole("button", { name: ":flame:" }).click();
  await expect(theirs.getByRole("radio")).toHaveCount(0);
  await theirs.getByRole("button", { name: "Add", exact: true }).click();
  await expect(theirs).toHaveCount(0);
  await expect(b.getByRole("dialog").filter({ has: b.getByRole("tablist", PICKER) }).getByRole("button", { name: ":flame:" })).toBeVisible();
  expect(await packsOf(token, kiln)).toHaveLength(1);
});

// An import of many takes minutes: it says how far it is, and can be left.
test("an import that goes on is left with nothing written, and a refused picture does not end it", async ({ browser }) => {
  const run = runId();
  const ada = await register(`packsleft${run}`);
  const token = await apiToken(ada);
  const name = `Kiln ${run}`;
  const kiln = await createPlainRoom(token, name, []);
  const page = await signIn(browser, ada);
  const names = Array.from({ length: 10 }, (_, n) => `cup${n}`);
  await page.context().route("https://example.social/**", (route) =>
    new URL(route.request().url()).pathname === "/api/v1/custom_emojis"
      ? route.fulfill({ json: names.map((shortcode) => ({ shortcode, url: `https://example.social/media/${shortcode}.png`, visible_in_picker: true })) })
      : route.fulfill({ contentType: "image/png", body: PICTURE }),
  );
  /** A door for requests: they wait before it until it opens. */
  const door = () => {
    let open = () => {};
    const opened = new Promise<void>((done) => (open = done));
    return { open: () => open(), opened };
  };
  // The homeserver takes two pictures, and then lets them wait.
  let uploads = 0;
  let answerUpload = async (_: number): Promise<"take" | "refuse"> => "take";
  await page.context().route("**/_matrix/media/v3/upload*", async (route) => {
    if (route.request().method() !== "POST") return route.fallback();
    const answer = await answerUpload(++uploads);
    // (The page may have let go of the request by now.)
    const done = answer === "take" ? route.continue() : route.fulfill({ status: 413, json: { errcode: "M_TOO_LARGE", error: "Too large" } });
    return done.catch(() => {});
  });
  const first = door();
  answerUpload = async (nth) => {
    if (nth > 2) await first.opened;
    return "take";
  };

  await openRoom(page, name);
  await (await addEmoji(page)).getByRole("button", { name: "From a Mastodon server" }).click();
  const field = page.getByLabel("Name of the server");
  const shown = page.getByRole("dialog", { name: "Emoji of example.social" });
  const add = shown.getByRole("button", { name: "Add", exact: true });
  const chooseAll = async () => {
    await field.fill("example.social");
    await field.press("Enter");
    await shown.getByRole("button", { name: "Choose all" }).click();
    await shown.getByRole("radio", { name: "Everyone in this room" }).check();
    await add.click();
  };
  await chooseAll();
  await expect(shown).toContainText("Importing emoji, 2 of 10…");
  await expect(add).toBeDisabled();
  await shown.getByRole("button", { name: "Cancel" }).click();
  await expect(shown).toHaveCount(0);
  first.open();

  // Once more: nothing of the first goes on beside it (no more than the four at once that were
  // under way were asked for). One picture is refused, and the others go in. Once they are all
  // there the pack is being written, and that is not left half-way.
  const second = door();
  await page.context().route("**/state/m.room.image_pack/**", async (route) => {
    await second.opened;
    return route.continue();
  });
  const picker = page.getByRole("dialog").filter({ has: page.getByRole("tablist", PICKER) });
  if (!(await picker.isVisible())) await openPicker(page, "Emoji");
  await picker.getByRole("button", { name: "Add emoji" }).click();
  await page.getByRole("dialog", { name: "Add emoji" }).getByRole("button", { name: "From a Mastodon server" }).click();
  await expect(field).toBeFocused();
  const before = uploads;
  expect(before).toBeLessThanOrEqual(6);
  answerUpload = async (nth) => (nth === before + 3 ? "refuse" : "take");
  await chooseAll();
  await expect(shown).toContainText("Importing emoji, 10 of 10…");
  await expect(shown.getByRole("button", { name: "Cancel" })).toBeDisabled();
  await page.keyboard.press("Escape");
  await expect(shown).toBeVisible();
  expect(await packsOf(token, kiln)).toHaveLength(0);
  second.open();
  await expect(shown.getByRole("status").filter({ hasText: "Added" })).toHaveText("Added 9. 1 could not be had or used.");
  expect(uploads).toBe(before + 10);
  const packs = await packsOf(token, kiln);
  expect(packs).toHaveLength(1);
  expect(Object.keys(packs[0]?.images ?? {})).toHaveLength(9);
});

// That every picture is there, and the pack being written, the core knows a moment before the
// window does. Whoever presses "Cancel" in that moment is not told that nothing came of it: the
// window stays, and the pack is written to its end.
test("an import that is left as its pack is being written goes on to its end", async ({ browser }) => {
  const run = runId();
  const ada = await register(`packslate${run}`);
  const token = await apiToken(ada);
  const name = `Kiln ${run}`;
  const kiln = await createPlainRoom(token, name, []);
  const page = await signIn(browser, ada);
  // (The window never hears here that the last picture is there, which makes the moment long.)
  await page.addInitScript(() => {
    const given = Object.getOwnPropertyDescriptor(Worker.prototype, "onmessage")!;
    Object.defineProperty(Worker.prototype, "onmessage", {
      ...given,
      set(this: Worker, heard: (event: MessageEvent) => void) {
        given.set!.call(this, (event: MessageEvent<{ value?: { done?: number; all?: number } }>) => {
          const told = event.data?.value;
          if (!told?.all || told.done !== told.all) heard.call(this, event);
        });
      },
    });
  });
  await page.reload();
  await page.context().route("https://example.social/**", (route) =>
    new URL(route.request().url()).pathname === "/api/v1/custom_emojis"
      ? route.fulfill({ json: ["bowl", "flame"].map((shortcode) => ({ shortcode, url: `https://example.social/media/${shortcode}.png`, visible_in_picker: true })) })
      : route.fulfill({ contentType: "image/png", body: PICTURE }),
  );
  let write = () => {};
  const written = new Promise<void>((done) => (write = done));
  let writing = 0;
  await page.context().route("**/state/m.room.image_pack/**", async (route) => {
    writing++;
    await written;
    return route.continue().catch(() => {});
  });
  await openRoom(page, name);
  await (await addEmoji(page)).getByRole("button", { name: "From a Mastodon server" }).click();
  await page.getByLabel("Name of the server").fill("example.social");
  await page.getByLabel("Name of the server").press("Enter");
  const shown = page.getByRole("dialog", { name: "Emoji of example.social" });
  await shown.getByRole("button", { name: "Choose all" }).click();
  await shown.getByRole("radio", { name: "Everyone in this room" }).check();
  await shown.getByRole("button", { name: "Add", exact: true }).click();
  try {
    await expect.poll(() => writing, "the pack is on its way").toBe(1);
    await shown.getByRole("button", { name: "Cancel" }).click();
    await page.waitForTimeout(500);
    await expect(shown).toBeVisible();
    await shown.getByRole("button", { name: "Another server" }).click();
    await page.waitForTimeout(500);
    await expect(shown).toContainText("Importing emoji");
    expect(await packsOf(token, kiln)).toHaveLength(0);
  } finally {
    write();
  }
  await expect(shown).toHaveCount(0);
  await expect(page.getByRole("dialog").filter({ has: page.getByRole("tablist", PICKER) }).getByRole("button", { name: ":bowl:" })).toBeVisible();
  const [pack] = await packsOf(token, kiln);
  expect(Object.keys(pack?.images ?? {}).sort()).toEqual(["bowl", "flame"]);
});

test("a sticker pack of Signal's is shown by its link, and taken along", async ({ browser }) => {
  const run = runId();
  const ada = await register(`packssignal${run}`);
  const name = `Kiln ${run}`;
  await createPlainRoom(await apiToken(ada), name, []);
  const page = await signIn(browser, ada);
  // (No test asks Signal: this answers in its place, with a pack locked as Signal's are.)
  const id = "0123456789abcdef0123456789abcdef";
  const asked: string[] = [];
  let held: Promise<void> | undefined;
  await page.context().route("https://cdn-ca.signal.org/**", async (route) => {
    const { pathname, search } = new URL(route.request().url());
    asked.push(pathname + search);
    await held;
    const file = pathname.replace(`/stickers/${id}/`, "").replace("full/", "");
    if (!/^(manifest\.proto|[012])$/.test(file)) return route.fulfill({ status: 404 });
    return route.fulfill({ contentType: "application/octet-stream", body: readFileSync(new URL(`../../tests/fixtures/signal/${file}`, import.meta.url)) });
  });
  await openRoom(page, name);
  let picker = await openPicker(page, "Stickers");
  await picker.getByRole("button", { name: "Stickers from Signal" }).click();
  const dialog = page.getByRole("dialog", { name: "Stickers from Signal" });
  const link = dialog.getByLabel("Link to a sticker pack");
  const show = dialog.getByRole("button", { name: "Show stickers" });
  await expect(show).toBeDisabled();
  await expect(dialog.getByRole("note")).toContainText("Signal's server sees your network address and which sticker pack it is.");
  await link.fill("https://example.org/#pack_id=1");
  await show.click();
  await expect(dialog.getByRole("alert")).toContainText("that is not a link to a sticker pack of Signal");
  expect(asked).toEqual([]);
  // Opened with another key it does not open; the key itself is asked of nobody.
  const whole = `https://signal.art/addstickers/#pack_id=${id}&pack_key=${"a1".repeat(32)}`;
  await link.fill(whole.replace("a1a1", "b2b2"));
  await show.click();
  await expect(dialog.getByRole("alert")).toContainText("this sticker pack does not open: the link may not be whole");
  await link.fill(whole);
  await link.press("Enter");
  await expect(dialog.getByRole("heading", { name: "Clay cups" })).toBeVisible();
  await expect(dialog).toContainText("3 pictures · Ada Potter");
  await expect(dialog.getByRole("listitem", { name: "🐱" }).locator("img")).toBeVisible();
  await expect(dialog.getByRole("radio", { name: "Me, in every room" })).toBeChecked();
  await dialog.getByRole("button", { name: "Add", exact: true }).click();
  // (The third opens, and is no picture.)
  await expect(dialog.getByRole("status").filter({ hasText: "Added" })).toHaveText("Added 2. 1 could not be had or used.");
  await dialog.getByRole("button", { name: "Close" }).last().click();
  await expect(dialog).toHaveCount(0);
  await expect(picker.getByRole("button", { name: "Send sticker: 🐱" })).toBeVisible();
  await expect(picker).toContainText("Ada Potter");
  for (const one of asked) expect(one).not.toContain("a1a1");

  // Stickers only: not among the emoji.
  await picker.getByRole("tab", { name: "Emoji", exact: true }).click();
  await expect(picker.getByRole("button", { name: ":cat:" })).toHaveCount(0);
  // The room's own way: a pack for everyone in it, under the name it has.
  await page.keyboard.press("Escape");
  picker = await openPicker(page, "Stickers");
  await picker.getByRole("button", { name: "Stickers from Signal" }).click();
  // Another link written while the first is asked about changes nothing: the pictures shown and
  // taken along are those of the pack that was asked for, and no other is asked for.
  let answer = () => {};
  held = new Promise((done) => (answer = done));
  await link.fill(whole);
  await show.click();
  await expect(dialog).toContainText("Asking the server…");
  await link.fill(whole.replace(id, "f".repeat(32)));
  answer();
  await expect(dialog.getByRole("listitem", { name: "🐱" }).locator("img")).toBeVisible();
  await dialog.getByRole("radio", { name: "Everyone in this room" }).check();
  await expect(dialog.getByLabel("Pack name")).toHaveValue("Clay cups");
  await dialog.getByRole("button", { name: "Add", exact: true }).click();
  // (Closed before that, it ends the import, with nothing written.)
  await expect(dialog.getByRole("status").filter({ hasText: "Added" })).toHaveText("Added 2. 1 could not be had or used.");
  await dialog.getByRole("button", { name: "Close" }).last().click();
  await expect(picker.getByRole("group", { name: "Clay cups" }).getByRole("button", { name: "Send sticker: ☕" })).toBeVisible();
  for (const one of asked) expect(one).toContain(id);
});

// One's own pack, which older versions kept with the account: the first change moves it to a
// room of one's own, where other apps find it, and which this app shows nowhere.
test("one's own emoji move to a room that is in none of the lists", async ({ browser }) => {
  const run = runId();
  const ada = await register(`ownroomada${run}`);
  const token = await apiToken(ada);
  const [name, other] = [`Kiln ${run}`, `Shed ${run}`];
  for (const room of [name, other]) await createPlainRoom(token, room, []);
  await setAccountData(token, ada.userId, "im.ponies.user_emotes", { images: { cup: { url: await upload(token) } } });
  const page = await signIn(browser, ada);
  const list = page.getByRole("navigation", { name: "Rooms" });
  await openRoom(page, name);
  let picker = await openPicker(page, "Emoji");
  let mine = picker.getByRole("group", { name: "My emoji" });
  await expect(mine.getByRole("button", { name: ":cup:" }).locator("img")).toBeVisible();
  // Seen, it is not moved.
  expect(await joinedRooms(token)).toHaveLength(2);

  await picker.getByRole("button", { name: "Add emoji", exact: true }).click();
  const adding = page.getByRole("dialog", { name: "Add emoji" });
  await adding.getByLabel("Picture").setInputFiles({ name: "wheel.png", mimeType: "image/png", buffer: PICTURE });
  await adding.getByRole("radio", { name: "Me, in every room" }).check();
  await adding.getByRole("button", { name: "Add", exact: true }).click();
  await expect(adding).toHaveCount(0);
  await expect(mine.getByRole("button", { name: ":wheel:" }).locator("img")).toBeVisible();
  await expect(mine.getByRole("button", { name: ":cup:" })).toHaveCount(1);
  await expect(picker.getByRole("button", { name: ":cup:" })).toHaveCount(1);

  // On the server: a room with both, on for every room, and nothing in the old place.
  const rooms = await joinedRooms(token);
  expect(rooms).toHaveLength(3);
  const everywhere = (await accountData(token, ada.userId, "m.image_pack.rooms")) as { rooms: Record<string, object> };
  const [own] = Object.keys(everywhere.rooms);
  expect(rooms).toContain(own);
  const state = await fetch(`${LAB}/_matrix/client/v3/rooms/${encodeURIComponent(own!)}/state`, { headers: { authorization: `Bearer ${token}` } });
  const events = (await state.json()) as { type: string; content: { images?: object; name?: string } }[];
  const packs = events.filter((event) => event.type === "m.room.image_pack");
  expect(packs.flatMap((pack) => Object.keys(pack.content.images ?? {})).sort()).toEqual(["cup", "wheel"]);
  expect(events.find((event) => event.type === "m.room.name")?.content.name).toBe("My emoji");
  const left = await accountData(token, ada.userId, "im.ponies.user_emotes");
  expect(Object.keys((left?.images as object | undefined) ?? {})).toEqual([]);

  // The room is not in the list, now or on a page opened anew,
  await page.keyboard.press("Escape");
  await expect(picker).toHaveCount(0);
  const listed = async () => {
    await expect(list.getByRole("listitem").filter({ hasText: name })).toBeVisible();
    await expect(list.getByRole("listitem").filter({ hasText: other })).toBeVisible();
    await expect(list.getByRole("listitem").filter({ hasText: "My emoji" })).toHaveCount(0);
  };
  await listed();
  await page.reload();
  await listed();
  // nor found by its name, where the others are found by theirs,
  await page.keyboard.press("ControlOrMeta+K");
  const search = page.getByRole("complementary", { name: "Search" });
  await search.getByRole("searchbox").fill(other);
  await expect(search.getByText(other).first()).toBeVisible();
  await search.getByRole("searchbox").fill("My emoji");
  await expect(search.getByText("No conversation by that name.")).toBeVisible();
  await search.getByRole("button", { name: "Close" }).click();
  // nor offered to forward to. (Written here with one of them, from the pack in its new place.)
  await openRoom(page, name);
  picker = await openPicker(page, "Emoji");
  mine = picker.getByRole("group", { name: "My emoji" });
  await mine.getByRole("button", { name: ":cup:" }).click();
  await page.keyboard.press("Escape");
  await expect(composer(page)).toHaveValue(":cup:");
  await composer(page).press("End");
  await composer(page).pressSequentially(" on the shelf");
  await composer(page).press("Enter");
  const said = page.getByRole("list", { name: "Messages" }).locator("li.message").filter({ hasText: "on the shelf" });
  await expect(said.locator('img[data-mxc][alt=":cup:"]')).toBeVisible();
  await said.locator(".text").first().hover();
  await said.getByRole("button", { name: "More", exact: true }).click();
  await page.getByRole("menu", { name: "Message actions" }).getByRole("menuitem", { name: "Forward", exact: true }).click();
  const forwarding = page.getByRole("dialog", { name: "Forward to" });
  await expect(forwarding.getByRole("checkbox", { name: other, exact: true })).toBeVisible();
  await expect(forwarding.getByText("My emoji")).toHaveCount(0);
  await forwarding.getByRole("searchbox", { name: "Search conversations" }).fill("My emoji");
  await expect(forwarding.getByRole("checkbox")).toHaveCount(0);
  await page.keyboard.press("Escape");
  await page.keyboard.press("Escape");
  await expect(forwarding).toHaveCount(0);

  // Taken out again where one's own stickers are.
  const stickers = await openPicker(page, "Stickers");
  const pack = stickers.getByRole("group", { name: "My stickers" });
  await pack.getByRole("button", { name: "Take out of the pack: cup" }).click();
  await page.getByRole("alertdialog", { name: "Take this sticker out of the pack?" }).getByRole("button", { name: "Take out" }).click();
  await expect(pack.getByRole("button", { name: "Send sticker: cup" })).toHaveCount(0);
  expect(await joinedRooms(token)).toHaveLength(3);
});

test("an emoji is taken out of its pack from the emoji, by whoever may change it", async ({ browser }) => {
  const run = runId();
  const [ada, ben] = [await register(`packstakeada${run}`), await register(`packstakeben${run}`)];
  const [token, theirs] = [await apiToken(ada), await apiToken(ben)];
  const name = `Kiln ${run}`;
  const kiln = await createPlainRoom(token, name, [ben]);
  await joinRoom(theirs, kiln);
  const url = await upload(token);
  // (The cup is an emoji alone: no sticker, so nothing among the stickers to take it out by.)
  await sendState(token, kiln, "m.room.image_pack", "", { images: { cup: { url, usage: ["emoticon"] }, wheel: { url } } });
  const named = async () => Object.keys((await packsOf(token, kiln))[0]?.images ?? {}).sort();

  const a = await signIn(browser, ada);
  await openRoom(a, name);
  const picker = await openPicker(a, "Emoji");
  const [cup, wheel] = [picker.getByRole("button", { name: ":cup:" }), picker.getByRole("button", { name: ":wheel:" })];
  const asked = a.getByRole("alertdialog", { name: "Take this emoji out of the pack?" });
  await cup.click({ button: "right" });
  await expect(asked).toContainText("If the pack has it as a sticker too, that goes with it.");
  await asked.getByRole("button", { name: "Cancel" }).click();
  await expect(asked).toHaveCount(0);
  expect(await named()).toEqual(["cup", "wheel"]);
  await cup.click({ button: "right" });
  await asked.getByRole("button", { name: "Take out" }).click();
  await expect(asked).toHaveCount(0);
  await expect(cup).toHaveCount(0);
  await expect(wheel).toBeVisible();
  expect(await named()).toEqual(["wheel"]);
  await expect(composer(a)).toHaveText("");
  // By the keys as well; and leaving the question leaves the picker as it was.
  await wheel.press("Delete");
  await expect(asked).toBeVisible();
  await a.keyboard.press("Escape");
  await expect(asked).toHaveCount(0);
  await expect(wheel).toBeVisible();

  // Who may not change the pack is asked nothing: a right click is the browser's.
  const b = await signIn(browser, ben);
  await openRoom(b, name);
  const his = (await openPicker(b, "Emoji")).getByRole("button", { name: ":wheel:" });
  await expect(his).toBeVisible();
  expect(await his.evaluate((e) => e.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true })))).toBe(true);
  await his.press("Delete");
  await expect(b.getByRole("alertdialog")).toHaveCount(0);
  expect(await named()).toEqual(["wheel"]);

  // One that is a sticker too is gone among the stickers as well, in the picker that is open.
  const [emoji, stickers] = [picker.getByRole("tab", { name: "Emoji", exact: true }), picker.getByRole("tab", { name: "Stickers", exact: true })];
  await stickers.click();
  const sticker = picker.getByRole("button", { name: "Send sticker: wheel" });
  await expect(sticker).toBeVisible();
  await emoji.click();
  await wheel.click({ button: "right" });
  await asked.getByRole("button", { name: "Take out" }).click();
  await expect(wheel).toHaveCount(0);
  await stickers.click();
  await expect(sticker).toHaveCount(0);
  await expect(picker.getByRole("alert")).toHaveCount(0);
});
