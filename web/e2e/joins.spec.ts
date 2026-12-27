import { expect, type Page, type Route, test } from "@playwright/test";
import { apiToken, createPublicRoom, createSpace, LAB, register, runId, startNew, type User } from "./lab";

// Joining a room that the server takes long over, as it does over a large room on another
// server. No room elsewhere is joined for it: the browser keeps the request to join waiting,
// or answers it as a server or a proxy would.

const JOIN = /\/_matrix\/client\/v3\/join\//;
const SUMMARY = /\/room_summary\/|\/summary(\/|\?)/;
const LONG = "Joining a large room can take minutes. You can close this: the room comes into your list by itself.";
const LONG_IN_LIST = "Joining a large room can take minutes. You don't have to wait: the room comes into your list by itself.";

async function signIn(page: Page, user: User) {
  await page.goto("/");
  await page.getByLabel("Server").fill(LAB);
  await page.getByLabel("Username").fill(user.name);
  await page.getByLabel("Password").fill(user.password);
  await page.getByRole("button", { name: "Sign in" }).click();
  await expect(page.getByRole("navigation", { name: "Rooms" })).toBeVisible();
}

const inList = (page: Page, name: string) => page.getByRole("navigation", { name: "Rooms" }).getByRole("listitem").filter({ hasText: name });
const heading = (page: Page, name: string) => page.locator(".room > header").getByRole("heading", { name });

/** Keeps every request to join waiting, until `go` says what to do with those that wait and those that come. */
async function holdJoins(page: Page) {
  let answer: ((route: Route) => Promise<void>) | undefined;
  const waiting: Route[] = [];
  await page.context().route(JOIN, async (route) => {
    if (answer) await answer(route);
    else waiting.push(route);
  });
  return {
    waiting,
    async go(what: (route: Route) => Promise<void>) {
      answer = what;
      for (const route of waiting.splice(0)) await what(route);
    },
    /** The next ones wait again. */
    again() {
      answer = undefined;
    },
  };
}

test("a join that takes long says so, goes on when its dialog is closed, and brings the room into the list", async ({ page }) => {
  test.setTimeout(150_000);
  const run = runId();
  const wim = await register(`wiml${run}`);
  const xan = await register(`xanl${run}`);
  const token = await apiToken(wim);
  const server = wim.userId.split(":").slice(1).join(":");
  const names = { slow: `Slow ${run}`, linked: `Linked ${run}`, refused: `Refused ${run}`, offered: `Offered ${run}`, soon: `Soon ${run}` };
  await createPublicRoom(token, names.slow, `slow-${run}`, "Many people");
  await createPublicRoom(token, names.linked, `linked-${run}`, "Many people");
  await createPublicRoom(token, names.refused, `refused-${run}`, "Many people");
  const offered = await createPublicRoom(token, names.offered, `offered-${run}`, "Many people");
  const soon = await createPublicRoom(token, names.soon, `soon-${run}`, "Many people");
  await createSpace(token, `Studio ${run}`, `studio-l-${run}`, [offered, soon], server);
  await signIn(page, xan);
  const joins = await holdJoins(page);

  // "Join a room": waited for, then what it can take and that it may be closed; closed, the
  // join goes on, and the room comes into the list, without being gone to.
  const address = `#slow-${run}:${server}`;
  await startNew(page, "Join a room");
  await page.getByLabel("Room name or address").fill(address);
  await page.getByRole("button", { name: `Join ${address}` }).click();
  const dialog = page.getByRole("dialog", { name: "Join a room" });
  await expect(dialog.getByText("Joining…")).toBeVisible();
  await expect(dialog.getByText(LONG)).toHaveCount(0);
  await expect(dialog.getByText(LONG)).toBeVisible({ timeout: 10_000 });
  await dialog.getByRole("button", { name: "Close" }).click();
  await expect(dialog).toHaveCount(0);
  expect(joins.waiting).toHaveLength(1);
  await expect(inList(page, names.slow)).toHaveCount(0);
  await joins.go((route) => route.continue());
  await expect(inList(page, names.slow)).toBeVisible();
  await expect(heading(page, names.slow)).toHaveCount(0);

  // One in progress already, and a proxy that gives up on it, are no failures: with the
  // dialog still open the room is gone to as soon as it is joined.
  let asked = 0;
  await joins.go(async (route) => {
    asked += 1;
    if (asked === 1) await route.fulfill({ status: 504, contentType: "text/html", body: "<h1>504 Gateway Time-out</h1>" });
    else if (asked === 2)
      await route.fulfill({ status: 403, json: { errcode: "M_FORBIDDEN", error: "a join to this room is already in progress" } });
    else await route.continue();
  });
  await startNew(page, "Join a room");
  await page.getByLabel("Room name or address").fill(`#linked-${run}:${server}`);
  await page.getByRole("button", { name: `Join #linked-${run}:${server}` }).click();
  await expect(heading(page, names.linked)).toBeVisible({ timeout: 20_000 });
  expect(asked).toBe(3);

  // A link to a room, closed on the way, and refused in the end: said in a toast.
  joins.again();
  const link = `https://matrix.to/#/#refused-${run}:${server}`;
  await page.getByRole("textbox", { name: "Message" }).fill(link);
  await page.getByRole("textbox", { name: "Message" }).press("Enter");
  await page.getByRole("list", { name: "Messages" }).getByRole("link", { name: link }).click();
  const question = page.getByRole("dialog", { name: "Join this room?" });
  await question.getByRole("button", { name: "Join", exact: true }).click();
  await expect(question.getByText(LONG)).toBeVisible({ timeout: 10_000 });
  await question.locator(".dialog-actions").getByRole("button", { name: "Close" }).click();
  await expect(question).toHaveCount(0);
  await joins.go((route) => route.fulfill({ status: 403, json: { errcode: "M_FORBIDDEN", error: "the door is shut" } }));
  await expect(page.getByRole("status").filter({ hasText: `Could not join #refused-${run}:${server}: Your server refused this. It said: the door is shut` })).toBeInViewport();

  // A room of a space, joined from its row in the list: said there, and not gone to by itself.
  await joins.go((route) => route.continue());
  await startNew(page, "Join a room");
  await page.getByLabel("Room name or address").fill(`#studio-l-${run}:${server}`);
  await page.getByRole("button", { name: `Join #studio-l-${run}:${server}` }).click();
  await page.getByRole("group", { name: "Spaces" }).getByRole("button", { name: `Studio ${run}` }).click();
  joins.again();
  const row = inList(page, names.offered);
  await row.getByRole("button", { name: `Join: ${names.offered}` }).click();
  await expect(row.getByText(LONG_IN_LIST)).toBeVisible({ timeout: 10_000 });
  await page.waitForTimeout(3_500); // (Until those words can have been read.)
  await joins.go((route) => route.continue());
  await expect(row.getByRole("button", { name: "Joining…" })).toHaveCount(0);
  await expect(heading(page, names.offered)).toHaveCount(0);
  await inList(page, names.offered).click();
  await expect(heading(page, names.offered)).toBeVisible();

  // One that is there right after that was said is still waited for, and gone to.
  joins.again();
  const second = inList(page, names.soon);
  await second.getByRole("button", { name: `Join: ${names.soon}` }).click();
  await expect(second.getByText(LONG_IN_LIST)).toBeVisible({ timeout: 10_000 });
  await joins.go((route) => route.continue());
  await expect(heading(page, names.soon)).toBeVisible();
});

test("a room the server cannot tell about in time can still be joined", async ({ page }) => {
  test.setTimeout(90_000);
  const run = runId();
  const wim = await register(`wimd${run}`);
  const xan = await register(`xand${run}`);
  const server = wim.userId.split(":").slice(1).join(":");
  await createPublicRoom(await apiToken(wim), `Silent ${run}`, `silent-${run}`, "Never told");
  await signIn(page, xan);
  await page.context().route(SUMMARY, () => undefined);
  await startNew(page, "Join a room");
  await page.getByLabel("Room name or address").fill(`#silent-${run}:${server}`);
  await expect(page.getByText("Details of this room aren't available. You can still try to join it.")).toBeVisible({ timeout: 30_000 });
  await page.getByRole("button", { name: `Join #silent-${run}:${server}` }).click();
  await expect(heading(page, `Silent ${run}`)).toBeVisible();
});
