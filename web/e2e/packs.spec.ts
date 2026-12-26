import { readFileSync } from "node:fs";
import { type Browser, expect, type Locator, type Page, test } from "@playwright/test";
import { accountData, apiToken, createPlainRoom, createSpace, joinedRooms, joinRoom, LAB, rawEvents, register, runId, sendState, setAccountData, type User } from "./lab";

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
