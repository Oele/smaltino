/**
 * What is sent in a room goes out in the order in which it was sent. The core keeps that
 * order among the calls it is given (`turns.rs`), but some things are made ready here before
 * the core is called: a picked file is read (a picture made smaller, a thumbnail drawn), a
 * recording is ended, a sticker that goes with words is fetched. Words sent right after a
 * picture reached the core first, and the room before the picture (December 2026). So each
 * send in a room waits here until the one sent before it has reached the core; what needs
 * nothing made ready waits only behind what does.
 *
 * Until it has reached the core, what is sent is nowhere but in this page: a page closed then
 * lost it. So the browser asks first whether to leave, for as long as there is such a thing,
 * and the app does not load its page anew before (`loadAnew`).
 */

/** Per room, the end of the last send asked for: settled once it has reached the core. (And of each that goes beside the order.) */
const last = new Map<string, Promise<void>>();

/** How long the app holds loading its page anew for what is being sent, in milliseconds. */
const HELD_AT_MOST = 3_000;

const ask = (event: BeforeUnloadEvent) => event.preventDefault();

/** Loads the page anew, as the app itself asks for: once what is being sent has reached the core. */
export function loadAnew(): void {
  const load = () => {
    window.removeEventListener("beforeunload", ask);
    location.reload();
  };
  if (last.size === 0) return load();
  const held = new Promise((over) => setTimeout(over, HELD_AT_MOST));
  void Promise.race([Promise.all(last.values()), held]).then(load);
}

/**
 * Runs `send` once every send asked for before it in `roomId` has reached the core (or
 * failed), and gives what it gives. To be called at the moment the user sends, before
 * anything is awaited: that moment is its place.
 */
export function inOrder<T>(roomId: string, send: () => Promise<T>): Promise<T> {
  const before = last.get(roomId) ?? Promise.resolve();
  const sending = before.then(() => send());
  const settled = sending.then(
    () => undefined,
    () => undefined,
  );
  last.set(roomId, settled);
  window.addEventListener("beforeunload", ask);
  void settled.then(() => {
    if (last.get(roomId) === settled) last.delete(roomId);
    if (last.size === 0) window.removeEventListener("beforeunload", ask);
  });
  return sending;
}

/** How many went beside the order so far: each has a place of its own. */
let beside = 0;

/**
 * Runs `send` now, for what has no place in that order: a change to something the room has
 * already, a poll, comes to the same before what is being sent as after it. So it does not wait
 * for a video that is being made ready. The page is kept for it as for anything else.
 */
export function besideOrder<T>(send: () => Promise<T>): Promise<T> {
  beside += 1;
  return inOrder(`beside ${beside}`, send);
}

/**
 * Runs `send`, which sends in each of `roomIds` (forwarding to several rooms at once), once
 * every send asked for before it in those rooms has reached the core. The core keeps the order
 * from there (`turns.rs`); what is sent after it does not wait for it here, as nothing of it is
 * made ready in the page.
 */
export function afterSends<T>(roomIds: string[], send: () => Promise<T>): Promise<T> {
  return Promise.all(roomIds.map((roomId) => last.get(roomId))).then(() => send());
}
