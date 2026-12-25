import { readFileSync } from "node:fs";
import { expect, type Page, test } from "@playwright/test";
import {
  apiToken, createPlainRoom, createPublicRoom, createSpace, inviteToRoom, joinedRooms, joinRoom, LAB, register, roomState, runId, sendState, setRoomAddress, type User,
} from "./lab";

// A space looked at closely, from the chips above the list: its page, its rooms and the spaces
// inside it, its people, how it is run, and leaving it. That one chosen narrows the list, and
// how one is made, are chat.spec.ts's.

async function signIn(page: Page, user: User) {
  await page.goto("/");
  await page.getByLabel("Server").fill(LAB);
  await page.getByLabel("Username").fill(user.name);
  await page.getByLabel("Password").fill(user.password);
  await page.getByRole("button", { name: "Sign in" }).click();
  await expect(page.getByRole("navigation", { name: "Rooms" })).toBeVisible();
}

const serverOf = (user: User) => user.userId.slice(user.userId.indexOf(":") + 1);
const chips = (page: Page) => page.getByRole("group", { name: "Spaces" });
const inList = (page: Page, name: string) => page.getByRole("navigation", { name: "Rooms" }).getByRole("listitem").filter({ hasText: name });
const conversation = (page: Page, name: string) => page.locator(".room > header").getByRole("heading", { name });
const info = (page: Page) => page.getByRole("dialog", { name: "Space info" });
const picture = () => readFileSync(new URL("../public/apple-touch-icon.png", import.meta.url));
/** What a request that is answered in the browser needs, the server being elsewhere. */
const elsewhere = { "access-control-allow-origin": "*" };
const refusal = (error: string) => ({ status: 403, headers: elsewhere, json: { errcode: "M_FORBIDDEN", error } });

/** Chooses a space above the list, and opens it with a second click. */
async function openSpace(page: Page, name: string) {
  const chip = chips(page).getByRole("button", { name, exact: true });
  await chip.click();
  await expect(chip).toHaveAttribute("aria-pressed", "true");
  await chip.click();
  await expect(info(page).getByRole("heading", { name, exact: true })).toBeVisible();
}

test("a space's page holds its rooms and the spaces inside it, to open, join or go into", async ({ page }) => {
  const run = runId();
  const [ada, bo] = [await register(`spaceada${run}`), await register(`spacebo${run}`)];
  const [token, owner] = [await apiToken(ada), await apiToken(bo)];
  const server = serverOf(bo);
  const wheel = await createPublicRoom(owner, "Wheel", `wheel-${run}`, "Throwing");
  const glaze = await createPublicRoom(owner, "Glaze", `glaze-${run}`, "Mixing colours");
  const long = `Kiln ${"and everything about it ".repeat(20)}`.trim().slice(0, 240);
  const firing = await createPublicRoom(owner, long, `firing-${run}`, "Firing");
  const kiln = await createSpace(owner, "Kiln", `kiln-${run}`, [glaze, firing], server);
  const studio = await createSpace(owner, "Studio", `studio-${run}`, [wheel, kiln], server);
  // The two hold each other: there is no going round.
  await sendState(owner, kiln, "m.space.child", studio, { via: [server] });
  await sendState(owner, studio, "m.room.topic", "", { topic: "Our pottery workshop" });
  const address = await setRoomAddress(owner, bo.userId, studio, `atelier-${run}`);
  await joinRoom(token, studio);
  await joinRoom(token, wheel);
  await signIn(page, ada);

  await openSpace(page, "Studio");
  const dialog = info(page);
  await expect(dialog.getByText("Our pottery workshop")).toBeVisible();
  await expect(dialog.getByRole("button", { name: address })).toBeVisible();
  await expect(dialog.locator(".room-info-head").getByText("2 people")).toBeVisible();
  const rooms = dialog.getByRole("list", { name: "Rooms", exact: true });
  const inside = dialog.getByRole("list", { name: "Spaces in this space" });
  // Its own rooms, not those of the space inside it, which has a page of its own.
  await expect(rooms.getByRole("listitem")).toHaveCount(1);
  await expect(rooms.getByRole("button", { name: "Open: Wheel" })).toBeVisible();
  await expect(inside.getByRole("listitem")).toHaveCount(1);

  // Into it from the keyboard: the title of the page that comes has the focus. It is not
  // joined, so there is a way in and nothing of how it is run; and it does not offer the way
  // round to the space it is in.
  await inside.getByRole("button", { name: /Kiln/ }).focus();
  await page.keyboard.press("Enter");
  await expect(dialog.getByRole("heading", { name: "Kiln", exact: true })).toBeVisible();
  await expect(dialog.getByRole("heading", { name: "Space info" })).toBeFocused();
  await expect(rooms.getByRole("listitem")).toHaveCount(2);
  await expect(inside).toHaveCount(0);
  for (const name of ["Space settings", "Leave space", /^People/]) await expect(dialog.getByRole("button", { name })).toHaveCount(0);
  // A name that another chose stays on its line, and is cut to a length.
  const named = rooms.getByRole("listitem").filter({ hasText: "everything about it" });
  const words = await named.locator(".list-row-headline").innerText();
  expect(words.length).toBeLessThanOrEqual(201);
  expect(words.endsWith("…")).toBe(true);
  // Joined, it is one of the user's own, still on this page.
  await dialog.getByRole("button", { name: "Join space" }).click();
  await expect(dialog.getByRole("button", { name: "Leave space" })).toBeVisible();
  await expect(dialog.getByRole("button", { name: "Join space" })).toHaveCount(0);

  // Escape is the way back, and only from the first page the way out.
  await page.keyboard.press("Escape");
  await expect(dialog.getByRole("heading", { name: "Studio", exact: true })).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(dialog).toHaveCount(0);

  // A room joined from there is gone to; one the user is in, opened.
  await page.getByRole("button", { name: "Space info" }).click();
  await inside.getByRole("button", { name: /Kiln/ }).click();
  await rooms.getByRole("button", { name: "Join: Glaze" }).click();
  await expect(conversation(page, "Glaze")).toBeVisible();
  await expect(dialog).toHaveCount(0);
  await page.getByRole("button", { name: "Space info" }).click();
  await rooms.getByRole("button", { name: "Open: Wheel" }).click();
  await expect(conversation(page, "Wheel")).toBeVisible();
  await expect(dialog).toHaveCount(0);
  expect((await joinedRooms(token)).sort()).toEqual([studio, wheel, kiln, glaze].sort());
});

test("a large space comes in parts, and what cannot be had is said and asked for again", async ({ page }) => {
  const run = runId();
  const ada = await register(`largeada${run}`);
  const token = await apiToken(ada);
  const server = serverOf(ada);
  const room = await createPublicRoom(token, "Room 1", `room-${run}`, "The first");
  const studio = await createSpace(token, "Studio", `studio-${run}`, [room], server);
  await signIn(page, ada);
  // The server's own answer about the space, and rooms made up in its parts.
  const parts = { asked: [] as (string | null)[], fail: true, shut: true };
  const made = (n: number) => ({ room_id: `!made${n}:${server}`, name: `Room ${n}`, num_joined_members: n, guest_can_join: false, world_readable: false, children_state: [], join_rule: "public" });
  await page.context().route(/\/hierarchy\?.*max_depth=1/, async (route) => {
    if (route.request().method() !== "GET") return route.continue();
    const from = new URL(route.request().url()).searchParams.get("from");
    parts.asked.push(from);
    if (parts.shut) return route.fulfill(refusal("Not now."));
    if (from === "2" && parts.fail) return route.fulfill(refusal("Not the rest."));
    const first = from ? 42 : 2;
    const response = await route.fetch({ url: route.request().url().replace(/&?from=[^&]*/, "") });
    const { rooms } = (await response.json()) as { rooms: { room_id: string; children_state: unknown[] }[] };
    const children = Array.from({ length: 80 }, (_, n) => ({ type: "m.space.child", state_key: `!made${n + 1}:${server}`, sender: ada.userId, origin_server_ts: 1, content: { via: [server] } }));
    const space = rooms.find((r) => r.room_id === studio)!;
    space.children_state.push(...children);
    // (The second part repeats a room of the first.)
    const listed = Array.from({ length: 40 }, (_, n) => made(first + n - (from ? 1 : 0)));
    await route.fulfill({ headers: elsewhere, json: { rooms: [...(from ? [] : rooms), ...listed], next_batch: from ? undefined : "2" } });
  });

  await openSpace(page, "Studio");
  const dialog = info(page);
  const failed = dialog.getByText("Not now.");
  await expect(failed).toBeVisible();
  // What the device knows itself is there all the same.
  await expect(dialog.getByRole("button", { name: "Leave space" })).toBeVisible();
  // (From here on: the development build, in which React does each effect twice, opens the
  // page with two askings.)
  parts.asked = [];
  parts.shut = false;
  await dialog.getByRole("button", { name: "Try again" }).click();
  await expect(failed).toHaveCount(0);
  const rooms = dialog.getByRole("list", { name: "Rooms", exact: true }).getByRole("listitem");
  await expect(rooms).toHaveCount(41);
  expect(parts.asked).toEqual([null]);
  // The rest is asked for as its end comes into sight; that failed, what is there stays.
  await rooms.last().scrollIntoViewIfNeeded();
  await expect(dialog.getByText("Not the rest.")).toBeVisible();
  await expect(rooms).toHaveCount(41);
  parts.fail = false;
  await dialog.getByRole("button", { name: "Try again" }).click();
  await expect(rooms).toHaveCount(80);
  await expect(rooms.filter({ hasText: /^R?Room 41/ })).toHaveCount(1);
  expect(parts.asked).toEqual([null, "2", "2"]);
});

test("leaving a space leaves what was ticked, after a last question, and names what could not be left", async ({ page }) => {
  const run = runId();
  const [ada, bo] = [await register(`leaveada${run}`), await register(`leavebo${run}`)];
  const [token, owner] = [await apiToken(ada), await apiToken(bo)];
  const server = serverOf(bo);
  const wheel = await createPublicRoom(owner, "Wheel", `wheel-${run}`, "Throwing");
  const kiln = await createPublicRoom(owner, "Kiln", `kiln-${run}`, "Firing");
  const shop = await createPlainRoom(owner, "Shop", [ada]);
  const books = await createPlainRoom(token, "Books");
  const asked = await createPublicRoom(owner, "Glaze", `glaze-${run}`, "Dipping");
  const studio = await createSpace(owner, "Studio", `studio-${run}`, [wheel, kiln, shop, books, asked], server);
  const other = await createPlainRoom(token, "Elsewhere");
  for (const id of [wheel, kiln, shop, studio]) await joinRoom(token, id);
  await inviteToRoom(owner, asked, ada);
  await signIn(page, ada);
  const before = [books, kiln, other, shop, studio, wheel].sort();

  await chips(page).getByRole("button", { name: "Studio" }).click();
  await inList(page, "Wheel").getByRole("button", { name: /Wheel/ }).first().click();
  await expect(conversation(page, "Wheel")).toBeVisible();
  await page.getByRole("button", { name: "Space info" }).click();
  await info(page).getByRole("button", { name: "Leave space" }).click();

  // Which of its rooms: none ticked, each with what it costs, and no invitation among them.
  const first = page.getByRole("alertdialog", { name: "Leave Studio?" });
  const box = (name: string | RegExp) => first.getByRole("checkbox", { name });
  await expect(box(/^All of them \(4\)/)).toBeVisible();
  await expect(first.getByRole("checkbox")).toHaveCount(5);
  await expect(first.getByRole("checkbox", { checked: true })).toHaveCount(0);
  await expect(box(/Shop.*You need an invitation to come back/)).toBeVisible();
  await expect(box(/Books.*Nobody else is in it/)).toBeVisible();
  await expect(box(/Wheel.*2 people/)).toBeVisible();
  // What is ticked is forgotten where the question is put away.
  await box(/Kiln/).check();
  await first.getByRole("button", { name: "Cancel" }).click();
  await info(page).getByRole("button", { name: "Leave space" }).click();
  await expect(box(/Kiln/)).not.toBeChecked();
  for (const name of [/Wheel/, /Shop/, /Books/]) await box(name).check();

  // The last question, and the way back from it: nothing has been left.
  const attempts: string[] = [];
  let refused = true;
  await page.context().route(/\/leave(?:\?|$)/, async (route) => {
    if (route.request().method() !== "POST") return route.continue();
    const id = decodeURIComponent(new URL(route.request().url()).pathname.split("/").at(-2)!);
    attempts.push(id);
    return id === shop && refused ? route.fulfill(refusal("Stay here.")) : route.continue();
  });
  // (A second press of a double one is no answer to the question that comes.)
  await first.getByRole("button", { name: "Next" }).dblclick();
  const last = page.getByRole("alertdialog", { name: "Leave Studio and 3 rooms?" });
  const group = (title: RegExp) => last.locator("section").filter({ has: page.getByRole("heading", { name: title }) }).getByRole("listitem");
  await expect(group(/^No way back/)).toHaveText(["Books"]);
  await expect(group(/^Only an invitation/)).toHaveText(["Shop"]);
  await expect(group(/^You can come back/)).toHaveText(["Studio", "Wheel"]);
  // In a low window the answer comes after everything it is about, so that nothing of it is
  // out of sight beside it.
  const answer = last.getByRole("button", { name: "Leave", exact: true });
  await expect(answer).toBeInViewport({ ratio: 1 });
  const size = page.viewportSize()!;
  await page.setViewportSize({ width: 360, height: 300 });
  await expect(answer).not.toBeInViewport();
  await last.evaluate((dialog) => dialog.scrollTo(0, dialog.scrollHeight));
  await expect(answer).toBeInViewport({ ratio: 1 });
  await expect(group(/^You can come back/).last()).toBeInViewport({ ratio: 1 });
  await page.setViewportSize(size);
  await last.getByRole("button", { name: "Back" }).click();
  await expect(box(/Wheel/)).toBeChecked();
  expect(attempts).toEqual([]);
  expect((await joinedRooms(token)).sort()).toEqual(before);

  // One is refused: it is named, the others are left, and the user is still in the space.
  await first.getByRole("button", { name: "Next" }).click();
  await last.getByRole("button", { name: "Leave", exact: true }).click();
  const stuck = page.getByRole("alertdialog", { name: "You are still in Studio" });
  await expect(stuck.getByText("You left 2 rooms.")).toBeVisible();
  await expect(stuck.getByRole("list", { name: "These could not be left:" }).getByRole("listitem")).toHaveText([/Shop.*Stay here\./]);
  expect(attempts).toEqual([books, shop, wheel]);
  expect((await joinedRooms(token)).sort()).toEqual([kiln, other, shop, studio].sort());
  // The conversation that was open is one of those left.
  await expect(conversation(page, "Wheel")).toHaveCount(0);

  // Tried again: only that one is still ticked. Then the space goes too, and the rest stays.
  refused = false;
  await stuck.getByRole("button", { name: "Try again" }).click();
  await expect(box(/Shop/)).toBeChecked();
  await expect(first.getByRole("checkbox", { checked: true })).toHaveCount(1);
  await first.getByRole("button", { name: "Next" }).click();
  await page.getByRole("alertdialog", { name: "Leave Studio and 1 room?" }).getByRole("button", { name: "Leave", exact: true }).click();
  await expect(page.getByRole("status").filter({ hasText: "You left Studio." })).toBeVisible();
  await expect(info(page)).toHaveCount(0);
  await expect(chips(page)).toHaveCount(0);
  await expect(inList(page, "Kiln")).toBeVisible();
  await expect(inList(page, "Elsewhere")).toBeVisible();
  await expect(inList(page, "Wheel")).toHaveCount(0);
  expect(attempts).toEqual([books, shop, wheel, shop, studio]);
  expect((await joinedRooms(token)).sort()).toEqual([kiln, other].sort());
});

test("a space can be left by itself, also while its server does not say what it holds", async ({ page }) => {
  const run = runId();
  const [ada, bo] = [await register(`aloneada${run}`), await register(`alonebo${run}`)];
  const [token, owner] = [await apiToken(ada), await apiToken(bo)];
  const wheel = await createPublicRoom(owner, "Wheel", `wheel-${run}`, "Throwing");
  const club = await createSpace(owner, "Club", `club-${run}`, [wheel], serverOf(bo));
  // One only its members come into, and nobody else runs.
  const guild = await createSpace(token, "Guild", `guild-${run}`, [], serverOf(ada));
  await sendState(token, guild, "m.room.join_rules", "", { join_rule: "invite" });
  for (const id of [wheel, club]) await joinRoom(token, id);
  await signIn(page, ada);
  await page.context().route(/\/hierarchy/, (route) => route.fulfill(refusal("Not now.")));

  await openSpace(page, "Club");
  await info(page).getByRole("button", { name: "Leave space" }).click();
  const asked = page.getByRole("alertdialog", { name: "Leave Club?" });
  await expect(asked.getByText("Your server did not say in time what else is in this space")).toBeVisible();
  await expect(asked.getByRole("checkbox", { name: /Wheel/ })).not.toBeChecked();
  await asked.getByRole("button", { name: "Leave", exact: true }).click();
  await expect(chips(page).getByRole("button", { name: "Club" })).toHaveCount(0);
  await expect(chips(page).getByRole("button", { name: "All spaces" })).toHaveAttribute("aria-pressed", "true");
  await expect(inList(page, "Wheel")).toBeVisible();

  // Nobody else is in the other: that there is no way back is said before the only question.
  await openSpace(page, "Guild");
  await info(page).getByRole("button", { name: "Leave space" }).click();
  const alone = page.getByRole("alertdialog", { name: "Leave Guild?" });
  await expect(alone.getByText("Nobody else is in this space: there is no way back.")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(alone).toHaveCount(0);
  await expect(info(page)).toBeVisible();
  expect((await joinedRooms(token)).sort()).toEqual([guild, wheel].sort());
});

test("a space's name, topic, picture, address, who may join and who may do what are changed on its pages", async ({ page }) => {
  const run = runId();
  const [ada, bo] = [await register(`runada${run}`), await register(`runbo${run}`)];
  const token = await apiToken(ada);
  const server = serverOf(ada);
  const kiln = await createSpace(token, "Kiln", `kiln-${run}`, [], server);
  const address = await setRoomAddress(token, ada.userId, kiln, `atelier-${run}`);
  const studio = await createSpace(token, "Studio", `studio-${run}`, [kiln], server);
  await joinRoom(await apiToken(bo), kiln);
  // Levels between two roles, set elsewhere: they stay as they are.
  const powers = () => roomState(token, kiln, "m.room.power_levels") as Promise<Record<string, any>>;
  const custom = { events_default: 100, redact: 75, kick: 75 };
  const levels = await powers();
  await sendState(token, kiln, "m.room.power_levels", "", { ...levels, ...custom, invite: 0 });
  await signIn(page, ada);
  const writes: string[] = [];
  page.context().on("request", (request) => {
    const path = decodeURIComponent(new URL(request.url()).pathname);
    if (request.method() === "PUT" && path.includes("/state/")) writes.push(path);
  });

  await openSpace(page, "Studio");
  await info(page).getByRole("list", { name: "Spaces in this space" }).getByRole("button", { name: /Kiln/ }).click();
  await info(page).getByRole("button", { name: "Space settings" }).click();
  const settings = page.getByRole("dialog", { name: "Space settings" });
  await settings.getByRole("button", { name: "Name and topic" }).click();
  const edit = page.getByRole("dialog", { name: "Name and topic" });
  await expect(edit.getByLabel("Space name")).toHaveValue("Kiln");
  await edit.getByLabel("Topic").fill("Weekend glazing");
  // Renamed on another device meanwhile: saving the topic leaves that as it is.
  await sendState(token, kiln, "m.room.name", "", { name: "Workshop" });
  await expect(settings.getByRole("heading", { name: "Workshop", includeHidden: true })).toBeAttached();
  await edit.getByRole("button", { name: "Save" }).click();
  await expect(edit).toHaveCount(0);
  await expect(settings.getByRole("heading", { name: "Workshop" })).toBeVisible();
  await expect(settings.getByText("Weekend glazing")).toBeVisible();
  expect(writes.filter((path) => path.includes("/state/m.room.name"))).toEqual([]);
  await settings.locator('input[type="file"]').setInputFiles({ name: "kiln.png", mimeType: "image/png", buffer: picture() });
  await expect(settings.locator(".own-picture img")).toBeVisible();

  await settings.getByRole("button", { name: "Security & privacy" }).click();
  const security = page.getByRole("dialog", { name: "Security & privacy" });
  await expect(security.getByLabel("Address", { exact: true })).toHaveValue(address);
  // (What is about messages says nothing of a space.)
  await expect(security.getByText("Who may read what was said before")).toHaveCount(0);
  await expect(security.getByText(/ncrypted/)).toHaveCount(0);
  await expect(security.getByRole("radio", { name: "Anyone who has the address or finds the space" })).toBeChecked();
  const invited = security.getByRole("radio", { name: "Only people who are invited" });
  await invited.check();
  await expect(invited).toBeEnabled();
  await expect(invited).toBeChecked();
  await expect.poll(() => roomState(token, kiln, "m.room.join_rules")).toMatchObject({ join_rule: "invite" });
  await page.getByRole("button", { name: "Back to Space settings" }).click();

  await settings.getByRole("button", { name: "Roles & permissions" }).click();
  const roles = page.getByRole("dialog", { name: "Roles & permissions" });
  await expect(roles.getByRole("combobox")).toHaveCount(5);
  await expect(roles.getByLabel("Write messages")).toHaveCount(0);
  const invite = roles.getByLabel("Invite people");
  await invite.selectOption("moderator");
  await expect(invite).toBeEnabled();
  await expect(invite).toHaveValue("moderator");
  expect(await powers()).toMatchObject({ ...custom, invite: 50 });
  await page.getByRole("button", { name: "Back to Space settings" }).click();
  await page.getByRole("button", { name: "Back to Workshop" }).click();
  await expect(info(page).getByText("2 people · Invite only")).toBeVisible();
  await page.getByRole("button", { name: "Back to Studio" }).click();
  expect(writes.length).toBeGreaterThan(3);
  expect(writes.some((path) => path.includes(studio))).toBe(false);
});

test("in a space, what a member may not do is not offered, and its pages close where it is left elsewhere", async ({ page }) => {
  const run = runId();
  const [ada, bo] = [await register(`memberada${run}`), await register(`memberbo${run}`)];
  const [token, owner] = [await apiToken(ada), await apiToken(bo)];
  const server = serverOf(bo);
  const wheel = await createPublicRoom(owner, "Wheel", `wheel-${run}`, "Throwing");
  const kiln = await createSpace(owner, "Kiln", `kiln-${run}`, [wheel], server);
  const studio = await createSpace(owner, "Studio", `studio-${run}`, [kiln], server);
  for (const id of [studio, kiln]) await joinRoom(token, id);
  // Inviting takes a moderator there.
  const levels = (await roomState(owner, kiln, "m.room.power_levels"))!;
  await sendState(owner, kiln, "m.room.power_levels", "", { ...levels, invite: 50 });
  await signIn(page, ada);
  await openSpace(page, "Studio");
  const dialog = info(page);
  await dialog.getByRole("list", { name: "Spaces in this space" }).getByRole("button", { name: /Kiln/ }).click();
  await expect(dialog.getByRole("button", { name: "People (2)" })).toBeVisible();
  await expect(dialog.getByRole("button", { name: "Share" })).toBeVisible();
  for (const name of ["Invite", "Add a room"]) await expect(dialog.getByRole("button", { name, exact: true })).toHaveCount(0);
  await dialog.getByRole("button", { name: "Space settings" }).click();
  const settings = page.getByRole("dialog", { name: "Space settings" });
  await expect(settings.getByRole("button", { name: "Security & privacy" })).toBeVisible();
  for (const name of ["Name and topic", "Change picture", "Rooms in this space"]) await expect(settings.getByRole("button", { name })).toHaveCount(0);
  await settings.getByRole("button", { name: "Security & privacy" }).click();
  await expect(page.getByRole("radio", { name: "Only people who are invited" })).toBeDisabled();
  await expect(page.getByLabel("Address", { exact: true })).toBeDisabled();
  await page.keyboard.press("Escape");
  await settings.getByRole("button", { name: "Roles & permissions" }).click();
  const roles = page.getByRole("dialog", { name: "Roles & permissions" });
  await expect(roles.getByLabel("Invite people")).toBeDisabled();

  // Left on another device: back on the page of a space the user is not in.
  await fetch(`${LAB}/_matrix/client/v3/rooms/${encodeURIComponent(kiln)}/leave`, { method: "POST", headers: { authorization: `Bearer ${token}`, "content-type": "application/json" }, body: "{}" });
  await expect(roles).toHaveCount(0);
  await expect(dialog.getByRole("button", { name: "Join space" })).toBeVisible();
  await expect(dialog.getByRole("button", { name: "Space settings" })).toHaveCount(0);
});

test("a room is put in a space and taken out again, and stays as it is", async ({ page }) => {
  const run = runId();
  const [ada, bo] = [await register(`addada${run}`), await register(`addbo${run}`)];
  const [token, other] = [await apiToken(ada), await apiToken(bo)];
  const server = serverOf(ada);
  const wheel = await createPublicRoom(token, "Wheel", `wheel-${run}`, "Throwing");
  const deep = await createPublicRoom(token, "Deep", `deep-${run}`, "Lower down");
  const clay = await createPlainRoom(token, "Clay");
  const kiln = await createSpace(token, "Kiln", `kiln-${run}`, [deep], server);
  const studio = await createSpace(token, "Studio", `studio-${run}`, [wheel, kiln], server);
  const asked = await createPublicRoom(other, "Not in it", `not-${run}`, "Only invited");
  await inviteToRoom(other, asked, ada);
  const rule = await roomState(token, clay, "m.room.join_rules");
  await signIn(page, ada);
  await inList(page, "Clay").getByRole("button", { name: /Clay/ }).first().click();
  await expect(conversation(page, "Clay")).toBeVisible();
  const writes: string[] = [];
  page.context().on("request", (request) => {
    if (request.method() === "PUT" && request.url().includes("/state/")) writes.push(decodeURIComponent(new URL(request.url()).pathname));
  });

  await openSpace(page, "Studio");
  const dialog = info(page);
  await dialog.getByRole("button", { name: "Add a room" }).click();
  const adding = page.getByRole("dialog", { name: "Add a room" });
  const choices = adding.getByRole("list", { name: "Rooms" }).getByRole("listitem");
  // Not what the space holds already, also deeper down, no space, and no invitation.
  await expect(choices).toHaveCount(1);
  await expect(choices).toContainText("Clay");
  await adding.getByPlaceholder("Search rooms").fill("nothing like it");
  await expect(adding.getByText("No room with that name.")).toBeVisible();
  await adding.getByPlaceholder("Search rooms").fill("cla");
  await choices.getByRole("button", { name: /Clay/ }).click();
  const question = page.getByRole("alertdialog", { name: "Add Clay to Studio?" });
  await question.getByRole("button", { name: "Cancel" }).click();
  expect(writes).toEqual([]);
  // Refused: said in the question, which stays.
  await page.context().route(/\/state\/m\.space\.child\//, (route) => (route.request().method() === "PUT" ? route.fulfill(refusal("Not here.")) : route.continue()));
  await choices.getByRole("button", { name: /Clay/ }).click();
  await question.getByRole("button", { name: "Add", exact: true }).click();
  await expect(question.getByText("Not here.")).toBeVisible();
  await page.context().unroute(/\/state\/m\.space\.child\//);
  await question.getByRole("button", { name: "Add", exact: true }).click();
  await expect(adding).toHaveCount(0);
  const rooms = dialog.getByRole("list", { name: "Rooms", exact: true });
  await expect(rooms.getByRole("button", { name: "Open: Clay" })).toBeVisible();
  expect(await roomState(token, studio, "m.space.child", clay)).toMatchObject({ via: [server] });

  await dialog.getByRole("button", { name: "Space settings" }).click();
  await page.getByRole("button", { name: "Rooms in this space" }).click();
  const held = page.getByRole("dialog", { name: "Rooms in this space" });
  await expect(held.getByRole("listitem")).toHaveCount(3);
  await held.getByRole("button", { name: "Take out: Clay" }).click();
  await page.getByRole("alertdialog", { name: "Take Clay out of Studio?" }).getByRole("button", { name: "Take out" }).click();
  await expect(held.getByRole("listitem")).toHaveCount(2);
  await expect(page.getByRole("status").filter({ hasText: "Taken out of the space." })).toBeVisible();
  expect((await roomState(token, studio, "m.space.child", clay))?.via).toBeUndefined();
  await held.getByRole("button", { name: "Close" }).click();
  // The list behind it follows, and the conversation is still open, its rules untouched.
  await expect(conversation(page, "Clay")).toBeVisible();
  await expect(inList(page, "Wheel")).toBeVisible();
  await expect(inList(page, "Clay")).toHaveCount(0);
  expect(await roomState(token, clay, "m.room.join_rules")).toEqual(rule);
  expect(writes.filter((path) => !path.includes("/state/m.space.child/"))).toEqual([]);
});

test("the people of a space, with their roles, and its address and link to share", async ({ page }) => {
  const run = runId();
  const [ada, bo, cy] = [await register(`peopleada${run}`), await register(`peoplebo${run}`), await register(`peoplecy${run}`)];
  const [token, hers] = [await apiToken(ada), await apiToken(bo)];
  const studio = await createSpace(token, "Studio", `studio-${run}`, [], serverOf(ada));
  const address = await setRoomAddress(token, ada.userId, studio, `atelier-${run}`);
  await page.context().grantPermissions(["clipboard-read", "clipboard-write"]).catch(() => undefined);
  await signIn(page, ada);
  await openSpace(page, "Studio");
  const dialog = info(page);
  const said = (words: string) => page.getByRole("status").filter({ hasText: words });

  // Its address as it is, and a link: where the browser has nothing to share through, copied.
  await dialog.getByRole("button", { name: address }).click();
  await expect(said("Address copied.")).toBeVisible();
  expect(await page.evaluate(() => navigator.clipboard.readText())).toBe(address);
  await page.evaluate(() => Object.defineProperty(navigator, "share", { configurable: true, value: undefined }));
  await dialog.getByRole("button", { name: "Share" }).click();
  await expect(said("Link copied.")).toBeVisible();
  expect(decodeURIComponent(await page.evaluate(() => navigator.clipboard.readText()))).toContain(`https://matrix.to/#/${address}`);
  const offered = await page.evaluateHandle(() => {
    const offers: ShareData[] = [];
    Object.defineProperty(navigator, "share", { configurable: true, value: async (data: ShareData) => void offers.push(data) });
    return offers;
  });
  await dialog.getByRole("button", { name: "Share" }).click();
  await expect.poll(async () => (await offered.jsonValue()).map((offer) => offer.title)).toEqual(["Studio"]);

  // Someone who comes in is there at once; and someone invited from here.
  await dialog.getByRole("button", { name: "People (1)" }).click();
  const list = page.getByRole("dialog", { name: "People" });
  await expect(list.getByRole("heading", { name: "Admins (1)" })).toBeVisible();
  await joinRoom(hers, studio);
  await expect(list.getByRole("heading", { name: "Members (1)" })).toBeVisible();
  await list.getByRole("button", { name: "Back to Studio" }).click();
  await dialog.getByRole("button", { name: "Invite" }).click();
  const inviting = page.getByRole("dialog", { name: "Invite to Studio" });
  await inviting.getByLabel("Who do you want to invite?").fill(cy.userId);
  await inviting.getByRole("button", { name: cy.userId }).click();
  await expect(said("Invited ")).toBeVisible();

  // Given a role, and taken out: as in a room, in words that speak of the space.
  await dialog.getByRole("button", { name: "People (3)" }).click();
  await list.getByRole("button", { name: bo.userId }).click();
  const role = list.getByRole("radiogroup", { name: "Role" });
  await role.getByRole("radio", { name: "Moderator" }).click();
  await expect(role.getByRole("radio", { name: "Moderator" })).toBeChecked();
  await expect.poll(async () => ((await roomState(token, studio, "m.room.power_levels")) as { users: Record<string, number> }).users[bo.userId]).toBe(50);
  await expect(list.getByRole("button", { name: "Slap" })).toHaveCount(0);
  await list.getByRole("button", { name: "Remove from space" }).click();
  await page.getByRole("alertdialog", { name: /^Remove from space: / }).getByRole("button", { name: "Remove", exact: true }).click();
  await expect(list.getByText("Not in this space.")).toBeVisible();
  expect(await joinedRooms(hers)).not.toContain(studio);
  await list.getByRole("button", { name: "Back to People" }).click();
  await expect(list.getByRole("button", { name: bo.userId })).toHaveCount(0);
});
