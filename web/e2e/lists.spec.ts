import { expect, type Page, test } from "@playwright/test";
import {
  accountData, apiToken, createPlainRoom, inviteToRoom, joinRoom, LAB, register, roomTags, runId, sendRaw, type User,
} from "./lab";

// The lists users make of their own conversations (OwnLists.tsx): made, filled, narrowed,
// renamed, moved and deleted here, and what of it is kept at the server for their other
// devices. How a renaming that broke off is gone on with, and what becomes of a room that was
// upgraded or left, are the core's (crates/smaltino-core/tests/own_lists.rs).
// With SMALTINO_LIST_SHOTS, pictures of it go to that folder.

/** Signs in; on a further device of the account (`further`) past the step that confirms it. */
async function signIn(page: Page, user: User, further = false) {
  await page.goto("/");
  await page.getByLabel("Server").fill(LAB);
  await page.getByLabel("Username").fill(user.name);
  await page.getByLabel("Password").fill(user.password);
  await page.getByRole("button", { name: "Sign in" }).click();
  if (further) {
    await page.getByRole("button", { name: "Can't confirm?" }).click();
    await page.getByRole("button", { name: "Continue without confirming" }).click();
  }
  await expect(page.getByRole("navigation", { name: "Rooms" })).toBeVisible();
}

const filters = (page: Page) => page.getByRole("group", { name: "Conversation filters", exact: true });
const chip = (page: Page, name: string | RegExp) => filters(page).getByRole("button", { name, ...(typeof name === "string" && { exact: true }) });
const names = (page: Page) => page.getByRole("navigation", { name: "Rooms" }).locator(".room-row .list-row-headline");
const row = (page: Page, name: string) => page.getByRole("navigation", { name: "Rooms" }).locator("button.room-row").filter({ hasText: name });

/** A picture of the page as it is, in light and dark. */
async function shot(page: Page, name: string) {
  const folder = process.env.SMALTINO_LIST_SHOTS;
  if (!folder) return;
  for (const colorScheme of ["light", "dark"] as const) {
    await page.emulateMedia({ colorScheme, reducedMotion: "reduce" });
    await page.waitForTimeout(400);
    await page.screenshot({ path: `${folder}/${name}-${colorScheme}.png` });
  }
  await page.emulateMedia({ colorScheme: "light" });
}

/** What can be done with the list that is shown, from the dots beside the chips. */
async function listMenu(page: Page, name: string, item: string) {
  await page.getByRole("button", { name: `More about the list ${name}` }).click();
  await page.getByRole("menu", { name }).getByRole("menuitem", { name: item, exact: true }).click();
}

test("a list of one's own is made, filled from a conversation's menu, narrowed, renamed and deleted", async ({ page }) => {
  const run = runId();
  const [ada, bo] = [await register(`listada${run}`), await register(`listbo${run}`)];
  const [token, other] = [await apiToken(ada), await apiToken(bo)];
  const wheel = await createPlainRoom(token, "Wheel");
  const glaze = await createPlainRoom(token, "Glaze");
  const kiln = await createPlainRoom(token, "Kiln");
  await signIn(page, ada);
  await expect(names(page)).toHaveCount(3);
  await inviteToRoom(token, wheel, bo);
  await joinRoom(other, wheel);
  await sendRaw(other, wheel, { msgtype: "m.text", body: "The clay is ready" });

  // Made from "New list", with one conversation; it is shown at once.
  await chip(page, "New list").click();
  const making = page.getByRole("dialog", { name: "New list" });
  await expect(making.getByLabel("Name of the list")).toBeFocused();
  await expect(making.getByRole("button", { name: "Make list" })).toBeDisabled();
  await making.getByLabel("Name of the list").fill("Work");
  await making.getByRole("checkbox", { name: "Glaze" }).check();
  await shot(page, "new-list");
  await making.getByRole("button", { name: "Make list" }).click();
  await expect(making).toHaveCount(0);
  await expect(chip(page, "Work")).toHaveAttribute("aria-pressed", "true");
  await expect(names(page)).toHaveText(["Glaze"]);
  // Another click shows all conversations again.
  await chip(page, "Work").click();
  await expect(names(page)).toHaveCount(3);

  // From a conversation's menu into the list. What is unread in it is counted on its chip.
  await row(page, "Wheel").click({ button: "right" });
  await page.getByRole("menuitem", { name: "Lists…" }).click();
  const holding = page.getByRole("dialog", { name: "Lists with Wheel" });
  await expect(holding.getByText("1 conversation", { exact: true })).toBeVisible();
  await holding.getByRole("checkbox", { name: "Work" }).check();
  await expect(holding.getByText("2 conversations", { exact: true })).toBeVisible();
  await shot(page, "lists-of-a-room");
  await holding.getByRole("button", { name: "Done" }).click();
  await expect(chip(page, /^Work.*1 unread/)).toBeVisible();
  expect(await roomTags(token, ada.userId, wheel)).toEqual(["u.Work"]);
  expect(await roomTags(token, ada.userId, glaze)).toEqual(["u.Work"]);

  // The list, and in it only what a filter lets through. "Show all" is all of the list.
  await chip(page, /^Work/).click();
  await expect(names(page)).toHaveText(["Wheel", "Glaze"]);
  await shot(page, "list");
  await chip(page, "Unread").click();
  await expect(names(page)).toHaveText(["Wheel"]);
  await chip(page, "Unread").click();
  await chip(page, "Favourites").click();
  await expect(page.getByText("No conversations match this filter.")).toBeVisible();
  await page.getByRole("button", { name: "Show all", exact: true }).click();
  await expect(names(page)).toHaveText(["Wheel", "Glaze"]);
  // (Its chip in view again, past the filter that was touched last.)
  await expect(chip(page, /^Work/)).toBeInViewport({ ratio: 1 });

  // Renamed, with one conversation more and one less: it stays the one that is shown.
  await listMenu(page, "Work", "Edit list");
  const editing = page.getByRole("dialog", { name: "Edit list" });
  await expect(editing.getByRole("list", { name: "In this list" }).getByRole("listitem")).toHaveCount(2);
  await editing.getByLabel("Name of the list").fill("Work & play 🏺");
  await editing.getByPlaceholder("Search conversations").fill("kil");
  await expect(editing.getByRole("checkbox")).toHaveCount(1);
  await editing.getByRole("checkbox", { name: "Kiln" }).check();
  await editing.getByPlaceholder("Search conversations").fill("");
  await editing.getByRole("checkbox", { name: "Glaze" }).uncheck();
  await shot(page, "edit-list");
  await editing.getByRole("button", { name: "Save" }).click();
  await expect(editing).toHaveCount(0);
  await expect(chip(page, /^Work & play 🏺/)).toHaveAttribute("aria-pressed", "true");
  await expect(chip(page, "Work")).toHaveCount(0);
  await expect(names(page)).toHaveText(["Wheel", "Kiln"]);
  await expect.poll(async () => [await roomTags(token, ada.userId, wheel), await roomTags(token, ada.userId, glaze), await roomTags(token, ada.userId, kiln)])
    .toEqual([["u.Work & play 🏺"], [], ["u.Work & play 🏺"]]);
  // Nothing of a renaming is left to be done.
  await expect.poll(async () => await accountData(token, ada.userId, "net.oele.smaltino.lists")).toEqual({ lists: ["Work & play 🏺"] });

  // A second one, with nothing in it: said, with the way to put something in it. Moved to the front.
  await chip(page, "New list").click();
  await making.getByLabel("Name of the list").fill("Work & play 🏺");
  await making.getByRole("button", { name: "Make list" }).click();
  await expect(making.getByRole("alert")).toBeVisible();
  await making.getByLabel("Name of the list").fill("Family");
  await making.getByRole("button", { name: "Make list" }).click();
  await expect(page.getByText("Nothing in this list yet.")).toBeVisible();
  await shot(page, "empty-list");
  await page.getByRole("button", { name: "Choose conversations" }).click();
  await editing.getByRole("button", { name: "Cancel" }).click();
  // Put in it, and taken out again while it is the list that is shown: its row goes, what was asked stays.
  await chip(page, /^Work & play/).click();
  const kilns = page.getByRole("dialog", { name: "Lists with Kiln" });
  const listsOfKiln = async () => {
    await row(page, "Kiln").click({ button: "right" });
    await page.getByRole("menuitem", { name: "Lists…" }).click();
  };
  await listsOfKiln();
  await kilns.getByRole("checkbox", { name: "Family" }).check();
  await expect(kilns.getByText("1 conversation", { exact: true })).toBeVisible();
  await kilns.getByRole("button", { name: "Done" }).click();
  await chip(page, "Family").click();
  await expect(names(page)).toHaveText(["Kiln"]);
  await listsOfKiln();
  await kilns.getByRole("checkbox", { name: "Family" }).uncheck();
  await expect(names(page)).toHaveCount(0);
  await expect(page.getByText("Nothing in this list yet.")).toBeVisible();
  await expect(kilns.getByRole("checkbox", { name: "Family" })).not.toBeChecked();
  await kilns.getByRole("button", { name: "Done" }).click();
  await expect(kilns).toHaveCount(0);
  await listMenu(page, "Family", "Move left");
  await expect(filters(page).locator(".own-list bdi")).toHaveText(["Family", "Work & play 🏺"]);

  // The same on another device, which has them from the server.
  const second = await (await page.context().browser()!.newContext()).newPage();
  await signIn(second, ada, true);
  await expect(filters(second).locator(".own-list bdi")).toHaveText(["Family", "Work & play 🏺"]);
  await chip(second, /^Work & play/).click();
  await expect(names(second)).toHaveText(["Wheel", "Kiln"]);

  // Deleted, after a last question: its conversations stay, and so does the other list.
  await chip(page, /^Work & play/).click();
  await listMenu(page, "Work & play 🏺", "Delete list");
  const asking = page.getByRole("alertdialog", { name: "Delete the list Work & play 🏺?" }).or(page.getByRole("dialog", { name: "Delete the list Work & play 🏺?" }));
  await expect(asking.getByText("Its conversations stay as they are.")).toBeVisible();
  await shot(page, "delete-list");
  await asking.getByRole("button", { name: "Delete", exact: true }).click();
  await expect(asking).toHaveCount(0);
  await expect(chip(page, /^Work & play/)).toHaveCount(0);
  await expect(names(page)).toHaveCount(3);
  // The other device shows all conversations again too.
  await expect(chip(second, /^Work & play/)).toHaveCount(0);
  await expect(names(second)).toHaveCount(3);
  await expect.poll(async () => [...(await roomTags(token, ada.userId, wheel)), ...(await roomTags(token, ada.userId, kiln))]).toEqual([]);
  expect((await accountData(token, ada.userId, "net.oele.smaltino.lists"))?.lists).toEqual(["Family"]);
});
