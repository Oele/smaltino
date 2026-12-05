/**
 * What is sent in a room goes out in the order in which it was sent. The core keeps that
 * order among the calls it is given (`turns.rs`), but some things are made ready here before
 * the core is called: a picked file is read (a picture made smaller, a thumbnail drawn), a
 * recording is ended, a sticker that goes with words is fetched. Words sent right after a
 * picture reached the core first, and the room before the picture (December 2026). So each
 * send in a room waits here until the one sent before it has reached the core; what needs
 * nothing made ready waits only behind what does.
 */

/** Per room, the end of the last send asked for: settled once it has reached the core. */
const last = new Map<string, Promise<void>>();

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
  void settled.then(() => {
    if (last.get(roomId) === settled) last.delete(roomId);
  });
  return sending;
}
